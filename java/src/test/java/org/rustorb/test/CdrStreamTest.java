// org.rustorb.CdrOutputStream: the bytes of plain CDR in either byte order,
// and reading them back (rustorb#276, the data ports of OpenRTM-aist-Java).

package org.rustorb.test;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;

import mapping.CxxMapping.Pair;
import mapping.CxxMapping.PairHelper;
import org.junit.jupiter.api.Test;
import org.omg.CORBA.MARSHAL;
import org.omg.CORBA.ORB;
import org.omg.CORBA.portable.InputStream;
import org.rustorb.CdrOutputStream;

class CdrStreamTest {
    /** A subclass under another name, as OpenRTM-aist-Java uses it. */
    static final class Named extends CdrOutputStream {
        Named(ORB orb, boolean littleEndian) {
            super(orb, littleEndian);
        }
    }

    @Test
    void bytesInEitherOrder() {
        ORB orb = ORB.init(new String[0], null);
        try {
            for (boolean little : new boolean[] {true, false}) {
                CdrOutputStream out = new CdrOutputStream(orb, little);
                assertEquals(little, out.isLittleEndian());
                assertArrayEquals(new byte[0], out.toByteArray());
                out.write_octet((byte) 7);
                out.write_long(0x01020304);
                out.write_short((short) 0x0506);
                out.write_string("ab");
                byte[] b = out.toByteArray();
                // octet, 3 bytes of padding (alignment from offset 0), long,
                // short, 2 bytes of padding, ulong length 3, "ab\0".
                assertEquals(19, b.length);
                assertEquals(7, b[0]);
                byte[] lng = little ? new byte[] {4, 3, 2, 1} : new byte[] {1, 2, 3, 4};
                assertArrayEquals(lng, Arrays.copyOfRange(b, 4, 8));
                byte[] sht = little ? new byte[] {6, 5} : new byte[] {5, 6};
                assertArrayEquals(sht, Arrays.copyOfRange(b, 8, 10));
                byte[] len = little ? new byte[] {3, 0, 0, 0} : new byte[] {0, 0, 0, 3};
                assertArrayEquals(len, Arrays.copyOfRange(b, 12, 16));
                assertArrayEquals(new byte[] {'a', 'b', 0}, Arrays.copyOfRange(b, 16, 19));

                InputStream in = out.create_input_stream();
                assertEquals(7, in.read_octet());
                assertEquals(0x01020304, in.read_long());
                assertEquals(0x0506, in.read_short());
                assertEquals("ab", in.read_string());
                assertThrows(MARSHAL.class, in::read_long);
            }
        } finally {
            orb.destroy();
        }
    }

    @Test
    void helperRoundTripThroughBytes() {
        ORB orb = ORB.init(new String[0], null);
        try {
            for (boolean little : new boolean[] {true, false}) {
                // The sender serializes a value; the receiver gets the bytes,
                // writes them into a stream of the same byte order and reads.
                CdrOutputStream out = new Named(orb, little);
                out.write_ulonglong(42L);
                PairHelper.write(out, new Pair(-1, 1 << 20));
                out.write_double(2.5);
                out.write_wstring("ワイド");
                byte[] sent = out.toByteArray();

                CdrOutputStream recv = new Named(orb, little);
                recv.write_octet_array(sent, 0, sent.length);
                assertArrayEquals(sent, recv.toByteArray());
                for (InputStream in : new InputStream[] {recv.create_input_stream(),
                        CdrOutputStream.inputStream(orb, sent, little)}) {
                    assertEquals(42L, in.read_ulonglong());
                    Pair p = PairHelper.read(in);
                    assertEquals(-1, p.first);
                    assertEquals(1 << 20, p.second);
                    assertEquals(2.5, in.read_double());
                    assertEquals("ワイド", in.read_wstring());
                }
            }
        } finally {
            orb.destroy();
        }
    }

    @Test
    void wrongOrderReadsOtherValues() {
        ORB orb = ORB.init(new String[0], null);
        try {
            CdrOutputStream out = new CdrOutputStream(orb, true);
            out.write_long(1);
            InputStream in = CdrOutputStream.inputStream(orb, out.toByteArray(), false);
            assertEquals(1 << 24, in.read_long());
            assertFalse(new CdrOutputStream(orb, false).isLittleEndian());
            assertTrue(new CdrOutputStream(true).isLittleEndian());
        } finally {
            orb.destroy();
        }
    }
}
