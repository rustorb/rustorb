//! Helpers shared by the integration tests of rustorb-core: ORBs on the
//! loopback interface, a servant activated in the RootPOA, a reference
//! through another ORB, an echo servant, and short ways to name and pick
//! out system exceptions.
//!
//! Each test file loads it with `mod support;` and uses only some of it.

#![allow(dead_code)]

use std::sync::Arc;

use rustorb_core::{
    CompletionStatus, EndpointAddr, Exception, InStream, ObjectRef, Orb, OrbOptions, Servant,
    ServerReply, SystemException, SystemExceptionKind, minor,
};

/// `127.0.0.1:port` (0: a port the system picks).
pub fn loopback(port: u16) -> EndpointAddr {
    EndpointAddr {
        host: "127.0.0.1".into(),
        port,
    }
}

/// The options of a server ORB listening on `127.0.0.1`, on a port the
/// system picks.
pub fn server_options() -> OrbOptions {
    OrbOptions {
        endpoints: vec![loopback(0)],
        ..OrbOptions::default()
    }
}

/// A server ORB with [`server_options`].
pub fn server_orb() -> Orb {
    Orb::with_options(server_options()).unwrap()
}

/// An ORB with the default options (no endpoint: a client).
pub fn client_orb() -> Orb {
    Orb::with_options(OrbOptions::default()).unwrap()
}

/// `servant` active in the RootPOA of `orb`, with the POA manager
/// activated.
pub fn activate(orb: &Orb, servant: Arc<dyn Servant>) -> ObjectRef {
    let root = orb.root_poa().unwrap();
    let id = root.activate_object(servant).unwrap();
    root.the_poa_manager().activate().unwrap();
    root.id_to_reference(&id).unwrap()
}

/// The same reference as `obj` of `server`, through `client`, so that
/// calls go over the network.
pub fn remote(client: &Orb, server: &Orb, obj: &ObjectRef) -> ObjectRef {
    client
        .string_to_object(&server.object_to_string(Some(obj)).unwrap())
        .unwrap()
        .unwrap()
}

/// A system exception of `kind` with `minor`, not completed.
pub fn sys(kind: SystemExceptionKind, minor: u32) -> SystemException {
    SystemException::new(kind, minor, CompletionStatus::No)
}

/// The system exception of `result`; panics on a reply or a user
/// exception.
pub fn system<T>(result: Result<T, Exception>) -> SystemException {
    match result {
        Err(e) => system_of(e),
        Ok(_) => panic!(
            "expected a system exception, got a {}",
            std::any::type_name::<T>()
        ),
    }
}

/// `e` as a system exception; panics on a user exception.
pub fn system_of(e: Exception) -> SystemException {
    match e {
        Exception::System(e) => e,
        Exception::User(u) => panic!("unexpected user exception {}", u.repository_id()),
    }
}

/// The kind of the system exception `e`; panics on a user exception.
pub fn kind_of(e: &Exception) -> SystemExceptionKind {
    match e {
        Exception::System(e) => e.kind().unwrap(),
        Exception::User(u) => panic!("unexpected user exception {}", u.repository_id()),
    }
}

/// Calls `echo_long(v)` on `obj` and returns the long of the reply.
pub fn echo_long(obj: &ObjectRef, v: i32) -> Result<i32, Exception> {
    let reply = obj
        .request("echo_long")
        .args(move |out| {
            out.write_i32(v);
            Ok(())
        })
        .invoke()?;
    Ok(reply.input().read::<i32>()?)
}

/// Calls `echo_octets(data)` on `obj` and returns the octets of the reply.
pub fn echo_octets(obj: &ObjectRef, data: &[u8]) -> Result<Vec<u8>, Exception> {
    let reply = obj
        .request("echo_octets")
        .args(|out| Ok(out.write_octet_seq(data)?))
        .invoke()?;
    Ok(reply
        .input()
        .read_octet_seq()
        .map_err(SystemException::from)?
        .to_vec())
}

pub const ECHO_ID: &str = "IDL:test/Echo:1.0";

/// The servant of
///
/// ```idl
/// interface Echo {
///     long echo_long(in long v);
///     sequence<octet> echo_octets(in sequence<octet> v);
/// };
/// ```
///
/// Any other operation: `BAD_OPERATION` with `UNKNOWN_OPERATION`.
pub struct Echo;

impl Servant for Echo {
    fn repository_id(&self) -> &str {
        ECHO_ID
    }

    fn dispatch(
        &self,
        operation: &str,
        input: &mut InStream<'_>,
        reply: &mut ServerReply,
    ) -> Result<(), SystemException> {
        match operation {
            "echo_long" => {
                let v = input.read::<i32>()?;
                reply.output().write_i32(v);
                Ok(())
            }
            "echo_octets" => {
                let v = input.read_octet_seq()?.to_vec();
                reply.output().write_octet_seq(&v)?;
                Ok(())
            }
            _ => Err(sys(
                SystemExceptionKind::BAD_OPERATION,
                minor::UNKNOWN_OPERATION,
            )),
        }
    }
}
