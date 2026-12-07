// Rustorb.Cdr: values to and from plain CDR bytes without an ORB (what
// OpenRTM-aist's data ports carry, docs/openrtm-ruby-dotnet.md).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#nullable enable

using System;
using System.Linq;
using InteropTest;
using Omg.Types;
using Xunit;
using Record = InteropTest.Record;

namespace Rustorb.Tests
{
    public class CdrTests
    {
        private static Record MakeRecord() =>
            new(7, "ab", Color.GREEN, new Point(1.0, 2.0), new Sequence<int> { 1, 2 }, true);

        private static byte[] Le(params object[] parts) => parts.SelectMany(p => p switch
        {
            int i => BitConverter.GetBytes(i),
            uint u => BitConverter.GetBytes(u),
            double d => BitConverter.GetBytes(d),
            byte[] b => b,
            _ => throw new ArgumentException(p.ToString()),
        }).ToArray();

        // The bytes, aligned from offset 0 with no byte-order octet in front.
        [Fact]
        public void LayoutLittleEndian()
        {
            Assert.True(BitConverter.IsLittleEndian);
            byte[] expected = Le(7, 3u, new byte[] { (byte)'a', (byte)'b', 0, 0 }, 1u, 1.0, 2.0, 2u, 1, 2, new byte[] { 1 });
            Assert.Equal(expected, Cdr.Encode(RecordHelper.write, MakeRecord(), littleEndian: true));
        }

        [Fact]
        public void LayoutBigEndian()
        {
            Assert.Equal(new byte[] { 0, 0, 0, 7 }, Cdr.Encode((o, v) => o.write_long(v), 7, littleEndian: false));
        }

        [Fact]
        public void RoundTripBothOrders()
        {
            foreach (bool le in new[] { true, false })
            {
                byte[] b = Cdr.Encode(RecordHelper.write, MakeRecord(), le);
                Record r = Cdr.Decode(RecordHelper.read, b, le);
                Assert.Equal(MakeRecord(), r);
            }
            Assert.Equal(new Point(3, 4), Cdr.Decode(PointHelper.read, Cdr.Encode(PointHelper.write, new Point(3, 4))));
        }

        // Several values on one stream, each aligned as in a request body.
        [Fact]
        public void Values()
        {
            byte[] b = Cdr.Write(o =>
            {
                o.write_octet(9);
                o.write_double(0.5);
                PointHelper.write(o, new Point(1, 2));
            }, littleEndian: true);
            Assert.Equal(32, b.Length);
            byte octet = 0;
            double d = 0;
            Point p = null!;
            Cdr.Read(b, i =>
            {
                octet = i.read_octet();
                d = i.read_double();
                p = PointHelper.read(i);
            }, littleEndian: true);
            Assert.Equal(9, octet);
            Assert.Equal(0.5, d);
            Assert.Equal(new Point(1, 2), p);
        }

        // By TypeCode, for code that has a TypeCode but not the type.
        [Fact]
        public void AnyValues()
        {
            var a = new Corba.Any();
            RecordHelper.insert(a, MakeRecord());
            byte[] b = Cdr.EncodeAny(a, littleEndian: false);
            Assert.Equal(Cdr.Encode(RecordHelper.write, MakeRecord(), littleEndian: false), b);
            Corba.Any back = Cdr.DecodeAny(RecordHelper.type(), b, littleEndian: false);
            Assert.Equal(MakeRecord(), RecordHelper.extract(back));
        }

        [Fact]
        public void ShortBytesAreMarshal()
        {
            byte[] b = Cdr.Encode(RecordHelper.write, MakeRecord());
            Assert.Throws<Corba.MARSHAL>(() => Cdr.Decode(RecordHelper.read, b.AsSpan(0, 10)));
        }

        [Fact]
        public void ErrorsOfTheWriterPassThrough()
        {
            Assert.Throws<InvalidOperationException>(() => Cdr.Write(_ => throw new InvalidOperationException()));
        }
    }
}
