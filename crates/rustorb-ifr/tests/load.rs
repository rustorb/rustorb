//! Reading and merging IFR data files.

use std::path::PathBuf;

use rustorb_core::TCKind;
use rustorb_ifr::{Kind, LoadError, Model, ModelBuilder};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn text(name: &str) -> String {
    std::fs::read_to_string(data(name)).unwrap()
}

#[test]
fn loads_every_kind() {
    let m = Model::load([data("IfrMapping.ifr.json")]).unwrap();
    for (id, kind) in [
        ("IDL:IfrCommon:1.0", Kind::Module),
        ("IDL:IfrCommon/Time:1.0", Kind::Struct),
        ("IDL:GLOBAL_LIMIT:1.0", Kind::Constant),
        ("IDL:rustorb.org/IfrMapping/Node/Payload:1.0", Kind::Struct),
        ("IDL:rustorb.org/IfrMapping/ByColor:1.0", Kind::Union),
        ("IDL:rustorb.org/IfrMapping/Color:1.0", Kind::Enum),
        ("IDL:rustorb.org/IfrMapping/Matrix:1.0", Kind::Alias),
        ("IDL:rustorb.org/IfrMapping/Failed:1.0", Kind::Exception),
        ("IDL:rustorb.org/IfrMapping/Base:1.0", Kind::Interface),
        ("IDL:rustorb.org/IfrMapping/Base/op:1.0", Kind::Operation),
        (
            "IDL:rustorb.org/IfrMapping/Base/counter:1.0",
            Kind::Attribute,
        ),
        (
            "IDL:rustorb.org/IfrMapping/Shape:1.0",
            Kind::AbstractInterface,
        ),
        (
            "IDL:rustorb.org/IfrMapping/Helper:1.0",
            Kind::LocalInterface,
        ),
        ("IDL:rustorb.org/IfrMapping/Derived:2.1", Kind::Interface),
        ("IDL:rustorb.org/IfrMapping/Point:1.0", Kind::Value),
        ("IDL:rustorb.org/IfrMapping/Point/x:1.0", Kind::ValueMember),
        ("IDL:rustorb.org/IfrMapping/LongBox:1.0", Kind::ValueBox),
        ("IDL:rustorb.org/IfrMapping/Handle:1.0", Kind::Native),
    ] {
        assert_eq!(m.kind_of(id), Some(kind), "{id}");
    }
}

#[test]
fn builds_type_codes() {
    let m = Model::load([data("IfrMapping.ifr.json")]).unwrap();
    // A struct that contains a sequence of itself.
    let node = m.type_code("IDL:rustorb.org/IfrMapping/Node:1.0").unwrap();
    assert_eq!(node.kind(), TCKind::Struct);
    let children = node.member_type(1).unwrap();
    assert_eq!(children.kind(), TCKind::Sequence);
    assert_eq!(
        children.content_type().unwrap().id().unwrap(),
        "IDL:rustorb.org/IfrMapping/Node:1.0"
    );
    // A union with several labels on one member and a default member.
    let by_color = m
        .type_code("IDL:rustorb.org/IfrMapping/ByColor:1.0")
        .unwrap();
    assert_eq!(by_color.member_count().unwrap(), 3);
    assert_eq!(by_color.member_name(1).unwrap(), "rg");
    assert_eq!(by_color.member_label_value(1).unwrap(), Some(1));
    let by_long = m
        .type_code("IDL:rustorb.org/IfrMapping/ByLong:1.0")
        .unwrap();
    assert_eq!(by_long.default_index().unwrap(), 2);
    assert_eq!(by_long.member_label_value(1).unwrap(), Some(-2));
    // Valuetypes: the truncatable one has its concrete base.
    let p3 = m
        .type_code("IDL:rustorb.org/IfrMapping/Point3:1.0")
        .unwrap();
    assert_eq!(p3.type_modifier().unwrap(), 3);
    assert_eq!(
        p3.concrete_base_type().unwrap().unwrap().id().unwrap(),
        "IDL:rustorb.org/IfrMapping/Point:1.0"
    );
    let matrix = m
        .type_code("IDL:rustorb.org/IfrMapping/Matrix:1.0")
        .unwrap();
    let outer = matrix.content_type().unwrap();
    assert_eq!(outer.length().unwrap(), 2);
    assert_eq!(outer.content_type().unwrap().length().unwrap(), 3);
    assert_eq!(
        m.type_code("IDL:rustorb.org/IfrMapping/Shape:1.0")
            .unwrap()
            .kind(),
        TCKind::AbstractInterface
    );
    assert_eq!(
        m.type_code("IDL:rustorb.org/IfrMapping/Handle:1.0")
            .unwrap()
            .kind(),
        TCKind::Native
    );
}

#[test]
fn merges_files_that_share_definitions() {
    let all = [
        "IfrMapping.ifr.json",
        "CosNaming.ifr.json",
        "InteropTest.ifr.json",
        "ValueTest.ifr.json",
    ];
    let one = Model::load([data("IfrMapping.ifr.json")]).unwrap();
    // The same file twice: every definition once.
    let twice = Model::load([data("IfrMapping.ifr.json"), data("IfrMapping.ifr.json")]).unwrap();
    assert_eq!(twice.len(), one.len());
    let m = Model::load(all.map(data)).unwrap();
    assert!(m.contains("IDL:omg.org/CosNaming/NamingContextExt:1.0"));
    assert!(m.contains("IDL:rustorb.org/IfrMapping/Node:1.0"));
}

#[test]
fn reopened_modules_are_merged() {
    let a = r#"{"rustorb_ifr": 1, "generator": "t", "source": "a.idl", "definitions": [
        {"kind": "module", "name": "M", "id": "IDL:M:1.0", "version": "1.0", "contents": [
            {"kind": "alias", "name": "A", "id": "IDL:M/A:1.0", "version": "1.0", "file": "a.idl",
             "type": {"kind": "long"}}]}]}"#;
    let b = r#"{"rustorb_ifr": 1, "generator": "t", "source": "b.idl", "definitions": [
        {"kind": "module", "name": "M", "id": "IDL:M:1.0", "version": "1.0", "contents": [
            {"kind": "alias", "name": "A", "id": "IDL:M/A:1.0", "version": "1.0", "file": "other.idl",
             "type": {"kind": "long"}},
            {"kind": "alias", "name": "B", "id": "IDL:M/B:1.0", "version": "1.0", "file": "b.idl",
             "type": {"ref": "IDL:M/A:1.0"}}]}]}"#;
    let mut builder = ModelBuilder::new();
    builder.add_json("a.ifr.json", a).unwrap();
    builder.add_json("b.ifr.json", b).unwrap();
    let m = builder.build().unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(
        m.type_code("IDL:M/B:1.0")
            .unwrap()
            .content_type()
            .unwrap()
            .kind(),
        TCKind::Alias
    );
}

#[test]
fn a_different_definition_with_the_same_id_is_a_conflict() {
    let original = text("IfrMapping.ifr.json");
    let mut j: serde_json::Value = serde_json::from_str(&original).unwrap();
    // IfrCommon::Time::nsec becomes a long.
    j["definitions"][0]["contents"][0]["members"][1]["type"]["kind"] = "long".into();
    let changed = j.to_string();
    let mut builder = ModelBuilder::new();
    builder.add_json("A.ifr.json", &original).unwrap();
    let e = builder.add_json("B.ifr.json", &changed).unwrap_err();
    let LoadError::Conflict { id, first, second } = &e else {
        panic!("expected a conflict, got {e}");
    };
    assert_eq!(id, "IDL:IfrCommon/Time:1.0");
    assert_eq!(first.data_file, "A.ifr.json");
    assert_eq!(second.data_file, "B.ifr.json");
    assert_eq!(first.idl_file.as_deref(), Some("IfrIncluded.idl"));
    let message = e.to_string();
    assert!(
        message.contains("A.ifr.json") && message.contains("B.ifr.json"),
        "{message}"
    );
}

#[test]
fn a_clash_of_names_is_a_conflict() {
    let a = r#"{"rustorb_ifr": 1, "definitions": [
        {"kind": "alias", "name": "A", "id": "IDL:A:1.0", "version": "1.0", "type": {"kind": "long"}}]}"#;
    let b = r#"{"rustorb_ifr": 1, "definitions": [
        {"kind": "alias", "name": "a", "id": "IDL:A:1.1", "version": "1.1", "type": {"kind": "long"}}]}"#;
    let mut builder = ModelBuilder::new();
    builder.add_json("a", a).unwrap();
    let e = builder.add_json("b", b).unwrap_err();
    assert!(
        matches!(e, LoadError::Conflict { ref id, .. } if id == "::a"),
        "{e}"
    );
}

#[test]
fn rejects_bad_files() {
    let e = Model::from_json("x", r#"{"rustorb_ifr": 2, "definitions": []}"#).unwrap_err();
    assert!(matches!(e, LoadError::UnknownVersion { .. }), "{e}");
    let e = Model::from_json("x", "{").unwrap_err();
    assert!(matches!(e, LoadError::Json { .. }), "{e}");
    let missing = r#"{"rustorb_ifr": 1, "definitions": [
        {"kind": "alias", "name": "A", "id": "IDL:A:1.0", "version": "1.0", "type": {"ref": "IDL:B:1.0"}}]}"#;
    let e = Model::from_json("x", missing).unwrap_err();
    assert!(e.to_string().contains("IDL:B:1.0 is not defined"), "{e}");
    let bad_value = r#"{"rustorb_ifr": 1, "definitions": [
        {"kind": "constant", "name": "C", "id": "IDL:C:1.0", "version": "1.0", "type": {"kind": "octet"}, "value": 256}]}"#;
    let e = Model::from_json("x", bad_value).unwrap_err();
    assert!(matches!(e, LoadError::Invalid { .. }), "{e}");
    let misplaced = r#"{"rustorb_ifr": 1, "definitions": [
        {"kind": "operation", "name": "op", "id": "IDL:op:1.0", "version": "1.0", "result": {"kind": "void"},
         "mode": "normal", "params": [], "exceptions": [], "contexts": []}]}"#;
    let e = Model::from_json("x", misplaced).unwrap_err();
    assert!(e.to_string().contains("cannot be defined"), "{e}");
    let e = Model::load(["/nonexistent/x.ifr.json"]).unwrap_err();
    assert!(matches!(e, LoadError::Io { .. }), "{e}");
}
