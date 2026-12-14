//! `_interface` (`get_interface`) and `create_operation_list`: an ORB
//! with the initial reference `InterfaceRepository` answers `_interface`
//! with `lookup_id` on that repository, and the arguments of an
//! `OperationDef` become a DII argument list.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use rustorb_core::dii::ArgMode;
use rustorb_core::{
    CompletionStatus, Exception, InStream, ObjectRef, Orb, Servant, ServerReply, SystemException,
    SystemExceptionKind, TCKind, Value, minor,
};
use rustorb_ifr::client::{self, Definition};
use rustorb_ifr::idl::corba::DefinitionKind as DK;
use rustorb_ifr::{InterfaceRepository, Model};

const BASE: &str = "IDL:rustorb.org/IfrMapping/Base:1.0";
const UNKNOWN: &str = "IDL:rustorb.org/IfrMapping/NotThere:1.0";

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn corbaloc(port: u16) -> String {
    format!("corbaloc::127.0.0.1:{port}/InterfaceRepository")
}

/// A servant of interface `id` with no operations of its own.
struct Plain(&'static str);

impl Servant for Plain {
    fn repository_id(&self) -> &str {
        self.0
    }

    fn dispatch(
        &self,
        _: &str,
        _: &mut InStream<'_>,
        _: &mut ServerReply,
    ) -> Result<(), SystemException> {
        Err(SystemException::new(
            SystemExceptionKind::BAD_OPERATION,
            minor::UNKNOWN_OPERATION,
            CompletionStatus::No,
        ))
    }
}

/// `server` serving `Plain(id)` on its root POA; the reference to it as
/// `client` sees it.
fn serve(server: &Orb, client: &Orb, id: &'static str) -> ObjectRef {
    let root = server.root_poa().unwrap();
    root.the_poa_manager().activate().unwrap();
    let oid = root.activate_object(Arc::new(Plain(id))).unwrap();
    let obj = root.id_to_reference(&oid).unwrap();
    client
        .string_to_object(&server.object_to_string(Some(&obj)).unwrap())
        .unwrap()
        .unwrap()
}

fn orb(args: &[String]) -> Orb {
    let mut args = args.to_vec();
    Orb::init(&mut args).unwrap()
}

fn endpoint(port: u16) -> [String; 2] {
    [
        "-ORBendPoint".to_owned(),
        format!("giop:tcp:127.0.0.1:{port}"),
    ]
}

fn init_ref(url: &str) -> [String; 2] {
    [
        "-ORBInitRef".to_owned(),
        format!("InterfaceRepository={url}"),
    ]
}

/// A repository serving IfrMapping, its port, and a client ORB.
fn repo() -> &'static (Orb, u16, InterfaceRepository, Orb) {
    static REPO: OnceLock<(Orb, u16, InterfaceRepository, Orb)> = OnceLock::new();
    REPO.get_or_init(|| {
        let port = free_port();
        let server = orb(&endpoint(port));
        let model = Model::load([data("IfrMapping.ifr.json")]).unwrap();
        let ifr = InterfaceRepository::start(&server, model).unwrap();
        (server, port, ifr, orb(&[]))
    })
}

fn client_orb() -> &'static Orb {
    &repo().3
}

/// An ORB whose initial reference `InterfaceRepository` is the
/// repository of [`repo`].
fn server_with_repository() -> &'static Orb {
    static ORB: OnceLock<Orb> = OnceLock::new();
    ORB.get_or_init(|| orb(&init_ref(&corbaloc(repo().1))))
}

fn intf_repos(result: Result<Option<impl std::fmt::Debug>, Exception>) -> u32 {
    match result {
        Err(Exception::System(e)) => {
            assert!(e.is(SystemExceptionKind::INTF_REPOS), "{e}");
            assert_eq!(e.completed, CompletionStatus::No);
            e.minor
        }
        other => panic!("expected INTF_REPOS, got {other:?}"),
    }
}

#[test]
fn get_interface_gives_the_interface_def() {
    let obj = serve(server_with_repository(), client_orb(), BASE);
    let raw = obj.get_interface().unwrap().unwrap();
    assert!(raw.is_a("IDL:omg.org/CORBA/InterfaceDef:1.0").unwrap());

    let def = client::interface_of(&obj).unwrap().unwrap();
    assert_eq!(def.id().unwrap(), BASE);
    assert_eq!(def.name().unwrap(), "Base");
    assert_eq!(def.def_kind().unwrap(), DK::DkInterface);
    let desc = def.describe_interface().unwrap();
    let ops: Vec<_> = desc.operations.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(ops, ["op", "notify", "with_context"]);
}

#[test]
fn no_entry_is_intf_repos_2() {
    let obj = serve(server_with_repository(), client_orb(), UNKNOWN);
    assert_eq!(
        intf_repos(client::interface_of(&obj)),
        minor::NO_INTERFACE_ENTRY
    );
}

#[test]
fn no_repository_is_intf_repos_1() {
    // No initial reference.
    let alone = orb(&[]);
    let obj = serve(&alone, client_orb(), BASE);
    assert_eq!(
        intf_repos(obj.get_interface()),
        minor::INTF_REPOS_NOT_AVAILABLE
    );
    // An initial reference nobody answers.
    let nobody = orb(&init_ref(&corbaloc(free_port())));
    let obj = serve(&nobody, client_orb(), BASE);
    assert_eq!(
        intf_repos(obj.get_interface()),
        minor::INTF_REPOS_NOT_AVAILABLE
    );
}

#[test]
fn repository_in_the_same_orb() {
    // The ORB that serves the repository is its own InterfaceRepository:
    // the `lookup_id` from the upcall goes to the same ORB.
    let port = free_port();
    let mut args = endpoint(port).to_vec();
    args.extend(init_ref(&corbaloc(port)));
    let server = orb(&args);
    let model = Model::load([data("IfrMapping.ifr.json")]).unwrap();
    let _ifr = InterfaceRepository::start(&server, model).unwrap();
    let obj = serve(&server, client_orb(), BASE);
    let def = client::interface_of(&obj).unwrap().unwrap();
    assert_eq!(def.id().unwrap(), BASE);
}

#[test]
fn create_operation_list_from_an_operation_def() {
    let obj = serve(server_with_repository(), client_orb(), BASE);
    let def = client::interface_of(&obj).unwrap().unwrap();
    let op = def.lookup_name("op", 1, DK::DkOperation, false).unwrap();
    let Definition::Operation(op) = Definition::of(op[0].clone().unwrap()).unwrap() else {
        panic!("op is not an operation")
    };
    let list = client::create_operation_list(client_orb(), &op).unwrap();
    let got: Vec<_> = list
        .iter()
        .map(|nv| (nv.name.as_str(), nv.mode, nv.value.typecode().kind()))
        .collect();
    assert_eq!(
        got,
        [
            ("a", ArgMode::In, TCKind::Long),
            ("b", ArgMode::Out, TCKind::String),
            ("c", ArgMode::InOut, TCKind::Alias),
        ]
    );
    assert_eq!(
        list[2].value.typecode().id().unwrap(),
        "IDL:rustorb.org/IfrMapping/Matrix:1.0"
    );
    assert!(list.iter().all(|nv| *nv.value.value() == Value::Void));

    // An operation without arguments.
    let none = def
        .lookup_name("with_context", 1, DK::DkOperation, false)
        .unwrap();
    let empty = client_orb()
        .create_operation_list(none[0].as_ref().unwrap().object())
        .unwrap();
    assert!(empty.is_empty());
}
