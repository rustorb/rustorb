# rustorb-ifr

A read-only CORBA Interface Repository (CORBA 3.4 Part 1, chapter 14) for
rustorb. It reads IFR data files (`*.ifr.json`, written by
`rustorb-idl -bifr`), merges them, and serves the definitions with the
standard IFR interfaces at `corbaloc::host:port/InterfaceRepository`, so
that the IFR clients of any ORB can read them. The typed client stubs of
the IFR interfaces are included.

```rust,no_run
use rustorb_core::Orb;
use rustorb_ifr::{InterfaceRepository, Model};

let mut args = vec!["-ORBendPoint".to_owned(), "giop:tcp::12809".to_owned()];
let orb = Orb::init(&mut args)?;
let ifr = InterfaceRepository::start(&orb, Model::load(["BasicDataType.ifr.json"])?)?;
orb.run();
# Ok::<(), Box<dyn std::error::Error>>(())
```

The `rustorb-ifr` binary is the daemon (`cargo install rustorb-ifr`):

```sh
rustorb-idl -bifr -C ifr BasicDataType.idl DataPort.idl
rustorb-ifr -load-dir ifr                    # listens on 12809
rustorb-ifr -start 20000 -load ifr/BasicDataType.ifr.json -load ifr/DataPort.ifr.json
```

It serves the data files given with `-load FILE` and every `*.ifr.json` in
the directories given with `-load-dir DIR`, on port 12809 unless `-start
PORT` says otherwise, and prints the `corbaloc:` URL and the IOR. The usual
ORB options (`-ORBendPoint`, `-ORBendPointPublish`, ...) are accepted; with
`-ignoreport` it listens only on the `-ORBendPoint` addresses. Clients find
it with `-ORBInitRef InterfaceRepository=corbaloc::host:12809/InterfaceRepository`
(or `-ORBDefaultInitRef corbaloc::host:12809`) and
`rustorb_ifr::client::resolve_repository`. The files are all its state: to change the
definitions, change the files and start it again.

Operations that would change the repository (`create_*`, setting
attributes, `move`, `destroy`) raise `NO_IMPLEMENT`; the CCM part of the
IFR (`ComponentIR`) is not served. See
[docs/interface-repository.md](https://github.com/rustorb/rustorb/blob/main/docs/interface-repository.md).

rustorb is a CORBA ORB written in Rust, with Python, C++ and Java bindings.
See the [repository](https://github.com/rustorb/rustorb) for the other crates,
the bindings and the documentation.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/rustorb/rustorb/blob/main/LICENSE-APACHE)
or [MIT license](https://github.com/rustorb/rustorb/blob/main/LICENSE-MIT) at your option.
