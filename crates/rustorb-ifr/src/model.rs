//! The definitions an Interface Repository serves: a tree of definitions
//! read from IFR data files ([`crate::load`]), with an index by repository
//! id and the TypeCodes built once at load time.
//!
//! The model does not change once loaded, so the servants read it without
//! locks.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;

use rustorb_core::{Any, TCKind, TypeCode, Value};

use crate::load::{LoadError, Loader};

/// The index of a definition in a [`Model`].
pub(crate) type DefId = usize;

/// The kind of a definition, as the `kind` of the data file (the IFR's
/// `DefinitionKind` without `dk_`, in snake case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// `module` (`ModuleDef`).
    Module,
    /// `const` (`ConstantDef`).
    Constant,
    /// `struct` (`StructDef`).
    Struct,
    /// `exception` (`ExceptionDef`).
    Exception,
    /// `union` (`UnionDef`).
    Union,
    /// `enum` (`EnumDef`).
    Enum,
    /// `typedef` (`AliasDef`).
    Alias,
    /// `native` (`NativeDef`).
    Native,
    /// `interface` (`InterfaceDef`).
    Interface,
    /// `abstract interface` (`AbstractInterfaceDef`).
    AbstractInterface,
    /// `local interface` (`LocalInterfaceDef`).
    LocalInterface,
    /// An operation (`OperationDef`).
    Operation,
    /// An attribute (`AttributeDef`).
    Attribute,
    /// `valuetype` (`ValueDef`).
    Value,
    /// A state member of a valuetype (`ValueMemberDef`).
    ValueMember,
    /// A value box (`ValueBoxDef`).
    ValueBox,
}

impl Kind {
    const ALL: [Kind; 16] = [
        Kind::Module,
        Kind::Constant,
        Kind::Struct,
        Kind::Exception,
        Kind::Union,
        Kind::Enum,
        Kind::Alias,
        Kind::Native,
        Kind::Interface,
        Kind::AbstractInterface,
        Kind::LocalInterface,
        Kind::Operation,
        Kind::Attribute,
        Kind::Value,
        Kind::ValueMember,
        Kind::ValueBox,
    ];

    /// The name of the kind in the data file.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Module => "module",
            Kind::Constant => "constant",
            Kind::Struct => "struct",
            Kind::Exception => "exception",
            Kind::Union => "union",
            Kind::Enum => "enum",
            Kind::Alias => "alias",
            Kind::Native => "native",
            Kind::Interface => "interface",
            Kind::AbstractInterface => "abstract_interface",
            Kind::LocalInterface => "local_interface",
            Kind::Operation => "operation",
            Kind::Attribute => "attribute",
            Kind::Value => "value",
            Kind::ValueMember => "value_member",
            Kind::ValueBox => "value_box",
        }
    }

    /// The kind named `s` in the data file.
    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Whether definitions of this kind contain other definitions.
    pub fn is_container(self) -> bool {
        matches!(
            self,
            Kind::Module
                | Kind::Struct
                | Kind::Exception
                | Kind::Union
                | Kind::Interface
                | Kind::AbstractInterface
                | Kind::LocalInterface
                | Kind::Value
        )
    }

    /// Whether definitions of this kind are types (`IDLType`): a reference
    /// to them can be the type of a member.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            Kind::Struct
                | Kind::Union
                | Kind::Enum
                | Kind::Alias
                | Kind::Native
                | Kind::Interface
                | Kind::AbstractInterface
                | Kind::LocalInterface
                | Kind::Value
                | Kind::ValueBox
        )
    }

    /// Whether this is one of the three kinds of interface.
    pub fn is_interface(self) -> bool {
        matches!(
            self,
            Kind::Interface | Kind::AbstractInterface | Kind::LocalInterface
        )
    }

    /// Whether definitions of this kind have a TypeCode of their own.
    pub(crate) fn has_type_code(self) -> bool {
        self.is_type() || self == Kind::Exception
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A basic type (the IFR's `PrimitiveKind`), in the order of
/// `PrimitiveKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Primitive {
    Null,
    Void,
    Short,
    Long,
    UShort,
    ULong,
    Float,
    Double,
    Boolean,
    Char,
    Octet,
    Any,
    TypeCode,
    Principal,
    /// `string` without a bound.
    String,
    /// `Object`.
    Objref,
    LongLong,
    ULongLong,
    LongDouble,
    WChar,
    /// `wstring` without a bound.
    WString,
    /// `ValueBase`.
    ValueBase,
}

impl Primitive {
    const ALL: [Primitive; 22] = [
        Primitive::Null,
        Primitive::Void,
        Primitive::Short,
        Primitive::Long,
        Primitive::UShort,
        Primitive::ULong,
        Primitive::Float,
        Primitive::Double,
        Primitive::Boolean,
        Primitive::Char,
        Primitive::Octet,
        Primitive::Any,
        Primitive::TypeCode,
        Primitive::Principal,
        Primitive::String,
        Primitive::Objref,
        Primitive::LongLong,
        Primitive::ULongLong,
        Primitive::LongDouble,
        Primitive::WChar,
        Primitive::WString,
        Primitive::ValueBase,
    ];

    /// The name in the data file (`PrimitiveKind` without `pk_`).
    pub fn as_str(self) -> &'static str {
        match self {
            Primitive::Null => "null",
            Primitive::Void => "void",
            Primitive::Short => "short",
            Primitive::Long => "long",
            Primitive::UShort => "ushort",
            Primitive::ULong => "ulong",
            Primitive::Float => "float",
            Primitive::Double => "double",
            Primitive::Boolean => "boolean",
            Primitive::Char => "char",
            Primitive::Octet => "octet",
            Primitive::Any => "any",
            Primitive::TypeCode => "TypeCode",
            Primitive::Principal => "Principal",
            Primitive::String => "string",
            Primitive::Objref => "objref",
            Primitive::LongLong => "longlong",
            Primitive::ULongLong => "ulonglong",
            Primitive::LongDouble => "longdouble",
            Primitive::WChar => "wchar",
            Primitive::WString => "wstring",
            Primitive::ValueBase => "value_base",
        }
    }

    /// The basic type named `s` in the data file.
    pub fn from_name(s: &str) -> Option<Primitive> {
        Primitive::ALL.into_iter().find(|p| p.as_str() == s)
    }

    /// The position in `PrimitiveKind`.
    pub fn index(self) -> u32 {
        self as u32
    }

    /// The basic type at position `i` of `PrimitiveKind`.
    pub fn from_index(i: u32) -> Option<Primitive> {
        Primitive::ALL.get(i as usize).copied()
    }

    /// The TypeCode of the type.
    pub fn type_code(self) -> TypeCode {
        let simple = |k| TypeCode::simple(k).expect("a simple kind");
        match self {
            Primitive::Null => TypeCode::null(),
            Primitive::Void => TypeCode::void(),
            Primitive::Short => simple(TCKind::Short),
            Primitive::Long => simple(TCKind::Long),
            Primitive::UShort => simple(TCKind::UShort),
            Primitive::ULong => simple(TCKind::ULong),
            Primitive::Float => simple(TCKind::Float),
            Primitive::Double => simple(TCKind::Double),
            Primitive::Boolean => simple(TCKind::Boolean),
            Primitive::Char => simple(TCKind::Char),
            Primitive::Octet => simple(TCKind::Octet),
            Primitive::Any => simple(TCKind::Any),
            Primitive::TypeCode => simple(TCKind::TypeCode),
            Primitive::Principal => simple(TCKind::Principal),
            Primitive::String => TypeCode::string(0),
            Primitive::Objref => TypeCode::object(),
            Primitive::LongLong => simple(TCKind::LongLong),
            Primitive::ULongLong => simple(TCKind::ULongLong),
            Primitive::LongDouble => simple(TCKind::LongDouble),
            Primitive::WChar => simple(TCKind::WChar),
            Primitive::WString => TypeCode::wstring(0),
            Primitive::ValueBase => TypeCode::value_tc(
                TCKind::Value,
                VALUE_BASE_ID,
                "ValueBase",
                0,
                None,
                &[] as &[(&str, TypeCode, i16)],
            )
            .expect("a valid TypeCode"),
        }
    }
}

/// The repository id of `ValueBase`.
pub(crate) const VALUE_BASE_ID: &str = "IDL:omg.org/CORBA/ValueBase:1.0";
/// The repository id of `Object`.
pub(crate) const OBJECT_ID: &str = "IDL:omg.org/CORBA/Object:1.0";

/// The type of a member, a parameter or a constant: a named type by its
/// repository id, or a type without a name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    /// A named type (`{"ref": ID}`).
    Ref(String),
    /// A basic type, unbounded `string` and `wstring` included.
    Primitive(Primitive),
    /// `string<N>` (`N` > 0).
    String(u32),
    /// `wstring<N>` (`N` > 0).
    WString(u32),
    /// `sequence<T, N>`; 0 is unbounded.
    Sequence(u32, Box<Type>),
    /// An array dimension of the given length.
    Array(u32, Box<Type>),
    /// `fixed<digits, scale>`.
    Fixed(u16, i16),
}

impl Type {
    /// A text that names the type, the object id of its `IDLType` object
    /// when it has no name: `long`, `string<8>`, `sequence<4,@N:ID>`... A
    /// repository id is written with its length (`@len:id`), so that any
    /// character may appear in it.
    pub(crate) fn canonical(&self) -> String {
        let mut s = String::new();
        self.write_canonical(&mut s);
        s
    }

    fn write_canonical(&self, s: &mut String) {
        use std::fmt::Write;
        match self {
            Type::Ref(id) => {
                let _ = write!(s, "@{}:{id}", id.len());
            }
            Type::Primitive(p) => s.push_str(p.as_str()),
            Type::String(b) => {
                let _ = write!(s, "string<{b}>");
            }
            Type::WString(b) => {
                let _ = write!(s, "wstring<{b}>");
            }
            Type::Sequence(b, e) => {
                s.push_str("sequence<");
                e.write_canonical(s);
                let _ = write!(s, ",{b}>");
            }
            Type::Array(n, e) => {
                s.push_str("array<");
                e.write_canonical(s);
                let _ = write!(s, ",{n}>");
            }
            Type::Fixed(d, sc) => {
                let _ = write!(s, "fixed<{d},{sc}>");
            }
        }
    }

    /// The type [`Type::canonical`] wrote.
    pub(crate) fn parse_canonical(s: &str) -> Option<Type> {
        let (t, rest) = Type::parse_prefix(s)?;
        rest.is_empty().then_some(t)
    }

    fn parse_prefix(s: &str) -> Option<(Type, &str)> {
        fn number<T: std::str::FromStr>(s: &str, end: char) -> Option<(T, &str)> {
            let i = s.find(end)?;
            Some((s[..i].parse().ok()?, &s[i + 1..]))
        }
        if let Some(rest) = s.strip_prefix('@') {
            let (len, rest) = number::<usize>(rest, ':')?;
            let id = rest.get(..len)?;
            return Some((Type::Ref(id.to_owned()), &rest[len..]));
        }
        for (prefix, seq) in [("sequence<", true), ("array<", false)] {
            if let Some(rest) = s.strip_prefix(prefix) {
                let (elem, rest) = Type::parse_prefix(rest)?;
                let (n, rest) = number::<u32>(rest.strip_prefix(',')?, '>')?;
                let elem = Box::new(elem);
                return Some((
                    if seq {
                        Type::Sequence(n, elem)
                    } else {
                        Type::Array(n, elem)
                    },
                    rest,
                ));
            }
        }
        if let Some(rest) = s.strip_prefix("string<") {
            let (b, rest) = number::<u32>(rest, '>')?;
            return Some((Type::String(b), rest));
        }
        if let Some(rest) = s.strip_prefix("wstring<") {
            let (b, rest) = number::<u32>(rest, '>')?;
            return Some((Type::WString(b), rest));
        }
        if let Some(rest) = s.strip_prefix("fixed<") {
            let (d, rest) = number::<u16>(rest, ',')?;
            let (sc, rest) = number::<i16>(rest, '>')?;
            return Some((Type::Fixed(d, sc), rest));
        }
        let end = s.find([',', '>']).unwrap_or(s.len());
        let p = Primitive::from_name(&s[..end])?;
        Some((Type::Primitive(p), &s[end..]))
    }
}

/// A member of a struct or an exception, or a parameter of an
/// initializer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Member {
    pub name: String,
    pub ty: Type,
}

/// A member of a union, with its labels as written in the data file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct UnionMember {
    pub name: String,
    pub ty: Type,
    pub labels: Vec<serde_json::Value>,
    pub default: bool,
}

/// The direction of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParamMode {
    In,
    Out,
    InOut,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Param {
    pub name: String,
    pub ty: Type,
    pub mode: ParamMode,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Initializer {
    pub name: String,
    pub params: Vec<Member>,
    pub exceptions: Vec<String>,
}

/// What a definition holds besides its name, id and contents.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Body {
    Module,
    Constant {
        ty: Type,
        value: serde_json::Value,
    },
    Struct {
        members: Vec<Member>,
    },
    Exception {
        members: Vec<Member>,
    },
    Union {
        discriminator: Type,
        members: Vec<UnionMember>,
    },
    Enum {
        members: Vec<String>,
    },
    Alias {
        ty: Type,
    },
    Native,
    Interface {
        bases: Vec<String>,
    },
    Operation {
        result: Type,
        oneway: bool,
        params: Vec<Param>,
        exceptions: Vec<String>,
        contexts: Vec<String>,
    },
    Attribute {
        ty: Type,
        readonly: bool,
        get_exceptions: Vec<String>,
        put_exceptions: Vec<String>,
    },
    Value {
        is_abstract: bool,
        custom: bool,
        truncatable: bool,
        base: Option<String>,
        abstract_bases: Vec<String>,
        supports: Vec<String>,
        initializers: Vec<Initializer>,
    },
    ValueMember {
        ty: Type,
        public: bool,
    },
    ValueBox {
        ty: Type,
    },
}

/// One definition.
#[derive(Debug)]
pub(crate) struct Def {
    pub kind: Kind,
    pub name: String,
    pub id: String,
    pub version: String,
    /// The IDL file it comes from (the data file's `file`, or the
    /// enclosing definition's).
    pub file: Option<String>,
    /// The data file it was read from.
    pub source: String,
    pub parent: Option<DefId>,
    pub contents: Vec<DefId>,
    pub body: Body,
    /// `::A::B`.
    pub absolute_name: String,
    /// The TypeCode of a type or an exception.
    pub tc: Option<TypeCode>,
}

/// The definitions of an Interface Repository, read from IFR data files
/// (format version 1, written by `rustorb-idl -bifr`).
///
/// ```no_run
/// let model = rustorb_ifr::Model::load(["BasicDataType.ifr.json", "DataPort.ifr.json"])?;
/// assert!(model.contains("IDL:RTC/TimedLong:1.0"));
/// # Ok::<(), rustorb_ifr::LoadError>(())
/// ```
pub struct Model {
    pub(crate) defs: Vec<Def>,
    /// The definitions outside any module (modules included).
    pub(crate) roots: Vec<DefId>,
    pub(crate) by_id: HashMap<String, DefId>,
}

impl fmt::Debug for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Model")
            .field("definitions", &self.defs.len())
            .finish_non_exhaustive()
    }
}

impl Model {
    /// Reads the data files `paths` and merges them (see
    /// [`ModelBuilder`]).
    pub fn load<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Result<Model, LoadError> {
        let mut b = ModelBuilder::new();
        for p in paths {
            b.add_file(p)?;
        }
        b.build()
    }

    /// A model of one data file given as text; `source` names it in
    /// errors.
    pub fn from_json(source: &str, text: &str) -> Result<Model, LoadError> {
        let mut b = ModelBuilder::new();
        b.add_json(source, text)?;
        b.build()
    }

    /// The number of definitions, the nested ones included.
    pub fn len(&self) -> usize {
        self.defs.len()
    }

    /// Whether the model has no definitions.
    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// Whether a definition has the repository id `id`.
    pub fn contains(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }

    /// The kind of the definition with the repository id `id`.
    pub fn kind_of(&self, id: &str) -> Option<Kind> {
        self.by_id.get(id).map(|&d| self.defs[d].kind)
    }

    /// The TypeCode of the type or exception with the repository id `id`.
    pub fn type_code(&self, id: &str) -> Option<TypeCode> {
        self.by_id.get(id).and_then(|&d| self.defs[d].tc.clone())
    }

    /// The repository ids of all definitions, in no particular order.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.by_id.keys().map(String::as_str)
    }

    pub(crate) fn def(&self, d: DefId) -> &Def {
        &self.defs[d]
    }

    pub(crate) fn find(&self, id: &str) -> Option<DefId> {
        self.by_id.get(id).copied()
    }

    /// The repository id of the definition that contains `d`, `""` at the
    /// top.
    pub(crate) fn defined_in(&self, d: DefId) -> &str {
        self.defs[d].parent.map_or("", |p| self.defs[p].id.as_str())
    }

    /// The TypeCode of `ty`.
    pub(crate) fn tc_of(&self, ty: &Type) -> TypeCode {
        self.type_tc(ty, &mut Vec::new())
            .expect("types are checked when the model is built")
    }

    // --- TypeCodes ----------------------------------------------------------

    /// Builds the TypeCodes of the types and exceptions, in order.
    pub(crate) fn build_type_codes(&mut self) -> Result<(), String> {
        for d in 0..self.defs.len() {
            if self.defs[d].kind.has_type_code() {
                let tc = self.def_tc(d, &mut Vec::new())?;
                self.defs[d].tc = Some(tc);
            }
        }
        Ok(())
    }

    fn type_tc(&self, ty: &Type, stack: &mut Vec<DefId>) -> Result<TypeCode, String> {
        let err = |e| format!("{e:?}");
        Ok(match ty {
            Type::Ref(id) => {
                let d = self
                    .find(id)
                    .ok_or_else(|| format!("no definition of {id}"))?;
                if let Some(tc) = &self.defs[d].tc {
                    return Ok(tc.clone());
                }
                if stack.contains(&d) {
                    if matches!(self.defs[d].kind, Kind::Struct | Kind::Union | Kind::Value) {
                        return Ok(TypeCode::recursive(id));
                    }
                    return Err(format!("{id} contains itself"));
                }
                self.def_tc(d, stack)?
            }
            Type::Primitive(p) => p.type_code(),
            Type::String(b) => TypeCode::string(*b),
            Type::WString(b) => TypeCode::wstring(*b),
            Type::Sequence(b, e) => {
                TypeCode::sequence(&self.type_tc(e, stack)?, *b).map_err(err)?
            }
            Type::Array(n, e) => TypeCode::array(&self.type_tc(e, stack)?, *n).map_err(err)?,
            Type::Fixed(d, s) => TypeCode::fixed(*d, *s).map_err(err)?,
        })
    }

    fn def_tc(&self, d: DefId, stack: &mut Vec<DefId>) -> Result<TypeCode, String> {
        stack.push(d);
        let r = self.def_tc_inner(d, stack);
        stack.pop();
        let def = &self.defs[d];
        r.map_err(|e| format!("{} ({}): {e}", def.id, def.kind))
    }

    fn def_tc_inner(&self, d: DefId, stack: &mut Vec<DefId>) -> Result<TypeCode, String> {
        let def = &self.defs[d];
        let (id, name) = (def.id.as_str(), def.name.as_str());
        let err = |e| format!("{e:?}");
        let members = |ms: &[Member], stack: &mut Vec<DefId>| {
            ms.iter()
                .map(|m| Ok((m.name.clone(), self.type_tc(&m.ty, stack)?)))
                .collect::<Result<Vec<_>, String>>()
        };
        Ok(match &def.body {
            Body::Struct { members: ms } => {
                TypeCode::struct_tc(id, name, &members(ms, stack)?).map_err(err)?
            }
            Body::Exception { members: ms } => {
                TypeCode::exception(id, name, &members(ms, stack)?).map_err(err)?
            }
            Body::Union {
                discriminator,
                members: ms,
            } => {
                let disc = self.type_tc(discriminator, stack)?;
                let mut entries = Vec::new();
                for m in ms {
                    let tc = self.type_tc(&m.ty, stack)?;
                    for l in &m.labels {
                        let key = label_value(&disc, l)?
                            .label_key()
                            .ok_or("a label that is not a discriminator value")?;
                        entries.push((Some(key), m.name.clone(), tc.clone()));
                    }
                    if m.default {
                        entries.push((None, m.name.clone(), tc));
                    }
                }
                TypeCode::union_tc(id, name, &disc, &entries).map_err(err)?
            }
            Body::Enum { members } => TypeCode::enum_tc(id, name, members).map_err(err)?,
            Body::Alias { ty } => {
                TypeCode::alias(id, name, &self.type_tc(ty, stack)?).map_err(err)?
            }
            Body::ValueBox { ty } => {
                TypeCode::value_box(id, name, &self.type_tc(ty, stack)?).map_err(err)?
            }
            Body::Native => TypeCode::interface(TCKind::Native, id, name).map_err(err)?,
            Body::Interface { .. } => {
                let kind = match def.kind {
                    Kind::AbstractInterface => TCKind::AbstractInterface,
                    Kind::LocalInterface => TCKind::LocalInterface,
                    _ => TCKind::Objref,
                };
                TypeCode::interface(kind, id, name).map_err(err)?
            }
            Body::Value {
                is_abstract,
                custom,
                truncatable,
                base,
                ..
            } => {
                let modifier = if *custom {
                    1
                } else if *is_abstract {
                    2
                } else if *truncatable {
                    3
                } else {
                    0
                };
                let base = match base {
                    Some(b) => Some(self.type_tc(&Type::Ref(b.clone()), stack)?),
                    None => None,
                };
                let mut ms = Vec::new();
                for &c in &def.contents {
                    if let Body::ValueMember { ty, public } = &self.defs[c].body {
                        ms.push((
                            self.defs[c].name.clone(),
                            self.type_tc(ty, stack)?,
                            i16::from(*public),
                        ));
                    }
                }
                TypeCode::value_tc(TCKind::Value, id, name, modifier, base.as_ref(), &ms)
                    .map_err(err)?
            }
            _ => return Err("not a type".to_owned()),
        })
    }

    // --- values -------------------------------------------------------------

    /// The value of the constant `d` as an Any of its declared type.
    pub(crate) fn constant_value(&self, d: DefId) -> Result<Any, String> {
        let Body::Constant { ty, value } = &self.defs[d].body else {
            return Err("not a constant".to_owned());
        };
        let tc = self.tc_of(ty);
        let v = json_value(&tc, value)?;
        Ok(Any::new(tc, v))
    }

    /// The labels of the union `d`, one entry for each label, with the
    /// default member's label as the octet 0.
    pub(crate) fn union_labels(&self, d: DefId) -> Vec<(usize, Any)> {
        let Body::Union {
            discriminator,
            members,
        } = &self.defs[d].body
        else {
            return Vec::new();
        };
        let disc = self.tc_of(discriminator);
        let mut out = Vec::new();
        for (i, m) in members.iter().enumerate() {
            for l in &m.labels {
                let v = label_value(&disc, l).expect("labels are checked at load");
                out.push((i, Any::new(disc.clone(), v)));
            }
            if m.default {
                out.push((i, Any::new(Primitive::Octet.type_code(), Value::Octet(0))));
            }
        }
        out
    }

    /// The interfaces `d` inherits from, directly or not, each once, in
    /// depth-first order (for a valuetype: its base and abstract bases).
    pub(crate) fn ancestors(&self, d: DefId) -> Vec<DefId> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        self.collect_ancestors(d, &mut seen, &mut out);
        out
    }

    fn collect_ancestors(&self, d: DefId, seen: &mut HashSet<DefId>, out: &mut Vec<DefId>) {
        for b in self.direct_bases(d) {
            if seen.insert(b) {
                out.push(b);
                self.collect_ancestors(b, seen, out);
            }
        }
    }

    /// The definitions `d` inherits from directly.
    pub(crate) fn direct_bases(&self, d: DefId) -> Vec<DefId> {
        match &self.defs[d].body {
            Body::Interface { bases } => bases.iter().filter_map(|b| self.find(b)).collect(),
            Body::Value {
                base,
                abstract_bases,
                ..
            } => base
                .iter()
                .chain(abstract_bases)
                .filter_map(|b| self.find(b))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn new_builder() -> Loader {
        Loader::default()
    }
}

/// Builds a [`Model`] from several data files.
///
/// Definitions with the same repository id and the same content are kept
/// once; the same repository id with different content is a
/// [`LoadError::Conflict`] that names both files. Modules, which IDL may
/// reopen, are merged.
#[derive(Debug, Default)]
pub struct ModelBuilder {
    loader: Loader,
}

impl ModelBuilder {
    /// An empty builder.
    pub fn new() -> ModelBuilder {
        ModelBuilder {
            loader: Model::new_builder(),
        }
    }

    /// Adds the data file `path`.
    pub fn add_file(&mut self, path: impl AsRef<Path>) -> Result<&mut ModelBuilder, LoadError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|error| LoadError::Io {
            path: path.to_owned(),
            error,
        })?;
        self.add_json(&path.display().to_string(), &text)
    }

    /// Adds a data file given as text; `source` names it in errors.
    pub fn add_json(&mut self, source: &str, text: &str) -> Result<&mut ModelBuilder, LoadError> {
        self.loader.add(source, text)?;
        Ok(self)
    }

    /// Checks the definitions (every reference resolves, values fit their
    /// types) and builds the model.
    pub fn build(self) -> Result<Model, LoadError> {
        self.loader.finish()
    }
}

/// The value of a union label `v` for the discriminator type `disc`.
pub(crate) fn label_value(disc: &TypeCode, v: &serde_json::Value) -> Result<Value, String> {
    json_value(disc, v)
}

/// A constant value or a label of the data file as a value of type `tc`.
pub(crate) fn json_value(tc: &TypeCode, v: &serde_json::Value) -> Result<Value, String> {
    use serde_json::Value as J;
    let tc = tc.unaliased();
    let bad = || format!("{v} is not a value of type {:?}", tc.kind());
    let int = |v: &J| -> Result<i128, String> {
        match v {
            J::Number(n) => n
                .as_i64()
                .map(i128::from)
                .or_else(|| n.as_u64().map(i128::from))
                .ok_or_else(bad),
            J::String(s) => s.parse::<i128>().map_err(|_| bad()),
            _ => Err(bad()),
        }
    };
    let float = |v: &J| -> Result<f64, String> {
        match v {
            J::Number(n) => n.as_f64().ok_or_else(bad),
            J::String(s) => match s.as_str() {
                "NaN" => Ok(f64::NAN),
                "Infinity" => Ok(f64::INFINITY),
                "-Infinity" => Ok(f64::NEG_INFINITY),
                _ => Err(bad()),
            },
            _ => Err(bad()),
        }
    };
    let text = |v: &J| -> Result<String, String> { v.as_str().map(str::to_owned).ok_or_else(bad) };
    let one_char = |v: &J| -> Result<char, String> {
        let s = text(v)?;
        let mut cs = s.chars();
        match (cs.next(), cs.next()) {
            (Some(c), None) => Ok(c),
            _ => Err(bad()),
        }
    };
    Ok(match tc.kind() {
        TCKind::Short => Value::Short(i16::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::Long => Value::Long(i32::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::UShort => Value::UShort(u16::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::ULong => Value::ULong(u32::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::LongLong => Value::LongLong(i64::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::ULongLong => Value::ULongLong(u64::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::Octet => Value::Octet(u8::try_from(int(v)?).map_err(|_| bad())?),
        TCKind::Float => Value::Float(float(v)? as f32),
        TCKind::Double => Value::Double(float(v)?),
        TCKind::LongDouble => Value::LongDouble(float(v)?.into()),
        TCKind::Boolean => Value::Bool(v.as_bool().ok_or_else(bad)?),
        TCKind::Char => {
            let c = one_char(v)?;
            if u32::from(c) > 0xff {
                return Err(bad());
            }
            Value::Char(c)
        }
        TCKind::WChar => {
            let c = one_char(v)?;
            let mut units = [0u16; 2];
            match c.encode_utf16(&mut units) {
                [u] => Value::WChar(*u),
                _ => return Err(bad()),
            }
        }
        TCKind::String | TCKind::WString => {
            let s = text(v)?;
            let bound = tc.length().unwrap_or(0);
            if bound > 0 && s.chars().count() > bound as usize {
                return Err(bad());
            }
            Value::String(s)
        }
        TCKind::Enum => {
            let name = text(v)?;
            let count = tc.member_count().unwrap_or(0);
            let i = (0..count)
                .find(|&i| tc.member_name(i).ok() == Some(name.as_str()))
                .ok_or_else(bad)?;
            Value::Enum(i)
        }
        TCKind::Fixed => {
            let digits = tc.fixed_digits().map_err(|_| bad())?;
            let scale = tc.fixed_scale().map_err(|_| bad())?;
            fixed_value(&text(v)?, digits, scale).ok_or_else(bad)?
        }
        _ => return Err(bad()),
    })
}

/// A decimal text (`"-12.50"`) as a `fixed<digits, scale>` value: the
/// digits padded or checked to the type's.
fn fixed_value(s: &str, digits: u16, scale: i16) -> Option<Value> {
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    if !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let scale = usize::try_from(scale).ok()?;
    let digits = usize::from(digits);
    let frac = frac.trim_end_matches('0');
    if frac.len() > scale || scale > digits {
        return None;
    }
    let int = int.trim_start_matches('0');
    if int.len() > digits - scale {
        return None;
    }
    let mut out = vec![0u8; digits - scale - int.len()];
    out.extend(int.bytes().map(|b| b - b'0'));
    out.extend(frac.bytes().map(|b| b - b'0'));
    out.resize(digits, 0);
    Some(Value::Fixed {
        digits: out,
        negative,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_types_round_trip() {
        let t = Type::Sequence(
            4,
            Box::new(Type::Array(
                3,
                Box::new(Type::Ref("IDL:a,b>c:1.0".to_owned())),
            )),
        );
        for t in [
            t,
            Type::Primitive(Primitive::TypeCode),
            Type::String(8),
            Type::WString(4),
            Type::Fixed(9, -2),
            Type::Sequence(0, Box::new(Type::Primitive(Primitive::Long))),
        ] {
            assert_eq!(Type::parse_canonical(&t.canonical()), Some(t));
        }
        assert_eq!(Type::parse_canonical("long>"), None);
        assert_eq!(Type::parse_canonical("@99:IDL:x"), None);
    }

    #[test]
    fn fixed_values() {
        let v = fixed_value("12.50", 4, 2).unwrap();
        let Value::Fixed { digits, negative } = v else {
            panic!()
        };
        assert_eq!(digits, [1, 2, 5, 0]);
        assert!(!negative);
        let Value::Fixed { digits, negative } = fixed_value("-3.1", 5, 2).unwrap() else {
            panic!()
        };
        assert_eq!(digits, [0, 0, 3, 1, 0]);
        assert!(negative);
        assert!(fixed_value("123.4", 4, 2).is_none());
        assert!(fixed_value("1.234", 4, 2).is_none());
    }
}
