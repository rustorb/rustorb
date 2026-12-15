// The Interface Repository in the Java binding (#310): the org.omg.CORBA
// classes generated from rustorb-ifr's InterfaceRepository.idl
// (Repository, InterfaceDef, ...), Object._get_interface_def and
// ORB.create_operation_list, against the rustorb-ifr daemon (built by the
// cargo step of the pom) serving crates/rustorb-ifr/tests/data.

package org.rustorb.test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import interop.EchoImpl;
import java.io.File;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.file.Path;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.omg.CORBA.ARG_IN;
import org.omg.CORBA.ARG_OUT;
import org.omg.CORBA.Any;
import org.omg.CORBA.BAD_PARAM;
import org.omg.CORBA.DefinitionKind;
import org.omg.CORBA.INTF_REPOS;
import org.omg.CORBA.InterfaceDef;
import org.omg.CORBA.InterfaceDefHelper;
import org.omg.CORBA.InterfaceDefPackage.FullInterfaceDescription;
import org.omg.CORBA.NO_IMPLEMENT;
import org.omg.CORBA.NVList;
import org.omg.CORBA.NamedValue;
import org.omg.CORBA.ORB;
import org.omg.CORBA.OperationDef;
import org.omg.CORBA.OperationDefHelper;
import org.omg.CORBA.OperationDescription;
import org.omg.CORBA.ParameterMode;
import org.omg.CORBA.Repository;
import org.omg.CORBA.RepositoryHelper;
import org.omg.CORBA.Request;
import org.omg.CORBA.StructDef;
import org.omg.CORBA.StructDefHelper;
import org.omg.CORBA.StructMember;
import org.omg.CORBA.TCKind;
import org.omg.CORBA.TypeCode;
import org.omg.PortableServer.POA;
import org.omg.PortableServer.POAHelper;

class IfrTest {
    static final String ECHO_ID = "IDL:rustorb.org/InteropTest/Echo:1.0";

    static Process daemon;
    static ORB client;
    static ORB withIfr;
    static ORB without;
    static org.omg.CORBA.Object echoIfr;
    static org.omg.CORBA.Object echoNoIfr;

    static int freePort() throws Exception {
        try (ServerSocket s = new ServerSocket(0, 1, java.net.InetAddress.getLoopbackAddress())) {
            return s.getLocalPort();
        }
    }

    static ORB server(String... args) throws Exception {
        ORB orb = ORB.init(args, null);
        POA poa = POAHelper.narrow(orb.resolve_initial_references("RootPOA"));
        poa.the_POAManager().activate();
        return orb;
    }

    static org.omg.CORBA.Object echoOf(ORB orb) throws Exception {
        POA poa = POAHelper.narrow(orb.resolve_initial_references("RootPOA"));
        String ior = orb.object_to_string(poa.servant_to_reference(new EchoImpl(orb)));
        return client.string_to_object(ior);
    }

    @BeforeAll
    static void start() throws Exception {
        Path root = Path.of(System.getProperty("rustorb.root", ".."));
        String exe = System.getProperty("os.name").startsWith("Windows") ? ".exe" : "";
        File bin = root.resolve("target/debug/rustorb-ifr" + exe).toFile();
        String data = root.resolve("crates/rustorb-ifr/tests/data").toString();
        int port = freePort();
        daemon = new ProcessBuilder(bin.getPath(), "-start", String.valueOf(port), "-load-dir", data,
                "-ORBendPoint", "giop:tcp:127.0.0.1:" + port, "-ignoreport")
                .redirectOutput(ProcessBuilder.Redirect.DISCARD)
                .redirectError(ProcessBuilder.Redirect.INHERIT)
                .start();
        for (int i = 0; ; i++) {
            assertTrue(daemon.isAlive(), "rustorb-ifr exited");
            try (Socket s = new Socket()) {
                s.connect(new InetSocketAddress("127.0.0.1", port), 100);
                break;
            } catch (java.io.IOException e) {
                assertTrue(i < 200, "rustorb-ifr did not start");
                Thread.sleep(50);
            }
        }
        String ifr = "InterfaceRepository=corbaloc::127.0.0.1:" + port + "/InterfaceRepository";
        client = ORB.init(new String[] {"-ORBInitRef", ifr}, null);
        withIfr = server("-ORBendPoint", "giop:tcp:127.0.0.1:", "-ORBInitRef", ifr);
        without = server("-ORBendPoint", "giop:tcp:127.0.0.1:");
        echoIfr = echoOf(withIfr);
        echoNoIfr = echoOf(without);
    }

    @AfterAll
    static void stop() throws Exception {
        for (ORB orb : new ORB[] {client, withIfr, without}) {
            if (orb != null) {
                orb.destroy();
            }
        }
        if (daemon != null) {
            daemon.destroy();
            daemon.waitFor();
        }
    }

    static Repository repository() throws Exception {
        return RepositoryHelper.narrow(client.resolve_initial_references("InterfaceRepository"));
    }

    @Test
    void stubs() throws Exception {
        Repository repo = repository();
        assertEquals(DefinitionKind.dk_Repository, repo.def_kind());
        InterfaceDef echo = InterfaceDefHelper.narrow(repo.lookup_id(ECHO_ID));
        assertNotNull(echo);
        assertEquals("Echo", echo.name());
        assertEquals("::InteropTest::Echo", echo.absolute_name());
        assertTrue(echo.is_a("IDL:omg.org/CORBA/Object:1.0"));
        FullInterfaceDescription desc = echo.describe_interface();
        assertEquals(ECHO_ID, desc.id);
        OperationDescription divide = null;
        for (OperationDescription op : desc.operations) {
            if (op.name.equals("divide")) {
                divide = op;
            }
        }
        assertNotNull(divide);
        assertEquals(3, divide.parameters.length);
        assertEquals("remainder", divide.parameters[2].name);
        assertEquals(ParameterMode.PARAM_OUT, divide.parameters[2].mode);
        assertEquals(1, divide.exceptions.length);
        assertEquals(TCKind.tk_long, divide.result.kind());
        assertNull(repo.lookup_id("IDL:no/such:1.0"));
        assertThrows(NO_IMPLEMENT.class, echo::destroy);
    }

    @Test
    void structMembers() throws Exception {
        // StructMember is also what ORB.create_struct_tc takes.
        StructDef point = StructDefHelper.narrow(repository().lookup("InteropTest::Point"));
        StructMember[] members = point.members();
        assertEquals(2, members.length);
        assertEquals("x", members[0].name);
        assertEquals(TCKind.tk_double, members[0].type.kind());
        assertEquals(DefinitionKind.dk_Primitive, members[0].type_def.def_kind());
        TypeCode tc = client.create_struct_tc(point.id(), point.name(), members);
        assertTrue(tc.equal(point.type()));
    }

    @Test
    void getInterfaceDef() throws Exception {
        InterfaceDef def = InterfaceDefHelper.narrow(echoIfr._get_interface_def());
        assertEquals(ECHO_ID, def.id());
        assertTrue(def._is_equivalent(repository().lookup_id(ECHO_ID)));
        INTF_REPOS e = assertThrows(INTF_REPOS.class, () -> echoNoIfr._get_interface_def());
        assertEquals(0x4f4d0001, e.minor);
    }

    @Test
    void createOperationList() throws Exception {
        InterfaceDef def = InterfaceDefHelper.narrow(echoIfr._get_interface_def());
        OperationDef divide = OperationDefHelper.narrow(def.lookup("divide"));
        NVList list = client.create_operation_list(divide);
        assertEquals(3, list.count());
        assertEquals("a", list.item(0).name());
        assertEquals(ARG_IN.value, list.item(0).flags());
        assertEquals("remainder", list.item(2).name());
        assertEquals(ARG_OUT.value, list.item(2).flags());
        assertEquals(TCKind.tk_long, list.item(2).value().type().kind());
        list.item(0).value().insert_long(17);
        list.item(1).value().insert_long(5);
        Any result = client.create_any();
        result.type(divide.result());
        NamedValue nv = client.create_named_value("", result, 0);
        Request req = echoIfr._create_request(null, "divide", list, nv);
        req.invoke();
        assertEquals(3, req.return_value().extract_long());
        assertEquals(2, list.item(2).value().extract_long());
        assertThrows(BAD_PARAM.class, () -> client.create_operation_list(null));
    }
}
