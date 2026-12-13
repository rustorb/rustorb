//! The Interface Repository over IIOP: a client ORB reads every kind of
//! definition from a repository served by another ORB of the process.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::OnceLock;

use rustorb_core::{Orb, SystemExceptionKind, TCKind, TypeCode};
use rustorb_ifr::client::{self, Definition};
use rustorb_ifr::idl::corba::{
    self as ir, AttributeMode, DefinitionKind as DK, OperationMode, ParameterMode, PrimitiveKind,
};
use rustorb_ifr::{InterfaceRepository, Model};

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

/// A repository with IfrMapping and CosNaming, served once for all tests,
/// and a client ORB.
fn repo() -> &'static (Orb, ir::Repository, InterfaceRepository) {
    static REPO: OnceLock<(Orb, ir::Repository, InterfaceRepository)> = OnceLock::new();
    REPO.get_or_init(|| {
        let port = free_port();
        let mut args = vec![
            "-ORBendPoint".to_owned(),
            format!("giop:tcp:127.0.0.1:{port}"),
        ];
        let server = Orb::init(&mut args).unwrap();
        let model = Model::load([data("IfrMapping.ifr.json"), data("CosNaming.ifr.json")]).unwrap();
        let ifr = InterfaceRepository::start(&server, model).unwrap();
        let orb = Orb::init(&mut Vec::new()).unwrap();
        let repo = client::repository_at(
            &orb,
            &format!("corbaloc::127.0.0.1:{port}/InterfaceRepository"),
        )
        .unwrap();
        (orb, repo, ifr)
    })
}

fn r() -> &'static ir::Repository {
    &repo().1
}

fn lookup(id: &str) -> Definition {
    let c = r()
        .lookup_id(id)
        .unwrap()
        .unwrap_or_else(|| panic!("{id} not found"));
    Definition::of(c).unwrap()
}

fn names(seq: &ir::ContainedSeq) -> Vec<String> {
    seq.iter()
        .map(|c| c.as_ref().unwrap().name().unwrap())
        .collect()
}

const M: &str = "IDL:rustorb.org/IfrMapping";

#[test]
fn repository_contents_and_lookup() {
    assert_eq!(r().def_kind().unwrap(), DK::DkRepository);
    let top = r().contents(DK::DkAll, false).unwrap();
    assert_eq!(
        names(&top),
        ["IfrCommon", "GLOBAL_LIMIT", "IfrMapping", "CosNaming"]
    );
    let modules = r().contents(DK::DkModule, true).unwrap();
    assert_eq!(names(&modules), ["IfrCommon", "IfrMapping", "CosNaming"]);
    let op = r().lookup("::IfrMapping::Base::op").unwrap().unwrap();
    assert_eq!(op.id().unwrap(), format!("{M}/Base/op:1.0"));
    assert_eq!(op.absolute_name().unwrap(), "::IfrMapping::Base::op");
    // Relative to a module, and through an enclosing scope.
    let module = r().lookup("IfrMapping").unwrap().unwrap();
    let module = ir::ModuleDef::unchecked_narrow(module.into_object());
    assert_eq!(
        module
            .lookup("Base::LIMIT")
            .unwrap()
            .unwrap()
            .name()
            .unwrap(),
        "LIMIT"
    );
    let base =
        ir::InterfaceDef::unchecked_narrow(module.lookup("Base").unwrap().unwrap().into_object());
    assert_eq!(
        base.lookup("Color").unwrap().unwrap().name().unwrap(),
        "Color"
    );
    assert!(r().lookup("::Nothing").unwrap().is_none());
    assert!(r().lookup_id("IDL:Nothing:1.0").unwrap().is_none());
    let limits = r().lookup_name("LIMIT", -1, DK::DkAll, false).unwrap();
    assert_eq!(names(&limits), ["LIMIT"]);
    assert!(
        r().lookup_name("LIMIT", 1, DK::DkAll, false)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn contained_attributes() {
    let c = r()
        .lookup_id(&format!("{M}/Node/Payload:1.0"))
        .unwrap()
        .unwrap();
    assert_eq!(c.name().unwrap(), "Payload");
    assert_eq!(c.version().unwrap(), "1.0");
    assert_eq!(c.absolute_name().unwrap(), "::IfrMapping::Node::Payload");
    let parent = c.defined_in().unwrap().unwrap();
    assert_eq!(parent.def_kind().unwrap(), DK::DkStruct);
    let top = r().lookup_id("IDL:GLOBAL_LIMIT:1.0").unwrap().unwrap();
    assert_eq!(
        top.defined_in().unwrap().unwrap().def_kind().unwrap(),
        DK::DkRepository
    );
    let repo = c.containing_repository().unwrap().unwrap();
    assert_eq!(repo.def_kind().unwrap(), DK::DkRepository);
    let d = c.describe().unwrap();
    assert_eq!(d.kind, DK::DkStruct);
    let td = d.value.extract::<ir::TypeDescription>().unwrap();
    assert_eq!(td.defined_in, format!("{M}/Node:1.0"));
    assert_eq!(td.r#type.kind(), TCKind::Struct);
}

#[test]
fn structs_and_recursion() {
    let Definition::Struct(node) = lookup(&format!("{M}/Node:1.0")) else {
        panic!("not a struct")
    };
    let members = node.members().unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(members[0].name, "payload");
    let children = &members[1];
    assert_eq!(children.r#type.kind(), TCKind::Sequence);
    let seq = ir::SequenceDef::unchecked_narrow(children.type_def.clone().unwrap().into_object());
    assert_eq!(seq.def_kind().unwrap(), DK::DkSequence);
    assert_eq!(seq.bound().unwrap(), 0);
    let elem = seq.element_type_def().unwrap().unwrap();
    assert_eq!(elem.def_kind().unwrap(), DK::DkStruct);
    // The struct's own contents.
    assert_eq!(names(&node.contents(DK::DkAll, true).unwrap()), ["Payload"]);
    let tc = node.r#type().unwrap();
    assert_eq!(tc.id().unwrap(), format!("{M}/Node:1.0"));
}

#[test]
fn unions_enums_and_constants() {
    let Definition::Union(u) = lookup(&format!("{M}/ByColor:1.0")) else {
        panic!()
    };
    assert_eq!(u.discriminator_type().unwrap().kind(), TCKind::Enum);
    let members = u.members().unwrap();
    let rows: Vec<_> = members
        .iter()
        .map(|m| (m.name.clone(), m.label.typecode().kind()))
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], ("rg".to_owned(), TCKind::Enum));
    assert_eq!(rows[1].0, "rg");
    let Definition::Union(by_long) = lookup(&format!("{M}/ByLong:1.0")) else {
        panic!()
    };
    let members = by_long.members().unwrap();
    assert_eq!(
        members[1].label.extract::<rustorb_core::idl::Long>(),
        Some(-2)
    );
    // The default member's label is the octet 0.
    assert_eq!(members[2].name, "other");
    assert_eq!(
        members[2].label.extract::<rustorb_core::idl::Octet>(),
        Some(0)
    );

    let Definition::Enum(e) = lookup(&format!("{M}/Color:1.0")) else {
        panic!()
    };
    assert_eq!(e.members().unwrap(), ["RED", "GREEN", "BLUE"]);

    let Definition::Constant(c) = lookup(&format!("{M}/C_LONGLONG:1.0")) else {
        panic!()
    };
    assert_eq!(
        c.value().unwrap().extract::<rustorb_core::idl::LongLong>(),
        Some(-9_000_000_000)
    );
    let Definition::Constant(c) = lookup(&format!("{M}/C_ALIASED:1.0")) else {
        panic!()
    };
    assert_eq!(c.r#type().unwrap().kind(), TCKind::Alias);
    assert_eq!(
        c.type_def().unwrap().unwrap().def_kind().unwrap(),
        DK::DkAlias
    );
    let Definition::Constant(c) = lookup(&format!("{M}/C_FIXED:1.0")) else {
        panic!()
    };
    let v = c.value().unwrap();
    assert_eq!(v.typecode().fixed_digits().unwrap(), 4);
    let Definition::Constant(c) = lookup(&format!("{M}/C_STRING:1.0")) else {
        panic!()
    };
    assert_eq!(
        c.value()
            .unwrap()
            .extract::<rustorb_core::idl::String>()
            .as_deref(),
        Some("quote \" and backslash \\")
    );
    let d = c.describe().unwrap();
    let cd = d.value.extract::<ir::ConstantDescription>().unwrap();
    assert_eq!(cd.name, "C_STRING");
}

#[test]
fn types_without_a_name() {
    let Definition::Alias(matrix) = lookup(&format!("{M}/Matrix:1.0")) else {
        panic!()
    };
    let outer =
        ir::ArrayDef::unchecked_narrow(matrix.original_type_def().unwrap().unwrap().into_object());
    assert_eq!(outer.length().unwrap(), 2);
    let inner =
        ir::ArrayDef::unchecked_narrow(outer.element_type_def().unwrap().unwrap().into_object());
    assert_eq!(inner.length().unwrap(), 3);
    assert_eq!(inner.element_type().unwrap().kind(), TCKind::Long);
    let Definition::Alias(name8) = lookup(&format!("{M}/Name8:1.0")) else {
        panic!()
    };
    let s =
        ir::StringDef::unchecked_narrow(name8.original_type_def().unwrap().unwrap().into_object());
    assert_eq!(s.def_kind().unwrap(), DK::DkString);
    assert_eq!(s.bound().unwrap(), 8);
    let Definition::Alias(w) = lookup(&format!("{M}/WName4:1.0")) else {
        panic!()
    };
    let w = ir::WstringDef::unchecked_narrow(w.original_type_def().unwrap().unwrap().into_object());
    assert_eq!(w.bound().unwrap(), 4);
    let Definition::Alias(money) = lookup(&format!("{M}/Money:1.0")) else {
        panic!()
    };
    let f =
        ir::FixedDef::unchecked_narrow(money.original_type_def().unwrap().unwrap().into_object());
    assert_eq!((f.digits().unwrap(), f.scale().unwrap()), (9, 2));
    let long = r().get_primitive(PrimitiveKind::PkLong).unwrap().unwrap();
    assert_eq!(long.kind().unwrap(), PrimitiveKind::PkLong);
    assert_eq!(long.r#type().unwrap().kind(), TCKind::Long);
    let vb = r()
        .get_primitive(PrimitiveKind::PkValueBase)
        .unwrap()
        .unwrap();
    assert_eq!(
        vb.r#type().unwrap().id().unwrap(),
        "IDL:omg.org/CORBA/ValueBase:1.0"
    );
}

#[test]
fn interfaces_operations_and_attributes() {
    let Definition::Interface(base) = lookup(&format!("{M}/Base:1.0")) else {
        panic!()
    };
    assert_eq!(base.r#type().unwrap().kind(), TCKind::Objref);
    let ops = base.contents(DK::DkOperation, true).unwrap();
    assert_eq!(names(&ops), ["op", "notify", "with_context"]);
    let Definition::Operation(op) = Definition::of(ops[0].clone().unwrap()).unwrap() else {
        panic!()
    };
    assert_eq!(op.result().unwrap().kind(), TCKind::Long);
    assert_eq!(op.mode().unwrap(), OperationMode::OpNormal);
    let params = op.params().unwrap();
    let modes: Vec<_> = params.iter().map(|p| (p.name.as_str(), p.mode)).collect();
    assert_eq!(
        modes,
        [
            ("a", ParameterMode::ParamIn),
            ("b", ParameterMode::ParamOut),
            ("c", ParameterMode::ParamInout)
        ]
    );
    let ex = op.exceptions().unwrap();
    assert_eq!(ex.len(), 2);
    assert_eq!(
        ex[1].as_ref().unwrap().r#type().unwrap().id().unwrap(),
        format!("{M}/Base/Inner:1.0")
    );
    let notify = ir::OperationDef::unchecked_narrow(ops[1].clone().unwrap().into_object());
    assert_eq!(notify.mode().unwrap(), OperationMode::OpOneway);
    let with_context = ir::OperationDef::unchecked_narrow(ops[2].clone().unwrap().into_object());
    assert_eq!(with_context.contexts().unwrap(), ["APP", "USER*"]);

    let Definition::Attribute(counter) =
        Definition::of(base.lookup("counter").unwrap().unwrap()).unwrap()
    else {
        panic!()
    };
    assert_eq!(counter.mode().unwrap(), AttributeMode::AttrNormal);
    assert_eq!(counter.get_exceptions().unwrap()[0].name, "Failed");
    assert_eq!(counter.set_exceptions().unwrap()[0].name, "Inner");
    let d = counter.describe_attribute().unwrap();
    assert_eq!(d.put_exceptions[0].id, format!("{M}/Base/Inner:1.0"));

    let Definition::Interface(derived) = lookup(&format!("{M}/Derived:2.1")) else {
        panic!()
    };
    assert_eq!(derived.version().unwrap(), "2.1");
    assert!(derived.is_a(&format!("{M}/Base:1.0")).unwrap());
    assert!(derived.is_a(&format!("{M}/Shape:1.0")).unwrap());
    assert!(!derived.is_a(&format!("{M}/Helper:1.0")).unwrap());
    let bases = derived.base_interfaces().unwrap();
    assert_eq!(bases.len(), 2);
    assert_eq!(
        bases[1].as_ref().unwrap().def_kind().unwrap(),
        DK::DkAbstractInterface
    );
    let full = derived.describe_interface().unwrap();
    let ops: Vec<_> = full.operations.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(ops, ["peer", "op", "notify", "with_context", "area"]);
    assert_eq!(full.attributes.len(), 3);
    assert_eq!(
        full.base_interfaces,
        [format!("{M}/Base:1.0"), format!("{M}/Shape:1.0")]
    );
    let ext = derived.describe_ext_interface().unwrap();
    assert_eq!(ext.attributes[0].get_exceptions[0].name, "Failed");
    // The inherited contents, unless excluded.
    assert_eq!(derived.contents(DK::DkAll, true).unwrap().len(), 1);
    assert!(derived.contents(DK::DkAll, false).unwrap().len() > 1);
    // Contained::describe of an interface and of an operation.
    let d = derived.describe().unwrap();
    assert_eq!(d.kind, DK::DkInterface);
    let id = d.value.extract::<ir::InterfaceDescription>().unwrap();
    assert_eq!(id.base_interfaces.len(), 2);
    let descriptions = base.describe_contents(DK::DkOperation, true, 2).unwrap();
    assert_eq!(descriptions.len(), 2);
    let od = descriptions[0]
        .value
        .extract::<ir::OperationDescription>()
        .unwrap();
    assert_eq!(od.parameters.len(), 3);
    assert_eq!(od.exceptions.len(), 2);

    let Definition::AbstractInterface(shape) = lookup(&format!("{M}/Shape:1.0")) else {
        panic!()
    };
    assert_eq!(shape.r#type().unwrap().kind(), TCKind::AbstractInterface);
    let Definition::LocalInterface(helper) = lookup(&format!("{M}/Helper:1.0")) else {
        panic!()
    };
    assert_eq!(helper.r#type().unwrap().kind(), TCKind::LocalInterface);
}

#[test]
fn valuetypes() {
    let Definition::Value(point) = lookup(&format!("{M}/Point:1.0")) else {
        panic!()
    };
    let inits = point.ext_initializers().unwrap();
    assert_eq!(inits[0].name, "create");
    assert_eq!(inits[0].members.len(), 2);
    assert_eq!(inits[0].exceptions[0].name, "Failed");
    assert_eq!(point.initializers().unwrap()[0].members[1].name, "y");
    let full = point.describe_value().unwrap();
    let members: Vec<_> = full
        .members
        .iter()
        .map(|m| (m.name.as_str(), m.access))
        .collect();
    assert_eq!(
        members,
        [("x", ir::PUBLIC_MEMBER), ("y", ir::PRIVATE_MEMBER)]
    );
    assert_eq!(full.operations[0].name, "sum");
    let vm =
        ir::ValueMemberDef::unchecked_narrow(point.lookup("y").unwrap().unwrap().into_object());
    assert_eq!(vm.access().unwrap(), ir::PRIVATE_MEMBER);

    let Definition::Value(p3) = lookup(&format!("{M}/Point3:1.0")) else {
        panic!()
    };
    assert!(p3.is_truncatable().unwrap());
    assert!(!p3.is_abstract().unwrap());
    assert_eq!(
        p3.base_value().unwrap().unwrap().id().unwrap(),
        format!("{M}/Point:1.0")
    );
    assert_eq!(p3.abstract_base_values().unwrap().len(), 1);
    assert_eq!(p3.supported_interfaces().unwrap().len(), 1);
    assert!(p3.is_a(&format!("{M}/Point:1.0")).unwrap());
    assert!(p3.is_a(&format!("{M}/Base:1.0")).unwrap());
    let ext = p3.describe_ext_value().unwrap();
    assert_eq!(ext.base_value, format!("{M}/Point:1.0"));
    assert!(ext.is_truncatable);
    let d = p3
        .describe()
        .unwrap()
        .value
        .extract::<ir::ValueDescription>()
        .unwrap();
    assert_eq!(d.supported_interfaces, [format!("{M}/Base:1.0")]);
    // Inherited state members are in the contents unless excluded.
    assert_eq!(names(&p3.contents(DK::DkValueMember, true).unwrap()), ["z"]);
    assert_eq!(
        names(&p3.contents(DK::DkValueMember, false).unwrap()),
        ["z", "x", "y"]
    );

    let Definition::ValueBox(b) = lookup(&format!("{M}/NameBox:1.0")) else {
        panic!()
    };
    assert_eq!(
        b.original_type_def().unwrap().unwrap().def_kind().unwrap(),
        DK::DkAlias
    );
    assert_eq!(b.r#type().unwrap().kind(), TCKind::ValueBox);
}

#[test]
fn exceptions_and_natives() {
    let Definition::Exception(e) = lookup(&format!("{M}/Failed:1.0")) else {
        panic!()
    };
    assert_eq!(e.r#type().unwrap().kind(), TCKind::Except);
    assert_eq!(e.members().unwrap()[1].name, "code");
    let d = e
        .describe()
        .unwrap()
        .value
        .extract::<ir::ExceptionDescription>()
        .unwrap();
    assert_eq!(d.id, format!("{M}/Failed:1.0"));
    let Definition::Native(n) = lookup(&format!("{M}/Handle:1.0")) else {
        panic!()
    };
    assert_eq!(n.r#type().unwrap().kind(), TCKind::Native);
}

#[test]
fn canonical_type_codes() {
    let partial = TypeCode::objref(&format!("{M}/Base:1.0"), "").unwrap();
    let full = r().get_canonical_typecode(&partial).unwrap();
    assert_eq!(full.name().unwrap(), "Base");
    let seq = TypeCode::sequence(&partial, 0).unwrap();
    let full = r().get_canonical_typecode(&seq).unwrap();
    assert_eq!(full.content_type().unwrap().name().unwrap(), "Base");
    let unknown = TypeCode::objref("IDL:Unknown:1.0", "Unknown").unwrap();
    assert_eq!(
        r().get_canonical_typecode(&unknown).unwrap().id().unwrap(),
        "IDL:Unknown:1.0"
    );
}

#[test]
fn writes_are_not_implemented() {
    let no_implement = |e: rustorb_core::SystemException| {
        assert_eq!(e.kind(), Some(SystemExceptionKind::NO_IMPLEMENT), "{e}");
    };
    no_implement(r().create_module("IDL:X:1.0", "X", "1.0").unwrap_err());
    no_implement(r().create_string(4).unwrap_err());
    no_implement(r().destroy().unwrap_err());
    let c = r().lookup_id("IDL:GLOBAL_LIMIT:1.0").unwrap().unwrap();
    no_implement(c.set_name("other").unwrap_err());
    let Definition::Interface(base) = lookup(&format!("{M}/Base:1.0")) else {
        panic!()
    };
    no_implement(base.set_base_interfaces(&[]).unwrap_err());
}

#[test]
fn a_reference_is_kept_in_the_model() {
    // The ObjectIds name the definitions: the same definition is the same
    // object key on every call.
    let a = r().lookup_id(&format!("{M}/Base:1.0")).unwrap().unwrap();
    let b = r().lookup("::IfrMapping::Base").unwrap().unwrap();
    let key = |o: &ir::Contained| {
        o.object()
            .ior()
            .iiop_profiles()
            .find_map(Result::ok)
            .unwrap()
            .object_key
    };
    assert_eq!(key(&a), key(&b));
    assert_eq!(
        repo().2.model().kind_of(&format!("{M}/Base:1.0")),
        Some(rustorb_ifr::Kind::Interface)
    );
}
