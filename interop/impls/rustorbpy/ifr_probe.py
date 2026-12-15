#!/usr/bin/env python3
"""Reads an Interface Repository through the IFR stubs of the rustorb
Python package (rustorb.CORBA, python/rustorb/ir_idl.py) and calls
_get_interface() on Echo servers (run-ifr-probe.sh). The same as the
omniORBpy probe (impls/omniorbpy/ifr_probe.py) on the rustorb package.

    ifr-probe --dump [--naming CORBALOC] [OBJECT ...] [ORB options]
    ifr-probe [--naming CORBALOC] OBJECT ... [ORB options]

--dump walks the repository the initial reference InterfaceRepository
names (give it with -ORBInitRef) from the top: every definition, depth
first in the order contents() returns them, with what its own attributes
say. Then a few Repository / InterfaceDef operations. OBJECT is a name
under the naming service (e.g. ifr/rustorb); for each, the probe prints
what _get_interface() returned or raised. The omniORBpy, omniORB C++ and
JacORB probes print the same lines.
"""

import argparse
import sys

from common import CORBA, CosNaming

parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
parser.add_argument("--dump", action="store_true")
parser.add_argument("--naming", default="corbaloc::naming:2809/NameService")
parser.add_argument("objects", nargs="*")
args, orb_args = parser.parse_known_args()
orb = CORBA.ORB_init([sys.argv[0]] + orb_args, CORBA.ORB_ID)

TK_NAMES = [
    "null", "void", "short", "long", "ushort", "ulong", "float", "double",
    "boolean", "char", "octet", "any", "TypeCode", "Principal", "objref",
    "struct", "union", "enum", "string", "sequence", "array", "alias",
    "except", "longlong", "ulonglong", "longdouble", "wchar", "wstring",
    "fixed", "value", "value_box", "native", "abstract_interface",
    "local_interface",
]
NAMED = {"objref", "struct", "union", "enum", "alias", "except", "value",
         "value_box", "native", "abstract_interface", "local_interface"}


def kind_name(tc):
    return TK_NAMES[int(tc.kind()._v)]


def tc_str(tc):
    k = kind_name(tc)
    if k in NAMED:
        return "%s:%s" % (k, tc.id())
    if k in ("string", "wstring"):
        return "%s<%d>" % (k, tc.length()) if tc.length() else k
    if k == "sequence":
        inner = tc_str(tc.content_type())
        return "sequence<%s,%d>" % (inner, tc.length()) if tc.length() else "sequence<%s>" % inner
    if k == "array":
        return "array<%s,%d>" % (tc_str(tc.content_type()), tc.length())
    if k == "fixed":
        return "fixed<%d,%d>" % (tc.fixed_digits(), tc.fixed_scale())
    return k


def unalias(tc):
    while kind_name(tc) == "alias":
        tc = tc.content_type()
    return tc


def value_str(a):
    """An any's value: integers in decimal, floating point as the shortest
    text that reads back the same, chars and strings as they are, enums by
    the enumerator's name, fixed with as many decimals as its scale."""
    tc = unalias(a.typecode())
    k = kind_name(tc)
    v = a.value()
    if k == "boolean":
        return "TRUE" if v else "FALSE"
    if k in ("float", "double", "longdouble"):
        return repr(float(v))
    if k == "enum":
        return tc.member_name(int(v._v))
    if k == "fixed":
        # omniORBpy drops the trailing zeros of a fixed value; print it
        # with the scale of its TypeCode, as the other probes do.
        text = str(v)
        scale = tc.fixed_scale()
        have = len(text.partition(".")[2])
        if scale > have:
            text += ("" if "." in text else ".") + "0" * (scale - have)
        return text
    return str(v)


def dk(obj):
    return str(obj._get_def_kind())[3:]


def id_or_none(obj):
    return "-" if obj is None else obj._get_id()


def ids(seq):
    return " ".join(x._get_id() for x in seq) or "-"


NARROW = {
    "Module": CORBA.ModuleDef, "Constant": CORBA.ConstantDef,
    "Struct": CORBA.StructDef, "Union": CORBA.UnionDef, "Enum": CORBA.EnumDef,
    "Alias": CORBA.AliasDef, "Exception": CORBA.ExceptionDef,
    "Native": CORBA.NativeDef, "Interface": CORBA.InterfaceDef,
    "AbstractInterface": CORBA.AbstractInterfaceDef,
    "LocalInterface": CORBA.LocalInterfaceDef,
    "Operation": CORBA.OperationDef,
    "Attribute": CORBA.AttributeDef, "Value": CORBA.ValueDef,
    "ValueBox": CORBA.ValueBoxDef, "ValueMember": CORBA.ValueMemberDef,
}
CONTAINERS = ("Module", "Struct", "Union", "Exception", "Interface",
              "AbstractInterface", "LocalInterface", "Value")


def out(depth, text):
    print("  " * depth + text)


def line(depth, label, f):
    """Prints label and what f() returns, or the exception it raised."""
    try:
        text = f()
    except CORBA.SystemException as e:
        text = "!%s minor 0x%08x" % (type(e).__name__, e.minor)
    out(depth, "%s %s" % (label, text))


def items(depth, label, f):
    """f()'s sequence, or [] after printing the exception it raised."""
    try:
        return f()
    except CORBA.SystemException as e:
        out(depth, "%s !%s minor 0x%08x" % (label, type(e).__name__, e.minor))
        return []


def dump(container, depth):
    for c in container.contents(CORBA.dk_all, True):
        try:
            kind = dk(c)
        except CORBA.SystemException as e:
            out(depth, "? %s %s def_kind %s minor 0x%08x" % (
                c._get_absolute_name(), c._get_id(), type(e).__name__, e.minor))
            continue
        d = c._narrow(NARROW[kind])
        out(depth, "%s %s %s %s" % (kind, d._get_absolute_name(), d._get_id(), d._get_version()))
        sub = depth + 2
        if kind == "Constant":
            line(sub, "type", lambda: tc_str(d._get_type()))
            line(sub, "value", lambda: value_str(d._get_value()))
        elif kind in ("Struct", "Exception"):
            for m in items(sub, "members", d._get_members):
                out(sub, "member %s %s" % (m.name, tc_str(m.type)))
        elif kind == "Union":
            line(sub, "discriminator", lambda: tc_str(d._get_discriminator_type()))
            for m in items(sub, "members", d._get_members):
                label = "default" if kind_name(m.label.typecode()) == "octet" else value_str(m.label)
                out(sub, "case %s %s %s" % (label, m.name, tc_str(m.type)))
        elif kind == "Enum":
            line(sub, "members", lambda: " ".join(d._get_members()))
        elif kind == "Alias":
            line(sub, "original", lambda: tc_str(d._get_original_type_def()._get_type()))
        elif kind == "ValueBox":
            line(sub, "original", lambda: tc_str(d._get_original_type_def()._get_type()))
        elif kind in ("Interface", "AbstractInterface", "LocalInterface"):
            line(sub, "bases", lambda: ids(d._get_base_interfaces()))
        elif kind == "Operation":
            line(sub, "result", lambda: tc_str(d._get_result()))
            line(sub, "mode", lambda: d._get_mode())
            for p in items(sub, "params", d._get_params):
                out(sub, "param %s %s %s" % (str(p.mode)[6:].lower(), p.name, tc_str(p.type)))
            line(sub, "raises", lambda: ids(d._get_exceptions()))
            line(sub, "contexts", lambda: (" ".join(d._get_contexts()) or "-"))
        elif kind == "Attribute":
            line(sub, "type", lambda: tc_str(d._get_type()))
            line(sub, "mode", lambda: d._get_mode())
        elif kind == "ValueMember":
            line(sub, "type", lambda: tc_str(d._get_type()))
            line(sub, "access", lambda: ("public" if d._get_access() == CORBA.PUBLIC_MEMBER else "private"))
        elif kind == "Value":
            line(sub, "base", lambda: id_or_none(d._get_base_value()))
            line(sub, "abstract_bases", lambda: ids(d._get_abstract_base_values()))
            line(sub, "supported", lambda: ids(d._get_supported_interfaces()))
            out(sub, "flags abstract=%d custom=%d truncatable=%d" % (
                d._get_is_abstract(), d._get_is_custom(), d._get_is_truncatable()))
            for i in items(sub, "initializers", d._get_initializers):
                out(sub, "factory %s(%s)" % (
                    i.name, ", ".join("%s %s" % (tc_str(m.type), m.name) for m in i.members)))
        if kind in CONTAINERS:
            dump(d, depth + 1)


def outcome(f):
    try:
        return "-> %s" % f()
    except CORBA.SystemException as e:
        return "%s minor 0x%08x" % (type(e).__name__, e.minor)
    except CORBA.UserException as e:
        return type(e).__name__


if args.dump:
    repo = orb.resolve_initial_references("InterfaceRepository")._narrow(CORBA.Repository)
    print("== dump")
    dump(repo, 0)
    print("== repository")
    echo_id = "IDL:rustorb.org/InteropTest/Echo:1.0"

    def found(c):
        return "-" if c is None else "%s %s" % (dk(c), c._get_absolute_name())

    print("lookup_id Echo %s" % outcome(lambda: found(repo.lookup_id(echo_id))))
    print("lookup_id unknown %s" % outcome(lambda: found(repo.lookup_id("IDL:no/such:1.0"))))
    print("lookup ::InteropTest::Point %s" % outcome(lambda: found(repo.lookup("::InteropTest::Point"))))
    print("lookup InteropTest::Echo::echo_long %s" % outcome(
        lambda: found(repo.lookup("InteropTest::Echo::echo_long"))))
    print("lookup_name Color %s" % outcome(lambda: " ".join(
        sorted(c._get_absolute_name() for c in repo.lookup_name("Color", -1, CORBA.dk_all, False)))))
    print("get_primitive pk_long %s" % outcome(lambda: tc_str(repo.get_primitive(CORBA.pk_long)._get_type())))

    def canonical():
        record = repo.lookup_id("IDL:rustorb.org/InteropTest/Record:1.0")._narrow(CORBA.StructDef)
        tc = repo.get_canonical_typecode(record._get_type())
        return "%s members=%d" % (tc_str(tc), tc.member_count())

    print("get_canonical_typecode Record %s" % outcome(canonical))
    echo = repo.lookup_id(echo_id)._narrow(CORBA.InterfaceDef)
    print("is_a Echo %s" % outcome(lambda: echo.is_a(echo_id)))

    def described():
        fid = echo.describe_interface()
        return "%s operations=%d attributes=%d first=%s" % (
            fid.id, len(fid.operations), len(fid.attributes), fid.operations[0].name)

    print("describe_interface Echo %s" % outcome(described))
    print("describe Echo %s" % outcome(lambda: str(echo.describe().kind)[3:]))
    print("create_struct %s" % outcome(lambda: repo.create_struct("IDL:X:1.0", "X", "1.0", [])))
    print("destroy %s" % outcome(lambda: echo.destroy()))

if args.objects:
    naming = orb.string_to_object(args.naming)._narrow(CosNaming.NamingContext)
    print("== get_interface")
    for name in args.objects:
        obj = naming.resolve([CosNaming.NameComponent(n, "") for n in name.split("/")])

        def interface():
            i = obj._get_interface()
            return "-" if i is None else i._narrow(CORBA.InterfaceDef)._get_id()

        print("%s %s" % (name, outcome(interface)))
