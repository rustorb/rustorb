# Examples

One IDL interface ([idl/Echo.idl](idl/Echo.idl)) with a server and a client
in each binding. Each server registers itself in the naming service as
`Echo`; each client looks it up, calls `echo` and, with `--shutdown`, stops
the server. Every server works with every client.

| | Server | Client | Build |
| --- | --- | --- | --- |
| Rust | [rust/src/bin/server.rs](rust/src/bin/server.rs) | [rust/src/bin/client.rs](rust/src/bin/client.rs) | `cargo build` in `rust/` (`build.rs` runs rustorb-idl) |
| Python | [python/server.py](python/server.py) | [python/client.py](python/client.py) | `rustorb-idl -bpython` |
| C++ | [cpp/server.cc](cpp/server.cc) | [cpp/client.cc](cpp/client.cc) | CMake, `find_package(rustorb)` |
| Java | [java/Server.java](java/Server.java) | [java/Client.java](java/Client.java) | `rustorb-idl -bjava`, `javac` |
| C# | [csharp/server/Program.cs](csharp/server/Program.cs) | [csharp/client/Program.cs](csharp/client/Program.cs) | `rustorb-idl -bcsharp`, `dotnet build` |
| C | [c/server.c](c/server.c) | [c/client.c](c/client.c) | `rustorb-idl -bc`, `cc` with `librustorb_c` |
| Ruby | [ruby/server.rb](ruby/server.rb) | [ruby/client.rb](ruby/client.rb) | `rustorb-idl -bruby` |

[ifr/](ifr) shows the Interface Repository: two robots, each with its own
`rustorb-ifr`, and a central tool that learns their port types through the
repositories, calls a service port through the DII and merges their IDL
(`examples/ifr/run.sh`).

The [getting started guide](../docs/getting-started.md) explains them step by
step. To build them all and run every server with every client against a
fresh `rustorb-names`:

```sh
examples/run-all.sh                        # cargo, cmake, C and C++ compilers, Python 3.9+, Java 22+ and Maven, .NET 8, Ruby 3.0+
EXAMPLES="rust python cpp" examples/run-all.sh
```

By hand, start a naming service and pass its address to each program:

```sh
rustorb-names -memory -start 2809 &
examples/rust/target/debug/server -ORBInitRef NameService=corbaloc::localhost:2809/NameService &
PYTHONPATH=gen python examples/python/client.py -ORBInitRef NameService=corbaloc::localhost:2809/NameService --shutdown
```
