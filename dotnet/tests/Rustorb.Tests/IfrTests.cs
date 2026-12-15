// The Interface Repository in the .NET binding (#310): the Corba classes
// generated from rustorb-ifr's InterfaceRepository.idl (IRepository,
// IInterfaceDef, ...), Object._get_interface and ORB.create_operation_list,
// against the rustorb-ifr daemon (built by the Cargo target of the project)
// serving crates/rustorb-ifr/tests/data.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Threading;
using Corba;
using InteropTest;
using Xunit;

namespace Rustorb.Tests
{
    /// <summary>The daemon, a client ORB naming it, and two server ORBs with
    /// an Echo: one with the repository, one without.</summary>
    public sealed class IfrFixture : IDisposable
    {
        private readonly Process daemon;
        public ORB Client { get; }
        private readonly ORB withIfr;
        private readonly ORB without;
        public Corba.Object EchoIfr { get; }
        public Corba.Object EchoNoIfr { get; }

        private static string Root()
        {
            var dir = new DirectoryInfo(AppContext.BaseDirectory);
            while (dir != null && !File.Exists(Path.Combine(dir.FullName, "Cargo.toml")))
            {
                dir = dir.Parent;
            }
            return dir?.FullName ?? throw new InvalidOperationException("no rustorb checkout above the tests");
        }

        private static int FreePort()
        {
            var l = new TcpListener(IPAddress.Loopback, 0);
            l.Start();
            int port = ((IPEndPoint)l.LocalEndpoint).Port;
            l.Stop();
            return port;
        }

        private Corba.Object Serve(ORB orb)
        {
            var poa = PortableServer.POAHelper.narrow(orb.resolve_initial_references("RootPOA"));
            poa.the_POAManager.activate();
            Corba.Object o = poa.servant_to_reference(new EchoImpl());
            return Client.string_to_object(orb.object_to_string(o));
        }

        public IfrFixture()
        {
            string root = Root();
            string exe = OperatingSystem.IsWindows() ? ".exe" : "";
            int port = FreePort();
            var info = new ProcessStartInfo(Path.Combine(root, "target", "debug", "rustorb-ifr" + exe))
            {
                UseShellExecute = false,
                RedirectStandardError = true,
            };
            foreach (var a in new[] { "-start", port.ToString(), "-load-dir",
                                      Path.Combine(root, "crates", "rustorb-ifr", "tests", "data"),
                                      "-ORBendPoint", "giop:tcp:127.0.0.1:" + port, "-ignoreport" })
            {
                info.ArgumentList.Add(a);
            }
            daemon = Process.Start(info)!;
            daemon.ErrorDataReceived += (_, _) => { };
            daemon.BeginErrorReadLine();
            for (int i = 0; ; i++)
            {
                Assert.False(daemon.HasExited, "rustorb-ifr exited");
                try
                {
                    using var c = new TcpClient();
                    c.Connect(IPAddress.Loopback, port);
                    break;
                }
                catch (SocketException)
                {
                    Assert.True(i < 200, "rustorb-ifr did not start");
                    Thread.Sleep(50);
                }
            }
            string ifr = "InterfaceRepository=corbaloc::127.0.0.1:" + port + "/InterfaceRepository";
            Client = ORB.init(new[] { "-ORBInitRef", ifr }, "ifr-client");
            withIfr = ORB.init(new[] { "-ORBendPoint", "giop:tcp:127.0.0.1:", "-ORBInitRef", ifr }, "ifr-server");
            without = ORB.init(new[] { "-ORBendPoint", "giop:tcp:127.0.0.1:" }, "noifr-server");
            EchoIfr = Serve(withIfr);
            EchoNoIfr = Serve(without);
        }

        public void Dispose()
        {
            foreach (var orb in new[] { Client, withIfr, without })
            {
                orb.destroy();
            }
            daemon.Kill();
            daemon.WaitForExit();
            daemon.Dispose();
        }
    }

    public class IfrTests : IClassFixture<IfrFixture>
    {
        private const string EchoId = "IDL:rustorb.org/InteropTest/Echo:1.0";
        private readonly IfrFixture f;

        public IfrTests(IfrFixture fixture)
        {
            f = fixture;
        }

        private IRepository Repository() =>
            RepositoryHelper.narrow(f.Client.resolve_initial_references("InterfaceRepository"))!;

        [Fact]
        public void Stubs()
        {
            var repo = Repository();
            Assert.Equal(DefinitionKind.dk_Repository, repo.def_kind);
            var echo = InterfaceDefHelper.narrow(repo.lookup_id(EchoId))!;
            Assert.Equal("Echo", echo.name);
            Assert.Equal("::InteropTest::Echo", echo.absolute_name);
            Assert.True(echo.is_a("IDL:omg.org/CORBA/Object:1.0"));
            var desc = echo.describe_interface();
            Assert.Equal(EchoId, desc.id);
            var divide = desc.operations.Single(o => o.name == "divide");
            Assert.Equal(3, divide.parameters.Count);
            Assert.Equal("remainder", divide.parameters[2].name);
            Assert.Equal(ParameterMode.PARAM_OUT, divide.parameters[2].mode);
            Assert.Single(divide.exceptions);
            Assert.Equal(TCKind.tk_long, divide.result.kind());
            Assert.Null(repo.lookup_id("IDL:no/such:1.0"));
            Assert.Throws<NO_IMPLEMENT>(() => echo.destroy());
        }

        [Fact]
        public void StructMembers()
        {
            // StructMember is also what ORB.create_struct_tc takes.
            var point = StructDefHelper.narrow(Repository().lookup("InteropTest::Point"))!;
            var members = point.members.ToArray();
            Assert.Equal(2, members.Length);
            Assert.Equal("x", members[0].name);
            Assert.Equal(TCKind.tk_double, members[0].type.kind());
            Assert.Equal(DefinitionKind.dk_Primitive, members[0].type_def!.def_kind);
            var tc = f.Client.create_struct_tc(point.id, point.name, members);
            Assert.True(tc.equal(point.type));
        }

        [Fact]
        public void GetInterface()
        {
            var def = ((Corba.Object)f.EchoIfr)._get_interface()!;
            Assert.Equal(EchoId, def.id);
            Assert.True(def._is_equivalent(Repository().lookup_id(EchoId)));
            var e = Assert.Throws<INTF_REPOS>(() => ((Corba.Object)f.EchoNoIfr)._get_interface());
            Assert.Equal(0x4f4d0001u, e.minor);
            var poa = PortableServer.POAHelper.narrow(f.Client.resolve_initial_references("RootPOA"));
            Assert.Throws<NO_IMPLEMENT>(() => ((LocalObject)poa)._get_interface());
        }

        [Fact]
        public void CreateOperationList()
        {
            var def = f.EchoIfr._get_interface()!;
            var divide = OperationDefHelper.narrow(def.lookup("divide"));
            var list = f.Client.create_operation_list(divide);
            Assert.Equal(3u, list.count);
            Assert.Equal("a", list.item(0).name);
            Assert.Equal(Corba.Constants.ARG_IN, list.item(0).flags);
            Assert.Equal("remainder", list.item(2).name);
            Assert.Equal(Corba.Constants.ARG_OUT, list.item(2).flags);
            Assert.Equal(TCKind.tk_long, list.item(2).value.type.kind());
            list.item(0).value.insert_long(17);
            list.item(1).value.insert_long(5);
            var result = f.Client.create_named_value("", new Any { type = divide.result }, 0);
            var req = f.EchoIfr._create_request(null, "divide", list, result);
            req.invoke();
            Assert.Equal(3, req.return_value().extract_long());
            Assert.Equal(2, list.item(2).value.extract_long());
            Assert.Throws<BAD_PARAM>(() => f.Client.create_operation_list(null));
        }
    }
}
