<p align="center">
  <a href="https://rustorb.github.io/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="docs/images/rustorb-wordmark-dark.svg">
      <img alt="rustorb" src="docs/images/rustorb-wordmark-light.svg" width="420">
    </picture>
  </a>
</p>

# rustorb

A CORBA ORB with its core written in Rust, and bindings for Rust, Python,
C++ and Java. ([日本語](README.ja.md))

**Documentation: <https://rustorb.github.io/>** (quick start, install and
tutorials for every language)

rustorb speaks GIOP 1.0 to 1.2 over IIOP, SSLIOP and omniORB's Unix domain
sockets, and is tested in CI
against omniORB, omniORBpy and JacORB in every combination of client, server
and naming service. It is built to fit into existing CORBA systems: the
Python binding generates the same API as omniidl -bpython, and
a compatibility package runs omniORBpy applications such as
OpenRTM-aist-Python unchanged.

- **Protocol**: CDR, GIOP 1.0–1.2 with fragments, IORs, `corbaloc:` and
  `corbaname:`, code set negotiation, bidirectional GIOP, SSLIOP (TLS with
  rustls), omniORB's `giop:unix` endpoints (Unix domain sockets, Linux and
  macOS)
- **Server side**: the POA with the standard policies, servant managers,
  default servants, adapter activators, the three thread models and the
  `POAManagerFactory`
- **Types**: Any, TypeCode, DynAny, `fixed`, `long double`, valuetypes
  (custom, truncatable, boxed, `supports`), abstract interfaces
- **Naming Service**: CosNaming client and server, and the `rustorb-names`
  daemon (interoperable with omniNames, with persistence)
- **Interface Repository**: the `rustorb-ifr` daemon serves the definitions
  of your IDL read-only (data files from `rustorb-idl -bifr`) to any ORB's
  IFR client; `_get_interface` and the IFR stubs in Rust, Python, C++, Java,
  Ruby and .NET
- **Asynchronous calls**: callback AMI (`sendc_` and reply handlers) for
  Python, C++ and Java with `rustorb-idl -Wbami`, an optional async API for
  Rust
- **More**: DII / DSI (Rust, Python, C++ and Java), Portable Interceptors,
  policies, call timeouts and `SyncScope` for oneway calls, omniORBpy's
  `omniORB.URI`, tracing

## Install

| Language | Package | IDL compiler |
| --- | --- | --- |
| Rust | `rustorb-core`, `rustorb-naming` (crates.io) | `rustorb-codegen` in `build.rs` |
| Python | `pip install rustorb` (abi3 wheels for CPython 3.9+) | `rustorb-idl -bpython` |
| C++ (C++17) | `rustorb-native` archive of the GitHub release, or `cmake --install` of `cpp/`; then `find_package(rustorb)` | `rustorb-idl -bc++11` |
| Java (22+) | `rustorb-<version>.jar` and the shared library of `rustorb-native` from the GitHub release | `rustorb-idl -bjava` |

The IDL compiler is `pip install rustorb-idl` for every language; it lives in
[rustorb/rustorb-idl](https://github.com/rustorb/rustorb-idl) and is released on its own. The naming
service is `cargo install rustorb-naming` (the `rustorb-names` binary), the
Interface Repository `cargo install rustorb-ifr` (the `rustorb-ifr` binary).

## Quick start

```idl
// Echo.idl
module Example {
  interface Echo {
    string echo(in string message);
  };
};
```

A Python server and client:

```sh
pip install rustorb rustorb-idl
rustorb-idl -bpython Echo.idl          # Example/, Example__POA/
```

```python
import sys
from rustorb import CORBA, PortableServer
import Example, Example__POA

class EchoImpl(Example__POA.Echo):
    def echo(self, message):
        return message

orb = CORBA.ORB_init(sys.argv)
poa = orb.resolve_initial_references("RootPOA")
poa._get_the_POAManager().activate()
ior = orb.object_to_string(EchoImpl()._this())

echo = orb.string_to_object(ior)._narrow(Example.Echo)
print(echo.echo("hello"))
orb.destroy()
```

The [getting started guide](docs/getting-started.md) goes through the same
server and client in Rust, Python, C++ and Java, registered in the naming
service; the code is in [examples/](examples/), and
`examples/run-all.sh` runs every server with every client.

## Documentation

- The official site, <https://rustorb.github.io/> ([日本語](https://rustorb.github.io/ja/)):
  quick start, installation and a tutorial for each language
- [Getting started](docs/getting-started.md) and [examples](examples/)
- [Changelog](CHANGELOG.md) and [how releases are made](docs/release.md)
- Design documents (in Japanese): [development plan](docs/development-plan.md),
  [Rust mapping](docs/rust-mapping.md)
  ([compared with other IDL-to-Rust mappings](docs/rust-mapping-comparison.md)), [Python binding](docs/python-binding.md),
  [Python generator](https://github.com/rustorb/rustorb-idl/blob/main/docs/python-codegen.md), [omniORBpy compatibility](docs/omniorb-compat.md),
  [C++ binding](docs/cpp-binding.md), [Java binding](docs/java-binding.md),
  [POA](docs/poa-design.md), [Any and TypeCode](docs/any-typecode.md),
  [DynAny](docs/dynany.md), [valuetypes](docs/valuetype.md),
  [DII / DSI](docs/dii-dsi.md), [callback AMI](docs/ami.md),
  [Portable Interceptors](docs/portable-interceptors.md),
  [SSLIOP](docs/ssliop.md), [Unix domain sockets](docs/unix-transport.md),
  [bidirectional GIOP](docs/bidir-giop.md), [connections](docs/connections.md),
  [timeouts](docs/timeouts.md), [SyncScope](docs/sync-scope.md),
  [ORB operations](docs/orb-operations.md), [tracing](docs/tracing.md),
  [async API](docs/async-api.md), [load testing](docs/load-testing.md),
  [CORBA compliance](docs/corba-compliance.md),
  [comparison with omniORB](docs/omniorb-comparison.md) (features and benchmarks),
  [unsupported CORBA features](docs/unsupported-features.md)
- Interoperability tests: [interop/](interop/README.md)

## Building from source

```sh
cargo build --workspace
cargo test --workspace
```

The Python, C++ and Java tests need the IDL compiler, at the version
pinned in `tools/rustorb-idl.txt` (`pip install -r tools/rustorb-idl.txt`; to
try a checkout of [rustorb-idl](https://github.com/rustorb/rustorb-idl), set `RUSTORB_IDL_DIR` to it):

```sh
pip install -r tools/rustorb-idl.txt
python/build-native.sh                    # the native module, into python/rustorb
python3 -m unittest discover -s python/tests
cmake -S cpp -B build/cpp && cmake --build build/cpp && ctest --test-dir build/cpp
mvn -f java/pom.xml verify                # Java 22 or later
```

The Rust code generated from IDL that is checked in (`rustorb-naming`, `rustorb-ifr`,
`interop/impls/rustorb`, the mapping tests in `tests/mapping`) is regenerated with
`tools/generate-rust.sh` when the IDL or the generator
changes; CI checks it. Fuzzing needs nightly and cargo-fuzz:
`cargo +nightly fuzz run giop_message`.

## License

rustorb is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

The IDL compiler (`rustorb-idl` and the `rustorb-codegen` crate, in the
separate repository [rustorb/rustorb-idl](https://github.com/rustorb/rustorb-idl)) is
GPL-3.0-or-later, because it builds on idl_parser. Code it generates is not
covered by that license: the owner of the input IDL chooses its license, and
the boilerplate rustorb puts into it is MIT OR Apache-2.0.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in rustorb by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
