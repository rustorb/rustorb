"""Tests of the Interface Repository in the rustorb package: the IFR stubs
of ``CORBA`` (``Repository``, ``InterfaceDef``... generated into
``rustorb/ir_idl.py``), ``Object._get_interface()`` and
``ORB.create_operation_list()``.

The repository is the rustorb-ifr daemon (``cargo build -p rustorb-ifr
--bin rustorb-ifr``; ``RUSTORB_IFR`` names the binary, the default is
target/debug/rustorb-ifr) serving crates/rustorb-ifr/tests/data, on a free
loopback port. A server ORB names it with ``-ORBInitRef
InterfaceRepository``; a second server ORB uses a Repository written in
Python (the skeletons of ``CORBA__POA``) and a third has none. Run like
test_orb.py.
"""

import filecmp
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
_idl_dir = os.environ.get("RUSTORB_IDL_DIR")
RUSTORB_IDL_PATH = [os.path.join(_idl_dir, "python")] if _idl_dir else []
for p in [os.path.join(ROOT, "python")] + RUSTORB_IDL_PATH:
    if p not in sys.path:
        sys.path.insert(0, p)

from rustorb import CORBA, PortableServer  # noqa: E402

try:
    from rustorb_idl import cli
    import idl_parser  # noqa: F401
except ImportError:
    cli = None

EXE = ".exe" if os.name == "nt" else ""
IFR_BIN = os.environ.get("RUSTORB_IFR") or os.path.join(ROOT, "target", "debug", "rustorb-ifr" + EXE)
IFR_DATA = os.path.join(ROOT, "crates", "rustorb-ifr", "tests", "data")

MISSING = None
if CORBA._native is None:
    MISSING = "the native module is not built (python/build-native.sh)"
elif cli is None:
    MISSING = "idl_parser is not importable"
elif not os.path.exists(IFR_BIN):
    MISSING = "rustorb-ifr is not built (cargo build -p rustorb-ifr --bin rustorb-ifr)"
if MISSING and os.environ.get("RUSTORB_REQUIRE_NATIVE"):
    raise ImportError(MISSING)

OUT = tempfile.mkdtemp(prefix="rustorb-ifr-test-")
ECHO_ID = "IDL:rustorb.org/InteropTest/Echo:1.0"

daemon = None
orbs = {}
T = T__POA = None
objects = {}


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_for(port):
    for _ in range(200):
        if daemon.poll() is not None:
            raise AssertionError("rustorb-ifr exited: %s" % daemon.stderr.read())
        try:
            socket.create_connection(("127.0.0.1", port), 0.1).close()
            return
        except OSError:
            time.sleep(0.05)
    raise AssertionError("rustorb-ifr did not start")


def setUpModule():
    global daemon, T, T__POA
    if MISSING:
        raise unittest.SkipTest(MISSING)
    idl_dir = os.path.join(ROOT, "interop", "idl")
    if cli.main(["-bpython", "-C", OUT, "-I" + idl_dir, os.path.join(idl_dir, "InteropTest.idl")]) != 0:
        raise AssertionError("rustorb-idl failed")
    sys.path.insert(0, OUT)
    import InteropTest
    import InteropTest__POA

    T, T__POA = InteropTest, InteropTest__POA

    port = free_port()
    daemon = subprocess.Popen(
        [IFR_BIN, "-start", str(port), "-load-dir", IFR_DATA,
         "-ORBendPoint", "giop:tcp:127.0.0.1:%d" % port, "-ignoreport"],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, universal_newlines=True,
    )
    wait_for(port)
    ifr = "InterfaceRepository=corbaloc::127.0.0.1:%d/InterfaceRepository" % port

    # The client: no InterfaceRepository of its own except for the stub
    # tests, which resolve the daemon through it.
    orbs["client"] = CORBA.ORB_init(["-ORBInitRef", ifr], "ifr-client")
    # Servers: one with rustorb-ifr, one with the Python repository, one
    # without.
    orbs["ifr"] = CORBA.ORB_init(["-ORBendPoint", "giop:tcp:127.0.0.1:", "-ORBInitRef", ifr], "ifr-server")
    orbs["noifr"] = CORBA.ORB_init(["-ORBendPoint", "giop:tcp:127.0.0.1:"], "noifr-server")
    for name in ("ifr", "noifr"):
        objects[name] = remote(orbs[name], activate(orbs[name], Echo()))

    # The repository in Python lives in the noifr ORB; the pyifr ORB names
    # it as its InterfaceRepository.
    repo_ref = activate(orbs["noifr"], PyRepository())
    orbs["pyifr"] = CORBA.ORB_init(
        ["-ORBendPoint", "giop:tcp:127.0.0.1:",
         "-ORBInitRef", "InterfaceRepository=" + orbs["noifr"].object_to_string(repo_ref)],
        "pyifr-server",
    )
    objects["pyifr"] = remote(orbs["pyifr"], activate(orbs["pyifr"], Echo()))


def tearDownModule():
    for orb in orbs.values():
        orb.destroy()
    if daemon is not None:
        daemon.terminate()
        daemon.wait()
        daemon.stderr.close()


def activate(orb, servant):
    poa = orb.resolve_initial_references("RootPOA")
    poa._get_the_POAManager().activate()
    return poa.id_to_reference(poa.activate_object(servant))


def remote(orb, obj):
    """``obj`` of ``orb`` as the client ORB sees it."""
    return orbs["client"].string_to_object(orb.object_to_string(obj))


def repository():
    return orbs["client"].resolve_initial_references("InterfaceRepository")._narrow(CORBA.Repository)


class Echo(object):
    """Defined in setUpModule's time: an Echo servant with the operations
    the DII test calls."""

    def __new__(cls):
        class _Echo(T__POA.Echo):
            def echo_long(self, v):
                return v

            def divide(self, a, b):
                if b == 0:
                    raise T.DivideByZero()
                return a // b, a % b

            def swap(self, a, b):
                return a + b, b, a

        return _Echo()


class PyRepository(object):
    """A Repository written in Python that knows nothing."""

    def __new__(cls):
        import rustorb.CORBA__POA as CORBA__POA

        class _Repository(CORBA__POA.Repository):
            def lookup_id(self, search_id):
                return None

        return _Repository()


class LazyLoadTest(unittest.TestCase):
    def test_import_does_not_load_the_ifr(self):
        code = (
            "import sys; from rustorb import CORBA; "
            "assert 'rustorb.ir_idl' not in sys.modules; "
            "CORBA.Repository; assert 'rustorb.ir_idl' in sys.modules; "
            "from rustorb.CORBA import dk_Interface; "
            "import rustorb.CORBA__POA as P; P.InterfaceDef"
        )
        env = dict(os.environ, PYTHONPATH=os.path.join(ROOT, "python"))
        subprocess.run([sys.executable, "-c", code], check=True, env=env)

    def test_unknown_name(self):
        with self.assertRaises(AttributeError):
            CORBA.no_such_name
        self.assertFalse(hasattr(CORBA, "no_such_name"))

    def test_member_classes(self):
        # The classes of create_struct_tc and friends are the IFR's, with
        # type_def (and access) still optional.
        self.assertEqual(CORBA.StructMember._NP_RepositoryId, "IDL:omg.org/CORBA/StructMember:1.0")
        m = CORBA.StructMember("a", CORBA.TC_long)
        self.assertIsNone(m.type_def)
        v = CORBA.ValueMember("a", "", "", "", CORBA.TC_long)
        self.assertEqual(v.access, CORBA.PUBLIC_MEMBER)
        tc = CORBA.ORB_init([], "ifr-tc").create_struct_tc(
            "IDL:S:1.0", "S", [CORBA.StructMember("a", CORBA.TC_long, None)])
        self.assertEqual(tc.member_name(0), "a")

    def test_definitions(self):
        self.assertEqual(int(CORBA.dk_LocalInterface._v), 25)
        self.assertEqual(CORBA._tc_InterfaceDef.id(), "IDL:omg.org/CORBA/InterfaceDef:1.0")
        self.assertTrue(issubclass(CORBA._objref_InterfaceDef, CORBA.Object))
        self.assertTrue(CORBA.pk_long is not None)

    @unittest.skipIf(cli is None, "idl_parser is not importable")
    def test_generated_code_is_up_to_date(self):
        out = tempfile.mkdtemp(prefix="rustorb-ir-gen-")
        idl = os.path.join(ROOT, "crates", "rustorb-ifr", "idl", "InterfaceRepository.idl")
        self.assertEqual(cli.main(["-bpython", "-C", out, idl]), 0)
        self.assertTrue(
            filecmp.cmp(os.path.join(out, "InterfaceRepository_idl.py"),
                        os.path.join(ROOT, "python", "rustorb", "ir_idl.py"), shallow=False),
            "rustorb/ir_idl.py is out of date: run python/generate-ir.sh",
        )


class StubTest(unittest.TestCase):
    """The IFR stubs against rustorb-ifr."""

    def test_lookup_id(self):
        repo = repository()
        self.assertEqual(repo._get_def_kind(), CORBA.dk_Repository)
        echo = repo.lookup_id(ECHO_ID)
        self.assertIsInstance(echo, CORBA._objref_Contained)
        self.assertEqual(echo._get_def_kind(), CORBA.dk_Interface)
        echo = echo._narrow(CORBA.InterfaceDef)
        self.assertEqual(echo._get_absolute_name(), "::InteropTest::Echo")
        self.assertTrue(echo.is_a(ECHO_ID))
        self.assertIsNone(repo.lookup_id("IDL:no/such:1.0"))

    def test_describe_interface(self):
        echo = repository().lookup_id(ECHO_ID)._narrow(CORBA.InterfaceDef)
        fid = echo.describe_interface()
        self.assertIsInstance(fid, CORBA.InterfaceDef.FullInterfaceDescription)
        self.assertEqual(fid.id, ECHO_ID)
        ops = {o.name: o for o in fid.operations}
        divide = ops["divide"]
        self.assertIsInstance(divide, CORBA.OperationDescription)
        self.assertEqual([(p.name, p.mode) for p in divide.parameters],
                         [("a", CORBA.PARAM_IN), ("b", CORBA.PARAM_IN), ("remainder", CORBA.PARAM_OUT)])
        self.assertEqual(divide.result.kind(), CORBA.tk_long)
        self.assertEqual([e.id for e in divide.exceptions], ["IDL:rustorb.org/InteropTest/DivideByZero:1.0"])
        # describe(): the Description's value is an Any of the
        # InterfaceDescription.
        d = echo.describe()
        self.assertEqual(d.kind, CORBA.dk_Interface)
        self.assertIsInstance(d.value.value(), CORBA.InterfaceDescription)

    def test_contents(self):
        repo = repository()
        module = repo.lookup("InteropTest")._narrow(CORBA.ModuleDef)
        kinds = {c._get_name(): c._get_def_kind() for c in module.contents(CORBA.dk_all, True)}
        self.assertEqual(kinds["Echo"], CORBA.dk_Interface)
        self.assertEqual(kinds["Point"], CORBA.dk_Struct)
        point = repo.lookup("::InteropTest::Point")._narrow(CORBA.StructDef)
        members = point._get_members()
        self.assertIsInstance(members[0], CORBA.StructMember)
        self.assertEqual([m.name for m in members], ["x", "y"])
        self.assertEqual(point._get_type().id(), "IDL:rustorb.org/InteropTest/Point:1.0")

    def test_union_and_constant(self):
        repo = repository()
        for c in repo.lookup("InteropTest")._narrow(CORBA.Container).contents(CORBA.dk_Union, True):
            u = c._narrow(CORBA.UnionDef)
            members = u._get_members()
            self.assertIsInstance(members[0], CORBA.UnionMember)
            self.assertIsInstance(members[0].label, CORBA.Any)
            break
        else:
            self.fail("no union in InteropTest")
        consts = repo.lookup("InteropTest")._narrow(CORBA.Container).contents(CORBA.dk_Constant, True)
        self.assertTrue(consts)
        for c in consts:
            self.assertIsInstance(c._narrow(CORBA.ConstantDef)._get_value(), CORBA.Any)

    def test_primitive(self):
        p = repository().get_primitive(CORBA.pk_long)
        self.assertEqual(p._get_kind(), CORBA.pk_long)
        self.assertEqual(p._get_type().kind(), CORBA.tk_long)

    def test_write_operations(self):
        repo = repository()
        with self.assertRaises(CORBA.NO_IMPLEMENT):
            repo.create_struct("IDL:X:1.0", "X", "1.0", [])
        with self.assertRaises(CORBA.NO_IMPLEMENT):
            repo.lookup_id(ECHO_ID).destroy()


class GetInterfaceTest(unittest.TestCase):
    def test_server_with_ifr(self):
        i = objects["ifr"]._get_interface()
        self.assertIsInstance(i, CORBA._objref_InterfaceDef)
        self.assertEqual(i._get_id(), ECHO_ID)
        self.assertEqual(i._get_name(), "Echo")

    def test_narrowed_stub(self):
        echo = objects["ifr"]._narrow(T.Echo)
        self.assertEqual(echo._get_interface()._get_id(), ECHO_ID)

    def test_server_without_ifr(self):
        with self.assertRaises(CORBA.INTF_REPOS) as cm:
            objects["noifr"]._get_interface()
        self.assertEqual(cm.exception.minor, 0x4F4D0001)

    def test_no_entry(self):
        # The Python repository has no definition: INTF_REPOS minor 2.
        with self.assertRaises(CORBA.INTF_REPOS) as cm:
            objects["pyifr"]._get_interface()
        self.assertEqual(cm.exception.minor, 0x4F4D0002)

    def test_local_object(self):
        # A servant's own reference in its ORB (no network call to the
        # object, the ORB still asks its IFR).
        poa = orbs["ifr"].resolve_initial_references("RootPOA")
        ref = poa.id_to_reference(poa.activate_object(Echo()))
        self.assertEqual(ref._get_interface()._get_id(), ECHO_ID)


class CreateOperationListTest(unittest.TestCase):
    def operation(self, name):
        echo = objects["ifr"]._get_interface()
        return echo.lookup(name)._narrow(CORBA.OperationDef)

    def test_list(self):
        nv = orbs["client"].create_operation_list(self.operation("divide"))
        self.assertIsInstance(nv, CORBA.NVList)
        self.assertEqual(nv.count(), 3)
        self.assertEqual([(nv.item(i).name, nv.item(i).arg_modes) for i in range(3)],
                         [("a", CORBA.ARG_IN), ("b", CORBA.ARG_IN), ("remainder", CORBA.ARG_OUT)])
        self.assertEqual(nv.item(2).argument.typecode().kind(), CORBA.tk_long)

    def test_dii_call(self):
        op = self.operation("divide")
        nv = orbs["client"].create_operation_list(op)
        for i, v in ((0, 17), (1, 5)):
            nv.item(i).argument = CORBA.Any(nv.item(i).argument.typecode(), v)
        req = objects["ifr"]._create_request(None, "divide", nv, None)
        req.set_return_type(op._get_result())
        req.invoke()
        self.assertEqual(req.return_value().value(), 3)
        self.assertEqual(nv.item(2).argument.value(), 2)

    def test_inout(self):
        nv = orbs["client"].create_operation_list(self.operation("swap"))
        self.assertEqual([nv.item(i).arg_modes for i in range(nv.count())], [CORBA.ARG_INOUT] * 2)

    def test_nil(self):
        with self.assertRaises(CORBA.BAD_PARAM):
            orbs["client"].create_operation_list(None)


if __name__ == "__main__":
    unittest.main()
