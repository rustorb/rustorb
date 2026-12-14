//! The rustorb side of `run-ifr-probe.sh`: `_get_interface` (rustorb's
//! `get_interface`) on Echo servers of every ORB, with the lines that the
//! omniORBpy, omniORB C++ and JacORB probes print in their
//! `== get_interface` section.
//!
//! ```text
//! rustorb-ifr-probe [--naming CORBALOC] OBJECT... [ORB options]
//! ```
//!
//! OBJECT is a name under the naming service (e.g. `ifr/omniorbpy`).

use std::process::ExitCode;

use rustorb_core::{Exception, Orb};
use rustorb_ifr::client;
use rustorb_naming::NamingContextExt;

fn exception(e: &Exception) -> String {
    match e {
        Exception::System(e) => {
            let name = e.kind().map_or(e.repository_id.as_str(), |k| k.name());
            format!("{name} minor 0x{:08x}", e.minor)
        }
        Exception::User(e) => e.repository_id().to_owned(),
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().collect();
    let orb = match Orb::init(&mut args) {
        Ok(orb) => orb,
        Err(e) => {
            eprintln!("rustorb-ifr-probe: ORB_init: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut naming = "corbaloc::naming:2809/NameService".to_owned();
    let mut objects = Vec::new();
    let mut args = args.into_iter().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--naming" {
            naming = args.next().unwrap_or_default();
        } else {
            objects.push(arg);
        }
    }
    let root = orb
        .string_to_object(&naming)
        .ok()
        .flatten()
        .and_then(|obj| NamingContextExt::narrow(obj).ok().flatten());
    let Some(root) = root else {
        eprintln!("rustorb-ifr-probe: no naming context at {naming}");
        return ExitCode::FAILURE;
    };
    println!("== get_interface");
    for name in objects {
        let obj = match root.resolve_str(&name) {
            Ok(Some(obj)) => obj,
            Ok(None) => {
                println!("{name} resolved to nil");
                continue;
            }
            Err(e) => {
                println!("{name} resolve: {e}");
                continue;
            }
        };
        let text = match client::interface_of(&obj) {
            Ok(Some(def)) => match def.id() {
                Ok(id) => format!("-> {id}"),
                Err(e) => exception(&e.into()),
            },
            Ok(None) => "-> -".to_owned(),
            Err(e) => exception(&e),
        };
        println!("{name} {text}");
    }
    let _ = orb.shutdown(true);
    ExitCode::SUCCESS
}
