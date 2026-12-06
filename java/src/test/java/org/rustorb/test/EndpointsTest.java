// org.rustorb.OrbImpl.endpoints(): the endpoints the server side publishes,
// with the port the system chose for port 0 (rustorb#277, the IOR
// interceptor of OpenRTM-aist-Java).

package org.rustorb.test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.net.InetSocketAddress;
import java.net.Socket;

import org.junit.jupiter.api.Test;
import org.omg.CORBA.BAD_PARAM;
import org.omg.CORBA.ORB;
import org.rustorb.OrbImpl;

class EndpointsTest {
    @Test
    void portZeroGivesTheChosenPort() throws Exception {
        ORB orb = ORB.init(new String[] {"-ORBendPoint", "giop:tcp:127.0.0.1:0"}, null);
        try {
            OrbImpl impl = (OrbImpl) orb;
            assertEquals(0, impl.endpoints().length);
            orb.resolve_initial_references("RootPOA");
            InetSocketAddress[] eps = impl.endpoints();
            assertEquals(1, eps.length);
            assertEquals("127.0.0.1", eps[0].getHostString());
            assertTrue(eps[0].getPort() > 0);
            // The ORB listens there.
            try (Socket s = new Socket(eps[0].getHostString(), eps[0].getPort())) {
                assertTrue(s.isConnected());
            }
        } finally {
            orb.destroy();
        }
    }

    @Test
    void severalEndpoints() throws Exception {
        ORB orb = ORB.init(new String[] {"-ORBendPoint", "giop:tcp:127.0.0.1:",
                "-ORBendPoint", "giop:tcp:127.0.0.1:"}, null);
        try {
            orb.resolve_initial_references("RootPOA");
            InetSocketAddress[] eps = ((OrbImpl) orb).endpoints();
            assertEquals(2, eps.length);
            assertTrue(eps[0].getPort() != eps[1].getPort());
        } finally {
            orb.destroy();
        }
    }

    @Test
    void objectKeyForCorbaloc() throws Exception {
        try (Orbs orbs = new Orbs()) {
            OrbImpl server = (OrbImpl) orbs.server;
            org.omg.CORBA.Object obj =
                    orbs.serverPoa.servant_to_reference(new MappingTest.MultiImpl());
            org.omg.CORBA.Object keyed = server.register_object_key("manager", obj);
            assertTrue(orbs.server.object_to_string(keyed).startsWith("IOR:"));
            InetSocketAddress ep = server.endpoints()[0];
            org.omg.CORBA.Object ref = orbs.client.string_to_object(
                    "corbaloc::" + ep.getHostString() + ":" + ep.getPort() + "/manager");
            assertFalse(ref._non_existent());
            assertTrue(ref._is_equivalent(ref));
            server.unregister_object_key("manager");
            assertTrue(ref._non_existent());
            assertThrows(BAD_PARAM.class, () -> server.register_object_key("", obj));
        }
    }
}
