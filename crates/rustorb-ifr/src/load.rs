//! Reading IFR data files (format version 1 of docs/interface-repository.md,
//! written by `rustorb-idl -bifr`) into a [`Model`], and merging several.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::PathBuf;

use serde_json::Value as J;

use crate::model::{
    Body, Def, DefId, Initializer, Kind, Member, Model, Param, ParamMode, Primitive, Type,
    UnionMember,
};

/// The format version this crate reads (`"rustorb_ifr": 1`).
pub const FORMAT_VERSION: u64 = 1;

/// Where a definition was read from: the data file and the IDL file the
/// data file names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// The data file (`*.ifr.json`).
    pub data_file: String,
    /// The IDL file of the definition, when the data file names it.
    pub idl_file: Option<String>,
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.idl_file {
            Some(idl) => write!(f, "{} (from {idl})", self.data_file),
            None => f.write_str(&self.data_file),
        }
    }
}

/// Why data files could not be loaded.
#[derive(Debug)]
#[non_exhaustive]
pub enum LoadError {
    /// A file could not be read.
    Io {
        /// The file.
        path: PathBuf,
        /// The error.
        error: io::Error,
    },
    /// A file is not JSON.
    Json {
        /// The data file.
        source: String,
        /// The error.
        error: serde_json::Error,
    },
    /// A file has another format version than [`FORMAT_VERSION`], or none.
    UnknownVersion {
        /// The data file.
        source: String,
        /// The version found, as written.
        version: String,
    },
    /// A file does not follow the format, or its definitions are not
    /// consistent (a reference to a missing definition, a value that does
    /// not fit its type...).
    Invalid {
        /// The data file.
        source: String,
        /// What is wrong.
        message: String,
    },
    /// Two definitions with the same repository id (or the same name in
    /// one scope) differ.
    Conflict {
        /// The repository id, or the scoped name for a clash of names.
        id: String,
        /// The definition read first.
        first: Origin,
        /// The other one.
        second: Origin,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io { path, error } => write!(f, "cannot read {}: {error}", path.display()),
            LoadError::Json { source, error } => write!(f, "{source}: not JSON: {error}"),
            LoadError::UnknownVersion { source, version } => write!(
                f,
                "{source}: format version {version} is not supported (this IFR reads {FORMAT_VERSION})"
            ),
            LoadError::Invalid { source, message } => write!(f, "{source}: {message}"),
            LoadError::Conflict { id, first, second } => {
                write!(f, "{id} is defined differently in {first} and in {second}")
            }
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LoadError::Io { error, .. } => Some(error),
            LoadError::Json { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// Collects the definitions of several data files.
#[derive(Debug, Default)]
pub(crate) struct Loader {
    defs: Vec<Def>,
    roots: Vec<DefId>,
    by_id: HashMap<String, DefId>,
    /// The JSON of each definition other than a module, without `file`:
    /// what "the same content" compares.
    canon: HashMap<DefId, J>,
}

struct Ctx<'a> {
    source: &'a str,
}

impl Ctx<'_> {
    fn invalid(&self, message: impl Into<String>) -> LoadError {
        LoadError::Invalid {
            source: self.source.to_owned(),
            message: message.into(),
        }
    }

    fn obj<'j>(&self, j: &'j J, what: &str) -> Result<&'j serde_json::Map<String, J>, LoadError> {
        j.as_object()
            .ok_or_else(|| self.invalid(format!("{what} is not an object")))
    }

    fn field<'j>(
        &self,
        o: &'j serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<&'j J, LoadError> {
        o.get(key)
            .ok_or_else(|| self.invalid(format!("{what} has no \"{key}\"")))
    }

    fn string(
        &self,
        o: &serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<String, LoadError> {
        self.field(o, key, what)?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| self.invalid(format!("\"{key}\" of {what} is not a string")))
    }

    fn boolean(
        &self,
        o: &serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<bool, LoadError> {
        self.field(o, key, what)?
            .as_bool()
            .ok_or_else(|| self.invalid(format!("\"{key}\" of {what} is not true or false")))
    }

    fn array<'j>(
        &self,
        o: &'j serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<&'j [J], LoadError> {
        self.field(o, key, what)?
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| self.invalid(format!("\"{key}\" of {what} is not an array")))
    }

    /// An array that may be left out (empty).
    fn opt_array<'j>(
        &self,
        o: &'j serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<&'j [J], LoadError> {
        if o.contains_key(key) {
            self.array(o, key, what)
        } else {
            Ok(&[])
        }
    }

    fn strings(
        &self,
        o: &serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<Vec<String>, LoadError> {
        self.array(o, key, what)?
            .iter()
            .map(|v| {
                v.as_str().map(str::to_owned).ok_or_else(|| {
                    self.invalid(format!(
                        "\"{key}\" of {what} has an item that is not a string"
                    ))
                })
            })
            .collect()
    }

    fn number<T: TryFrom<i64>>(
        &self,
        o: &serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<T, LoadError> {
        self.field(o, key, what)?
            .as_i64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| self.invalid(format!("\"{key}\" of {what} is not a number in range")))
    }

    fn ty(&self, j: &J, what: &str) -> Result<Type, LoadError> {
        let o = self.obj(j, &format!("the type of {what}"))?;
        if let Some(id) = o.get("ref") {
            return id
                .as_str()
                .map(|id| Type::Ref(id.to_owned()))
                .ok_or_else(|| {
                    self.invalid(format!("\"ref\" of the type of {what} is not a string"))
                });
        }
        let kind = self.string(o, "kind", &format!("the type of {what}"))?;
        let elem = |key| -> Result<Box<Type>, LoadError> {
            Ok(Box::new(self.ty(self.field(o, key, what)?, what)?))
        };
        Ok(match kind.as_str() {
            "string" | "wstring" => {
                let bound: u32 = if o.contains_key("bound") {
                    self.number(o, "bound", what)?
                } else {
                    0
                };
                match (kind.as_str(), bound) {
                    ("string", 0) => Type::Primitive(Primitive::String),
                    ("string", b) => Type::String(b),
                    (_, 0) => Type::Primitive(Primitive::WString),
                    (_, b) => Type::WString(b),
                }
            }
            "sequence" => Type::Sequence(self.number(o, "bound", what)?, elem("element")?),
            "array" => Type::Array(self.number(o, "length", what)?, elem("element")?),
            "fixed" => Type::Fixed(
                self.number(o, "digits", what)?,
                self.number(o, "scale", what)?,
            ),
            k => Type::Primitive(Primitive::from_name(k).ok_or_else(|| {
                self.invalid(format!("the type of {what} has the unknown kind \"{k}\""))
            })?),
        })
    }

    fn members(
        &self,
        o: &serde_json::Map<String, J>,
        key: &str,
        what: &str,
    ) -> Result<Vec<Member>, LoadError> {
        self.array(o, key, what)?
            .iter()
            .map(|m| {
                let mo = self.obj(m, &format!("a member of {what}"))?;
                let name = self.string(mo, "name", &format!("a member of {what}"))?;
                let w = format!("{what}::{name}");
                Ok(Member {
                    ty: self.ty(self.field(mo, "type", &w)?, &w)?,
                    name,
                })
            })
            .collect()
    }
}

/// `j` without the key `file` anywhere in it.
fn without_file(j: &J) -> J {
    match j {
        J::Object(o) => J::Object(
            o.iter()
                .filter(|(k, _)| *k != "file")
                .map(|(k, v)| (k.clone(), without_file(v)))
                .collect(),
        ),
        J::Array(a) => J::Array(a.iter().map(without_file).collect()),
        v => v.clone(),
    }
}

impl Loader {
    /// Adds the definitions of one data file.
    pub(crate) fn add(&mut self, source: &str, text: &str) -> Result<(), LoadError> {
        let cx = Ctx { source };
        let j: J = serde_json::from_str(text).map_err(|error| LoadError::Json {
            source: source.to_owned(),
            error,
        })?;
        let o = cx.obj(&j, "the file")?;
        match o.get("rustorb_ifr") {
            Some(v) if v.as_u64() == Some(FORMAT_VERSION) => {}
            v => {
                return Err(LoadError::UnknownVersion {
                    source: source.to_owned(),
                    version: v.map_or_else(|| "(none)".to_owned(), J::to_string),
                });
            }
        }
        for d in cx.array(o, "definitions", "the file")? {
            self.insert(&cx, d, None, None)?;
        }
        Ok(())
    }

    fn children(&self, parent: Option<DefId>) -> &[DefId] {
        match parent {
            Some(p) => &self.defs[p].contents,
            None => &self.roots,
        }
    }

    fn scoped(&self, parent: Option<DefId>, name: &str) -> String {
        match parent {
            Some(p) => format!("{}::{name}", self.scope_name(p)),
            None => format!("::{name}"),
        }
    }

    fn scope_name(&self, d: DefId) -> String {
        self.scoped(self.defs[d].parent, &self.defs[d].name)
    }

    fn origin(&self, d: DefId) -> Origin {
        Origin {
            data_file: self.defs[d].source.clone(),
            idl_file: self.defs[d].file.clone(),
        }
    }

    /// Checks that no other definition in `parent` has the name `name`
    /// (IDL names differ in more than case).
    fn check_name(
        &self,
        cx: &Ctx<'_>,
        parent: Option<DefId>,
        name: &str,
        file: &Option<String>,
    ) -> Result<(), LoadError> {
        let lower = name.to_ascii_lowercase();
        if let Some(&other) = self
            .children(parent)
            .iter()
            .find(|&&c| self.defs[c].name.to_ascii_lowercase() == lower)
        {
            return Err(LoadError::Conflict {
                id: self.scoped(parent, name),
                first: self.origin(other),
                second: Origin {
                    data_file: cx.source.to_owned(),
                    idl_file: file.clone(),
                },
            });
        }
        Ok(())
    }

    fn insert(
        &mut self,
        cx: &Ctx<'_>,
        j: &J,
        parent: Option<DefId>,
        inherited_file: Option<&str>,
    ) -> Result<(), LoadError> {
        let o = cx.obj(j, "a definition")?;
        let kind_name = cx.string(o, "kind", "a definition")?;
        let kind = Kind::from_name(&kind_name)
            .ok_or_else(|| cx.invalid(format!("unknown kind of definition \"{kind_name}\"")))?;
        let id = cx.string(o, "id", "a definition")?;
        let what = format!("{id} ({kind})");
        let name = cx.string(o, "name", &what)?;
        let version = cx.string(o, "version", &what)?;
        let file = match o.get("file") {
            Some(f) => Some(
                f.as_str()
                    .ok_or_else(|| cx.invalid(format!("\"file\" of {what} is not a string")))?
                    .to_owned(),
            ),
            None => inherited_file.map(str::to_owned),
        };
        let parent_kind = parent.map(|p| self.defs[p].kind);
        if !allowed_in(kind, parent_kind) {
            return Err(cx.invalid(format!(
                "{what} cannot be defined in {}",
                parent_kind.map_or("the file".to_owned(), |k| format!("a {k}"))
            )));
        }

        if kind == Kind::Module {
            let d = match self.by_id.get(&id) {
                Some(&d) if self.defs[d].kind == Kind::Module && self.defs[d].parent == parent => d,
                Some(&d) => {
                    return Err(LoadError::Conflict {
                        id,
                        first: self.origin(d),
                        second: Origin {
                            data_file: cx.source.to_owned(),
                            idl_file: file,
                        },
                    });
                }
                None => {
                    self.check_name(cx, parent, &name, &file)?;
                    self.push(Def {
                        kind,
                        name,
                        id,
                        version,
                        file: None,
                        source: cx.source.to_owned(),
                        parent,
                        contents: Vec::new(),
                        body: Body::Module,
                        absolute_name: String::new(),
                        tc: None,
                    })
                }
            };
            for c in cx.array(o, "contents", &what)? {
                self.insert(cx, c, Some(d), None)?;
            }
            return Ok(());
        }

        let canon = without_file(j);
        if let Some(&d) = self.by_id.get(&id) {
            if self.defs[d].parent == parent && self.canon.get(&d) == Some(&canon) {
                return Ok(());
            }
            return Err(LoadError::Conflict {
                id,
                first: self.origin(d),
                second: Origin {
                    data_file: cx.source.to_owned(),
                    idl_file: file,
                },
            });
        }
        self.check_name(cx, parent, &name, &file)?;
        let body = parse_body(cx, kind, o, &what)?;
        let d = self.push(Def {
            kind,
            name,
            id,
            version,
            file: file.clone(),
            source: cx.source.to_owned(),
            parent,
            contents: Vec::new(),
            body,
            absolute_name: String::new(),
            tc: None,
        });
        self.canon.insert(d, canon);
        let contents = if kind.is_container()
            && kind != Kind::Struct
            && kind != Kind::Union
            && kind != Kind::Exception
        {
            cx.array(o, "contents", &what)?
        } else {
            cx.opt_array(o, "contents", &what)?
        };
        for c in contents {
            self.insert(cx, c, Some(d), file.as_deref())?;
        }
        Ok(())
    }

    fn push(&mut self, def: Def) -> DefId {
        let d = self.defs.len();
        self.by_id.insert(def.id.clone(), d);
        match def.parent {
            Some(p) => self.defs[p].contents.push(d),
            None => self.roots.push(d),
        }
        self.defs.push(def);
        d
    }

    /// Checks the references and values and builds the model.
    pub(crate) fn finish(mut self) -> Result<Model, LoadError> {
        for d in 0..self.defs.len() {
            self.defs[d].absolute_name = self.scope_name(d);
        }
        let mut model = Model {
            defs: self.defs,
            roots: self.roots,
            by_id: self.by_id,
        };
        for d in 0..model.defs.len() {
            check_refs(&model, d)?;
        }
        model
            .build_type_codes()
            .map_err(|message| LoadError::Invalid {
                source: "(the definitions)".to_owned(),
                message,
            })?;
        for d in 0..model.defs.len() {
            if model.defs[d].kind == Kind::Constant {
                model
                    .constant_value(d)
                    .map_err(|message| invalid_def(&model, d, message))?;
            }
        }
        Ok(model)
    }
}

fn invalid_def(model: &Model, d: DefId, message: String) -> LoadError {
    let def = &model.defs[d];
    LoadError::Invalid {
        source: def.source.clone(),
        message: format!("{} ({}): {message}", def.id, def.kind),
    }
}

/// Whether a definition of kind `kind` may be in one of kind `parent`
/// (`None`: outside any module).
fn allowed_in(kind: Kind, parent: Option<Kind>) -> bool {
    match parent {
        None | Some(Kind::Module) => {
            !matches!(kind, Kind::Operation | Kind::Attribute | Kind::ValueMember)
        }
        Some(Kind::Struct | Kind::Union | Kind::Exception) => {
            matches!(kind, Kind::Struct | Kind::Union | Kind::Enum)
        }
        Some(Kind::Interface | Kind::AbstractInterface | Kind::LocalInterface) => matches!(
            kind,
            Kind::Constant
                | Kind::Struct
                | Kind::Union
                | Kind::Enum
                | Kind::Alias
                | Kind::Exception
                | Kind::Native
                | Kind::Operation
                | Kind::Attribute
        ),
        Some(Kind::Value) => matches!(
            kind,
            Kind::Constant
                | Kind::Struct
                | Kind::Union
                | Kind::Enum
                | Kind::Alias
                | Kind::Exception
                | Kind::Native
                | Kind::Operation
                | Kind::Attribute
                | Kind::ValueMember
        ),
        Some(_) => false,
    }
}

fn parse_body(
    cx: &Ctx<'_>,
    kind: Kind,
    o: &serde_json::Map<String, J>,
    what: &str,
) -> Result<Body, LoadError> {
    let ids = |key| cx.strings(o, key, what);
    Ok(match kind {
        Kind::Module => Body::Module,
        Kind::Constant => Body::Constant {
            ty: cx.ty(cx.field(o, "type", what)?, what)?,
            value: cx.field(o, "value", what)?.clone(),
        },
        Kind::Struct => Body::Struct {
            members: cx.members(o, "members", what)?,
        },
        Kind::Exception => Body::Exception {
            members: cx.members(o, "members", what)?,
        },
        Kind::Union => {
            let mut members = Vec::new();
            let mut defaults = 0;
            for m in cx.array(o, "members", what)? {
                let mo = cx.obj(m, &format!("a member of {what}"))?;
                let name = cx.string(mo, "name", &format!("a member of {what}"))?;
                let w = format!("{what}::{name}");
                let default = mo.get("default").and_then(J::as_bool).unwrap_or(false);
                defaults += usize::from(default);
                members.push(UnionMember {
                    ty: cx.ty(cx.field(mo, "type", &w)?, &w)?,
                    labels: cx.array(mo, "labels", &w)?.to_vec(),
                    default,
                    name,
                });
            }
            if defaults > 1 {
                return Err(cx.invalid(format!("{what} has more than one default member")));
            }
            Body::Union {
                discriminator: cx.ty(cx.field(o, "discriminator", what)?, what)?,
                members,
            }
        }
        Kind::Enum => Body::Enum {
            members: ids("members")?,
        },
        Kind::Alias => Body::Alias {
            ty: cx.ty(cx.field(o, "type", what)?, what)?,
        },
        Kind::Native => Body::Native,
        Kind::Interface | Kind::AbstractInterface | Kind::LocalInterface => Body::Interface {
            bases: ids("bases")?,
        },
        Kind::Operation => {
            let mode = cx.string(o, "mode", what)?;
            let oneway = match mode.as_str() {
                "normal" => false,
                "oneway" => true,
                m => return Err(cx.invalid(format!("{what} has the unknown mode \"{m}\""))),
            };
            let mut params = Vec::new();
            for p in cx.array(o, "params", what)? {
                let po = cx.obj(p, &format!("a parameter of {what}"))?;
                let name = cx.string(po, "name", &format!("a parameter of {what}"))?;
                let w = format!("{what}, parameter {name}");
                let mode = match cx.string(po, "mode", &w)?.as_str() {
                    "in" => ParamMode::In,
                    "out" => ParamMode::Out,
                    "inout" => ParamMode::InOut,
                    m => return Err(cx.invalid(format!("{w} has the unknown mode \"{m}\""))),
                };
                params.push(Param {
                    ty: cx.ty(cx.field(po, "type", &w)?, &w)?,
                    name,
                    mode,
                });
            }
            Body::Operation {
                result: cx.ty(cx.field(o, "result", what)?, what)?,
                oneway,
                params,
                exceptions: ids("exceptions")?,
                contexts: ids("contexts")?,
            }
        }
        Kind::Attribute => {
            let readonly = match cx.string(o, "mode", what)?.as_str() {
                "normal" => false,
                "readonly" => true,
                m => return Err(cx.invalid(format!("{what} has the unknown mode \"{m}\""))),
            };
            Body::Attribute {
                ty: cx.ty(cx.field(o, "type", what)?, what)?,
                readonly,
                get_exceptions: ids("get_exceptions")?,
                put_exceptions: ids("put_exceptions")?,
            }
        }
        Kind::Value => {
            let base = match cx.field(o, "base", what)? {
                J::Null => None,
                J::String(s) => Some(s.clone()),
                _ => return Err(cx.invalid(format!("\"base\" of {what} is not a string or null"))),
            };
            let mut initializers = Vec::new();
            for i in cx.array(o, "initializers", what)? {
                let io = cx.obj(i, &format!("an initializer of {what}"))?;
                let name = cx.string(io, "name", &format!("an initializer of {what}"))?;
                let w = format!("{what}, initializer {name}");
                initializers.push(Initializer {
                    params: cx.members(io, "params", &w)?,
                    exceptions: cx.strings(io, "exceptions", &w)?,
                    name,
                });
            }
            Body::Value {
                is_abstract: cx.boolean(o, "abstract", what)?,
                custom: cx.boolean(o, "custom", what)?,
                truncatable: cx.boolean(o, "truncatable", what)?,
                base,
                abstract_bases: ids("abstract_bases")?,
                supports: ids("supports")?,
                initializers,
            }
        }
        Kind::ValueMember => {
            let public = match cx.string(o, "access", what)?.as_str() {
                "public" => true,
                "private" => false,
                a => return Err(cx.invalid(format!("{what} has the unknown access \"{a}\""))),
            };
            Body::ValueMember {
                ty: cx.ty(cx.field(o, "type", what)?, what)?,
                public,
            }
        }
        Kind::ValueBox => Body::ValueBox {
            ty: cx.ty(cx.field(o, "type", what)?, what)?,
        },
    })
}

/// Checks that every reference of `d` names a definition of a fitting
/// kind.
fn check_refs(model: &Model, d: DefId) -> Result<(), LoadError> {
    let check = |id: &str, ok: &dyn Fn(Kind) -> bool, role: &str| -> Result<(), LoadError> {
        match model.kind_of(id) {
            Some(k) if ok(k) => Ok(()),
            Some(k) => Err(invalid_def(model, d, format!("{role} {id} is a {k}"))),
            None => Err(invalid_def(model, d, format!("{role} {id} is not defined"))),
        }
    };
    let check_type = |ty: &Type| -> Result<(), LoadError> {
        let mut t = ty;
        loop {
            match t {
                Type::Ref(id) => return check(id, &Kind::is_type, "the type"),
                Type::Sequence(_, e) | Type::Array(_, e) => t = e,
                _ => return Ok(()),
            }
        }
    };
    let exceptions = |ids: &[String]| -> Result<(), LoadError> {
        for id in ids {
            check(id, &|k| k == Kind::Exception, "the exception")?;
        }
        Ok(())
    };
    match &model.defs[d].body {
        Body::Module | Body::Enum { .. } | Body::Native => {}
        Body::Constant { ty, .. }
        | Body::Alias { ty }
        | Body::ValueMember { ty, .. }
        | Body::ValueBox { ty } => check_type(ty)?,
        Body::Struct { members } | Body::Exception { members } => {
            for m in members {
                check_type(&m.ty)?;
            }
        }
        Body::Union {
            discriminator,
            members,
        } => {
            check_type(discriminator)?;
            for m in members {
                check_type(&m.ty)?;
            }
        }
        Body::Interface { bases } => {
            for b in bases {
                check(b, &Kind::is_interface, "the base interface")?;
            }
        }
        Body::Operation {
            result,
            params,
            exceptions: ex,
            ..
        } => {
            check_type(result)?;
            for p in params {
                check_type(&p.ty)?;
            }
            exceptions(ex)?;
        }
        Body::Attribute {
            ty,
            get_exceptions,
            put_exceptions,
            ..
        } => {
            check_type(ty)?;
            exceptions(get_exceptions)?;
            exceptions(put_exceptions)?;
        }
        Body::Value {
            base,
            abstract_bases,
            supports,
            initializers,
            ..
        } => {
            for b in base.iter().chain(abstract_bases) {
                check(b, &|k| k == Kind::Value, "the base value")?;
            }
            for s in supports {
                check(s, &Kind::is_interface, "the supported interface")?;
            }
            for i in initializers {
                for p in &i.params {
                    check_type(&p.ty)?;
                }
                exceptions(&i.exceptions)?;
            }
        }
    }
    Ok(())
}
