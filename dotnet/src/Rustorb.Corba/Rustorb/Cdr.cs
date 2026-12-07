// Values of IDL types to and from plain CDR bytes, without an ORB.
//
// The bytes are plain CDR from offset 0 (not an encapsulation: no leading
// byte-order octet) in the byte order asked for, with the native code sets
// (UTF-8 and UTF-16). That is the form OpenRTM-aist's data ports carry
// (CORBA_CdrMemoryStream) and what librtmc passes to the language side
// (docs/openrtm-ruby-dotnet.md).
//
//     byte[] b = Rustorb.Cdr.Encode(RTC.TimedLongHelper.write, v, littleEndian: true);
//     RTC.TimedLong v = Rustorb.Cdr.Decode(RTC.TimedLongHelper.read, b, littleEndian: true);
//
// A value that does not fit its type, or bytes that do not hold one, are
// Corba.MARSHAL (COMPLETED_NO).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#nullable enable

using System;
using Rustorb.Native;

namespace Rustorb
{
    /// <summary>Values to and from plain CDR bytes (aligned from offset 0, no
    /// byte-order octet), without an ORB.</summary>
    public static unsafe class Cdr
    {
        /// <summary>The byte order of this host (true: little endian).</summary>
        public static bool NativeLittleEndian => BitConverter.IsLittleEndian;

        /// <summary>The CDR bytes of value, written by write (the write of a
        /// generated helper, such as RTC.TimedLongHelper.write).</summary>
        public static byte[] Encode<T>(Action<CdrOutput, T> write, T value, bool? littleEndian = null)
        {
            ArgumentNullException.ThrowIfNull(write);
            return Write(o => write(o, value), littleEndian);
        }

        /// <summary>The value that bytes hold, read by read (the read of a
        /// generated helper, such as RTC.TimedLongHelper.read).</summary>
        public static T Decode<T>(Func<CdrInput, T> read, ReadOnlySpan<byte> bytes, bool? littleEndian = null)
        {
            ArgumentNullException.ThrowIfNull(read);
            T result = default!;
            Read(bytes, i => { result = read(i); }, littleEndian);
            return result;
        }

        /// <summary>The CDR bytes of the value of the any, without its
        /// TypeCode.</summary>
        public static byte[] EncodeAny(Corba.Any value, bool? littleEndian = null) =>
            Write(o => o.write_any_value(value), littleEndian);

        /// <summary>The value of the type tc that bytes hold, as an any.</summary>
        public static Corba.Any DecodeAny(Corba.TypeCode tc, ReadOnlySpan<byte> bytes, bool? littleEndian = null)
        {
            Corba.Any result = null!;
            Read(bytes, i => { result = i.read_any_value(tc); }, littleEndian);
            return result;
        }

        /// <summary>The bytes write writes on a CDR output stream (several values
        /// one after the other are aligned as in a request body).</summary>
        public static byte[] Write(Action<CdrOutput> write, bool? littleEndian = null)
        {
            ArgumentNullException.ThrowIfNull(write);
            var c = new Call
            {
                write = o =>
                {
                    write(o);
                    if (o.failed)
                    {
                        throw Bad("CDR encoding failed");
                    }
                },
            };
            return Callbacks.With(c, ctx =>
            {
                RorbBytes b;
                RorbException exc;
                int st = Ffi.rorb_cdr_encode((nint)Callbacks.Write, ctx, (littleEndian ?? NativeLittleEndian) ? 1 : 0, &b, &exc);
                if (st == Status.CALLBACK_FAILED)
                {
                    Ffi.rorb_exception_clear(&exc);
                    c.ThrowError();
                }
                Errors.Check(st, ref exc);
                return Strings.Bytes(b);
            });
        }

        /// <summary>Calls read with a CDR input stream over bytes; a stream that
        /// fails (too short, a bad value) is Corba.MARSHAL.</summary>
        public static void Read(ReadOnlySpan<byte> bytes, Action<CdrInput> read, bool? littleEndian = null)
        {
            ArgumentNullException.ThrowIfNull(read);
            nint input;
            RorbException exc;
            fixed (byte* p = bytes)
            {
                Errors.Check(Ffi.rorb_in_from_bytes(p, (nuint)bytes.Length, (littleEndian ?? NativeLittleEndian) ? 1 : 0, 0, &input, &exc), ref exc);
            }
            try
            {
                var i = new CdrInput(input);
                read(i);
                if (i.failed)
                {
                    throw Bad("bad CDR bytes");
                }
            }
            finally
            {
                Ffi.rorb_in_release(input);
            }
        }

        private static Corba.MARSHAL Bad(string why) => new(why, 0, Corba.CompletionStatus.COMPLETED_NO);
    }
}
