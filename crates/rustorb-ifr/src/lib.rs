//! A read-only CORBA Interface Repository (CORBA 3.4 Part 1, chapter 14)
//! for rustorb.
//!
//! The definitions come from IFR data files (`*.ifr.json`, written by
//! `rustorb-idl -bifr`): [`Model`] reads and merges them, and
//! [`InterfaceRepository`] serves them on an ORB with the standard IFR
//! interfaces, so that any ORB's IFR client can read them. The
//! Repository answers to `corbaloc::host:port/InterfaceRepository`.
//!
//! The repository cannot be changed through CORBA: `create_*`, setting
//! attributes, `move` and `destroy` raise `NO_IMPLEMENT`. The CCM part
//! of the IFR (`ComponentIR`) is not served.
//!
//! The client side: [`client`] has the typed stubs ([`idl::corba`], made
//! by `rustorb-idl -brust` from the IFR IDL) and helpers to find a
//! repository and to see a `Contained` as its own kind of definition.
//!
//! ```no_run
//! use rustorb_core::Orb;
//! use rustorb_ifr::client::{self, Definition};
//!
//! let orb = Orb::init(&mut Vec::new())?;
//! let repo = client::repository_at(&orb, "corbaloc::localhost:12809/InterfaceRepository")?;
//! if let Some(def) = repo.lookup_id("IDL:RTC/TimedLong:1.0")? {
//!     if let Definition::Struct(s) = Definition::of(def)? {
//!         for m in s.members()? {
//!             println!("{}: {:?}", m.name, m.r#type.kind());
//!         }
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod client;
mod load;
mod model;
mod server;

/// The code `rustorb-idl -brust` generates from the IFR IDL
/// (`idl/InterfaceRepository.idl`; `tools/generate-rust.sh` writes
/// `src/idl/`).
pub mod idl {
    // The generator writes intra-doc links to raw identifiers
    // (`Self::r#type`) that rustdoc cannot resolve.
    #![allow(rustdoc::broken_intra_doc_links)]
    include!("idl/interface_repository.rs");
}

pub use load::{FORMAT_VERSION, LoadError, Origin};
pub use model::{Kind, Model, ModelBuilder, Primitive, Type};
pub use server::{InterfaceRepository, REPOSITORY_KEY, StartError};
