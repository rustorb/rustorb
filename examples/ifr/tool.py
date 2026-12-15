"""A central tool that knows no robot's IDL: it reads the port profiles of
the robots, asks each robot's Interface Repository what the repository IDs
of the ports mean, and calls a service port through the DII.

    python tool.py --robot arm corbaloc::hostA:12809/InterfaceRepository arm.json \
                   --robot base corbaloc::hostB:12809/InterfaceRepository base.json

It needs only the rustorb package (the IFR stubs are in its CORBA module),
no stubs generated from the robots' IDL.
"""

import argparse
import binascii
import json
import struct
import sys

from rustorb import CORBA

PRIMITIVES = {
    CORBA.tk_void: "void", CORBA.tk_short: "short", CORBA.tk_long: "long",
    CORBA.tk_longlong: "long long", CORBA.tk_ushort: "unsigned short",
    CORBA.tk_ulong: "unsigned long", CORBA.tk_ulonglong: "unsigned long long",
    CORBA.tk_float: "float", CORBA.tk_double: "double", CORBA.tk_boolean: "boolean",
    CORBA.tk_char: "char", CORBA.tk_wchar: "wchar", CORBA.tk_octet: "octet",
    CORBA.tk_any: "any", CORBA.tk_string: "string", CORBA.tk_wstring: "wstring",
}
MODES = {CORBA.PARAM_IN: "in", CORBA.PARAM_OUT: "out", CORBA.PARAM_INOUT: "inout"}


def ior_type_id(ior):
    """The repository ID in a stringified IOR (its first CDR field)."""
    data = binascii.unhexlify(ior[len("IOR:"):])
    order = "<" if data[0] == 1 else ">"
    (length,) = struct.unpack_from(order + "I", data, 4)
    return data[8:8 + length - 1].decode()


class Robot:
    def __init__(self, orb, name, ifr, profile):
        self.name = name
        self.repo = orb.string_to_object(ifr)._narrow(CORBA.Repository)
        with open(profile) as f:
            self.profile = json.load(f)

    def lookup(self, repo_id):
        found = self.repo.lookup_id(repo_id)
        if found is None:
            raise SystemExit("%s: its IFR has no %s" % (self.name, repo_id))
        return found

    def type_name(self, tc):
        if tc.kind() in PRIMITIVES:
            return PRIMITIVES[tc.kind()]
        if tc.kind() == CORBA.tk_sequence:
            return "sequence<%s>" % self.type_name(tc.content_type())
        # A named type: its scoped name, from the same repository.
        return self.lookup(tc.id())._get_absolute_name()

    def describe_type(self, repo_id):
        tc = self.lookup(repo_id)._narrow(CORBA.IDLType)._get_type()
        lines = ["struct %s {" % self.type_name(tc)]
        for i in range(tc.member_count()):
            lines.append("  %s %s;" % (self.type_name(tc.member_type(i)), tc.member_name(i)))
            if tc.member_type(i).kind() == CORBA.tk_struct:
                nested = self.describe_type(tc.member_type(i).id())
                lines.extend("    " + line for line in nested)
        lines.append("};")
        return lines

    def describe_interface(self, repo_id):
        desc = self.lookup(repo_id)._narrow(CORBA.InterfaceDef).describe_interface()
        lines = ["interface %s {" % self.type_name(desc.type)]
        for op in desc.operations:
            params = ", ".join("%s %s %s" % (MODES[p.mode], self.type_name(p.type), p.name)
                               for p in op.parameters)
            lines.append("  %s %s(%s);" % (self.type_name(op.result), op.name, params))
        lines.append("};")
        return lines


def call_echo(orb, robot, ior, message):
    """Calls echo through the DII, with the arguments the IFR describes."""
    obj = orb.string_to_object(ior)
    iface = robot.lookup(ior_type_id(ior))._narrow(CORBA.InterfaceDef)
    op = iface.lookup("echo")._narrow(CORBA.OperationDef)
    args = orb.create_operation_list(op)
    args.item(0).argument = CORBA.Any(args.item(0).argument.typecode(), message)
    req = obj._create_request(None, "echo", args, None)
    req.set_return_type(op._get_result())
    req.invoke()
    return req.return_value().value()


def main():
    orb = CORBA.ORB_init(sys.argv)
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--robot", nargs=3, action="append", required=True,
                    metavar=("NAME", "IFR", "PROFILE"))
    args = ap.parse_args(sys.argv[1:])
    robots = [Robot(orb, *r) for r in args.robot]

    for robot in robots:
        print("== %s (%s)" % (robot.name, robot.profile["rtc"]))
        for port in robot.profile["ports"]:
            if "dataport.data_type" in port:
                repo_id = port["dataport.data_type"]
                print("%s: %s of %s" % (port["name"], port["port_type"], repo_id))
                print("\n".join("  " + line for line in robot.describe_type(repo_id)))
            for itf in port.get("interfaces", []):
                repo_id = ior_type_id(itf["ior"])
                print("%s: %s %s of %s" % (port["name"], itf["polarity"].lower(),
                                           itf["instance_name"], repo_id))
                print("\n".join("  " + line for line in robot.describe_interface(repo_id)))
                reply = call_echo(orb, robot, itf["ior"], "hello from the tool")
                print("  DII echo -> %r" % reply)
    orb.destroy()


if __name__ == "__main__":
    main()
