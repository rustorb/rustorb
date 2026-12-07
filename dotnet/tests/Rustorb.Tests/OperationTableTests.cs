// The operation tables of rustorb-idl -bcsharp -Wboperations
// (<Name>Helper.operations(), Rustorb.Operation): calls through plain CDR
// bytes, as OpenRTM-aist's service ports on librtmc carry them
// (docs/openrtm-ruby-dotnet.md).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#nullable enable

using System;
using System.Linq;
using InteropTest;
using Xunit;
using Record = InteropTest.Record;

namespace Rustorb.Tests
{
    public class OperationTableTests
    {
        private static Operation Op(string name) => EchoHelper.operations().Single(o => o.Name == name);

        // A call as a bridge makes it: the request body from the stub side of
        // the table, the reply body from Invoke on the implementation.
        private static byte[] Call(Operation op, object impl, params object?[] inValues)
        {
            var ins = op.Parameters.Where(p => p.Mode != Corba.ParameterMode.PARAM_OUT).ToArray();
            Assert.Equal(ins.Length, inValues.Length);
            byte[] request = Cdr.Write(o =>
            {
                for (int i = 0; i < ins.Length; i++)
                {
                    ins[i].Write(o, inValues[i]);
                }
            });
            byte[] reply = Array.Empty<byte>();
            Cdr.Read(request, i => { reply = Cdr.Write(o => op.Invoke(impl, i, o)); });
            return reply;
        }

        // The result, then the inout and out values, from a reply body.
        private static object?[] Results(Operation op, byte[] reply)
        {
            var values = new System.Collections.Generic.List<object?>();
            Cdr.Read(reply, i =>
            {
                if (op.ReadResult != null)
                {
                    values.Add(op.ReadResult(i));
                }
                foreach (Parameter p in op.Parameters.Where(p => p.Mode != Corba.ParameterMode.PARAM_IN))
                {
                    values.Add(p.Read(i));
                }
            });
            return values.ToArray();
        }

        [Fact]
        public void TheTableDescribesTheOperations()
        {
            Operation[] ops = EchoHelper.operations();
            Assert.Same(ops, EchoHelper.operations());
            Operation divide = Op("divide");
            Assert.False(divide.Oneway);
            Assert.Equal(Corba.TCKind.tk_long, divide.Result!.kind());
            Assert.Equal(new[] { "a", "b", "remainder" }, divide.Parameters.Select(p => p.Name));
            Assert.Equal(new[] { Corba.ParameterMode.PARAM_IN, Corba.ParameterMode.PARAM_IN, Corba.ParameterMode.PARAM_OUT },
                         divide.Parameters.Select(p => p.Mode));
            Assert.Equal(DivideByZeroHelper.id(), divide.Exceptions.Single().Id);
            Assert.True(Op("post").Oneway);
            Assert.Null(Op("post").Result);
            Assert.Contains(ops, o => o.Name == "_get_counter");
            Assert.Contains(ops, o => o.Name == "_set_counter");
            Assert.DoesNotContain(ops, o => o.Name == "_set_name");
            Assert.Equal(RecordHelper.id(), Op("echo_record").Parameters[0].Type.id());
        }

        [Fact]
        public void InvokeReadsArgumentsAndWritesResults()
        {
            var impl = new EchoImpl();
            var r = new Record(7, "ab", Color.GREEN, new Point(1, 2), new Omg.Types.Sequence<int> { 1, 2 }, true);
            Assert.Equal(new object?[] { r }, Results(Op("echo_record"), Call(Op("echo_record"), impl, r)));
            Assert.Equal(new object?[] { -3, -1 }, Results(Op("divide"), Call(Op("divide"), impl, -7, 2)));
            Assert.Equal(new object?[] { 5, 3, 2 }, Results(Op("swap"), Call(Op("swap"), impl, 2, 3)));
            Assert.Empty(Call(Op("_set_counter"), impl, 41));
            Assert.Equal(new object?[] { 41 }, Results(Op("_get_counter"), Call(Op("_get_counter"), impl)));
        }

        [Fact]
        public void UserExceptionsAreThrownAndWrittenByTheTable()
        {
            Operation divide = Op("divide");
            var e = Assert.Throws<DivideByZero>(() => Call(divide, new EchoImpl(), 1, 0));
            OperationException x = divide.FindException(e)!;
            Assert.Same(x, divide.FindException(DivideByZeroHelper.id()));
            Assert.Null(divide.FindException(new InvalidOperationException()));
            byte[] b = Cdr.Write(o => x.Write(o, e));
            Corba.UserException back = default!;
            Cdr.Read(b, i => { back = x.Read(i); });
            Assert.IsType<DivideByZero>(back);

            Operation fail = Op("fail");
            var oops = Assert.Throws<Oops>(() => Call(fail, new EchoImpl(), 4, "four"));
            OperationException ox = fail.FindException(oops)!;
            Cdr.Read(Cdr.Write(o => ox.Write(o, oops)), i => { back = ox.Read(i); });
            Assert.Equal(4, ((Oops)back).code);
            Assert.Equal("four", ((Oops)back).reason);
        }
    }
}
