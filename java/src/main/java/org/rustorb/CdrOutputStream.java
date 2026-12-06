// A CDR output stream whose bytes the program takes: plain CDR from offset 0
// (not an encapsulation: no byte-order octet) in the byte order chosen when
// it is made, with the native code sets (UTF-8 and UTF-16). For programs
// that serialize IDL data themselves and send the bytes as an octet
// sequence, such as the data ports of OpenRTM-aist (rustorb#276).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

package org.rustorb;

import java.lang.ref.Reference;

import org.omg.CORBA.portable.InputStream;

/**
 * A CDR output stream that yields its bytes.
 *
 * <p>Write values with the stream's {@code write_*} methods or with generated
 * {@code Helper.write}; {@link #toByteArray()} gives the bytes: plain CDR
 * from offset 0 (alignment counts from the first byte, and there is no
 * byte-order octet), in the byte order given to the constructor, with UTF-8
 * for {@code char}/{@code string} and UTF-16 for {@code wchar}/{@code
 * wstring}. {@link #create_input_stream()} reads them back, and {@link
 * #inputStream(org.omg.CORBA.ORB, byte[], boolean)} reads bytes received
 * from elsewhere.
 *
 * <p>Subclassing is allowed (for example to give the class the name a
 * program expects).
 */
public class CdrOutputStream extends PortableOutputStream {
    private final boolean littleEndian;

    /**
     * A stream of the ORB orb (object references written on it belong to it;
     * may be null: the first ORB initialised) in the byte order littleEndian.
     */
    public CdrOutputStream(org.omg.CORBA.ORB orb, boolean littleEndian) {
        super(orb instanceof OrbImpl ? (OrbImpl) orb : null);
        this.littleEndian = littleEndian;
    }

    /** A stream of the first ORB initialised in the byte order littleEndian. */
    public CdrOutputStream(boolean littleEndian) {
        this(null, littleEndian);
    }

    /** Whether the bytes are little endian. */
    public boolean isLittleEndian() {
        return littleEndian;
    }

    /** The bytes written so far (a new array on each call). */
    public byte[] toByteArray() {
        OrbImpl o = orb != null ? orb : OrbImpl.defaultOrb();
        Call call = replay(o);
        byte[] data = Native.cdrEncode(call, littleEndian);
        Bridge.rethrow(call);
        return data;
    }

    /** A stream over {@link #toByteArray()}, in this stream's byte order. */
    @Override
    public InputStream create_input_stream() {
        return inputStream(orb, toByteArray(), littleEndian);
    }

    /**
     * A stream over data, in the form {@link #toByteArray()} gives (plain
     * CDR from offset 0) in the byte order littleEndian. Object references
     * read from it belong to orb (may be null: the first ORB initialised).
     * The stream copies data.
     */
    public static InputStream inputStream(org.omg.CORBA.ORB orb, byte[] data,
            boolean littleEndian) {
        OrbImpl o = orb instanceof OrbImpl ? (OrbImpl) orb : OrbImpl.defaultOrb();
        long h;
        try {
            h = Native.inFromBytes(data, littleEndian, o != null ? o.handle() : 0);
        } finally {
            Reference.reachabilityFence(o);
        }
        return new OwnedInputStream(h, o, null);
    }
}
