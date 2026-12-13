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
