//! The Interface Repository served by an ORB: every definition of a
//! [`Model`] from one POA with a ServantLocator.

use std::fmt;
use std::sync::{Arc, Weak};

use rustorb_core::{
    Any, CompletionStatus, Cookie, IdAssignment, Lifespan, ObjectRef, Orb, Poa, PoaError, Policy,
    RequestProcessing, Servant, ServantLocator, ServantManager, ServantManagerError,
    ServantRetention, SystemException, SystemExceptionKind, TypeCode,
};

use crate::idl::corba::{
    self as ir, AttributeMode, DefinitionKind as DK, OperationMode, ParameterMode, PrimitiveKind,
};
use crate::model::{
    Body, DefId, Kind, Model, OBJECT_ID, ParamMode, Primitive, Type, VALUE_BASE_ID,
};

/// The object key of the Repository, as in
/// `corbaloc::host:port/InterfaceRepository`, and its ObjectId in the POA.
pub const REPOSITORY_KEY: &str = "InterfaceRepository";

/// The POA of the definitions.
const POA_NAME: &str = "rustorb-ifr";

/// Why an [`InterfaceRepository`] could not start.
#[derive(Debug)]
pub enum StartError {
    /// The POA could not be created.
    Poa(PoaError),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::Poa(e) => write!(f, "cannot create the POA: {e}"),
        }
    }
}

impl std::error::Error for StartError {}

impl From<PoaError> for StartError {
    fn from(e: PoaError) -> Self {
        StartError::Poa(e)
    }
}

impl From<SystemException> for StartError {
    fn from(e: SystemException) -> Self {
        StartError::Poa(PoaError::System(e))
    }
}

/// A read-only Interface Repository served by an ORB, with the
/// definitions of a [`Model`].
///
/// The Repository answers to the object key `InterfaceRepository`
/// (`corbaloc::host:port/InterfaceRepository`). Every definition is an
/// object of one PERSISTENT POA whose ObjectIds name the definition (its
/// kind and repository id), so references stay valid across a restart with
/// the same data and port. Interfaces, attributes and valuetypes are
/// served as `ExtInterfaceDef` (or the abstract and local ones),
/// `ExtAttributeDef` and `ExtValueDef`.
///
/// The operations that would change the repository (`create_*`, setting
/// attributes, `move`, `destroy`) raise `NO_IMPLEMENT`.
///
/// ```no_run
/// use rustorb_core::Orb;
/// use rustorb_ifr::{InterfaceRepository, Model};
///
/// let mut args = vec!["-ORBendPoint".to_owned(), "giop:tcp::12809".to_owned()];
/// let orb = Orb::init(&mut args)?;
/// let model = Model::load(["BasicDataType.ifr.json"])?;
/// let ifr = InterfaceRepository::start(&orb, model)?;
/// println!("{}", orb.object_to_string(Some(ifr.repository().object()))?);
/// orb.run();
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct InterfaceRepository {
    ifr: Arc<Ifr>,
}

impl InterfaceRepository {
    /// Serves `model` on `orb`. Creates the POA under the RootPOA
    /// (starting the server side of the ORB) and activates its manager;
    /// the ORB serves the requests from then on, whether or not a thread
    /// runs [`Orb::run`].
    pub fn start(orb: &Orb, model: Model) -> Result<InterfaceRepository, StartError> {
        let root = orb.root_poa()?;
        let manager = root.the_poa_manager();
        let poa = root.create_poa(
            POA_NAME,
            Some(&manager),
            &[
                Policy::Lifespan(Lifespan::Persistent),
                Policy::IdAssignment(IdAssignment::User),
                Policy::ServantRetention(ServantRetention::NonRetain),
                Policy::RequestProcessing(RequestProcessing::UseServantManager),
            ],
        )?;
        let repo_ref =
            poa.create_reference_with_id(REPOSITORY_KEY.as_bytes(), ir::Repository::REPOSITORY_ID)?;
        let repository = orb.register_object_key(REPOSITORY_KEY, &repo_ref)?;
        let ifr = Arc::new(Ifr {
            model,
            poa: poa.clone(),
            repository,
        });
        poa.set_servant_manager(ServantManager::Locator(Arc::new(Locator {
            ifr: Arc::downgrade(&ifr),
        })))?;
        manager.activate()?;
        Ok(InterfaceRepository { ifr })
    }

    /// The Repository, with the object key `InterfaceRepository`.
    pub fn repository(&self) -> ir::Repository {
        ir::Repository::unchecked_narrow(self.ifr.repository.clone())
    }

    /// The definitions served.
    pub fn model(&self) -> &Model {
        &self.ifr.model
    }
}

struct Ifr {
    model: Model,
    poa: Poa,
    /// The Repository, with the key `InterfaceRepository`.
    repository: ObjectRef,
}

/// What an ObjectId names.
#[derive(Debug, Clone)]
enum Target {
    Repository,
    Def(DefId),
    /// A type without a name, a basic type included.
    Anon(Type),
}

impl fmt::Debug for Ifr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InterfaceRepository")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

const DEF_PREFIX: &str = "def:";
const TYPE_PREFIX: &str = "type:";

fn no_implement() -> SystemException {
    SystemException::new(SystemExceptionKind::NO_IMPLEMENT, 0, CompletionStatus::No)
}

fn no_object() -> SystemException {
    SystemException::new(
        SystemExceptionKind::OBJECT_NOT_EXIST,
        0,
        CompletionStatus::No,
    )
}

fn bad_operation() -> SystemException {
    SystemException::new(SystemExceptionKind::BAD_OPERATION, 0, CompletionStatus::No)
}

fn internal(e: impl fmt::Display) -> SystemException {
    eprintln!("rustorb-ifr: {e}");
    SystemException::new(SystemExceptionKind::INTERNAL, 0, CompletionStatus::No)
}

fn poa_error(e: PoaError) -> SystemException {
    match e {
        PoaError::System(e) => e,
        e => internal(e),
    }
}

impl Ifr {
    /// The ObjectId of a target.
    fn object_id(&self, t: &Target) -> String {
        match t {
            Target::Repository => REPOSITORY_KEY.to_owned(),
            Target::Def(d) => {
                let def = self.model.def(*d);
                format!("{DEF_PREFIX}{}:{}", def.kind, def.id)
            }
            Target::Anon(ty) => format!("{TYPE_PREFIX}{}", ty.canonical()),
        }
    }

    /// The target an ObjectId names, if it is in the model.
    fn target(&self, id: &[u8]) -> Option<Target> {
        let id = std::str::from_utf8(id).ok()?;
        if id == REPOSITORY_KEY {
            return Some(Target::Repository);
        }
        if let Some(rest) = id.strip_prefix(DEF_PREFIX) {
            let (kind, rid) = rest.split_once(':')?;
            let d = self.model.find(rid)?;
            return (self.model.def(d).kind.as_str() == kind).then_some(Target::Def(d));
        }
        let ty = Type::parse_canonical(id.strip_prefix(TYPE_PREFIX)?)?;
        match ty {
            Type::Ref(_) => None,
            ty => self.anon_ok(&ty).then_some(Target::Anon(ty)),
        }
    }

    /// Whether the references in a type without a name are in the model.
    fn anon_ok(&self, ty: &Type) -> bool {
        match ty {
            Type::Ref(id) => self.model.find(id).is_some(),
            Type::Sequence(_, e) | Type::Array(_, e) => self.anon_ok(e),
            _ => true,
        }
    }

    /// The repository id of the interface a target is served as.
    fn interface_of(&self, t: &Target) -> &'static str {
        match t {
            Target::Repository => ir::Repository::REPOSITORY_ID,
            Target::Def(d) => match self.model.def(*d).kind {
                Kind::Module => ir::ModuleDef::REPOSITORY_ID,
                Kind::Constant => ir::ConstantDef::REPOSITORY_ID,
                Kind::Struct => ir::StructDef::REPOSITORY_ID,
                Kind::Exception => ir::ExceptionDef::REPOSITORY_ID,
                Kind::Union => ir::UnionDef::REPOSITORY_ID,
                Kind::Enum => ir::EnumDef::REPOSITORY_ID,
                Kind::Alias => ir::AliasDef::REPOSITORY_ID,
                Kind::Native => ir::NativeDef::REPOSITORY_ID,
                Kind::Interface => ir::ExtInterfaceDef::REPOSITORY_ID,
                Kind::AbstractInterface => ir::ExtAbstractInterfaceDef::REPOSITORY_ID,
                Kind::LocalInterface => ir::ExtLocalInterfaceDef::REPOSITORY_ID,
                Kind::Operation => ir::OperationDef::REPOSITORY_ID,
                Kind::Attribute => ir::ExtAttributeDef::REPOSITORY_ID,
                Kind::Value => ir::ExtValueDef::REPOSITORY_ID,
                Kind::ValueMember => ir::ValueMemberDef::REPOSITORY_ID,
                Kind::ValueBox => ir::ValueBoxDef::REPOSITORY_ID,
            },
            Target::Anon(ty) => match ty {
                Type::Primitive(_) | Type::Ref(_) => ir::PrimitiveDef::REPOSITORY_ID,
                Type::String(_) => ir::StringDef::REPOSITORY_ID,
                Type::WString(_) => ir::WstringDef::REPOSITORY_ID,
                Type::Sequence(..) => ir::SequenceDef::REPOSITORY_ID,
                Type::Array(..) => ir::ArrayDef::REPOSITORY_ID,
                Type::Fixed(..) => ir::FixedDef::REPOSITORY_ID,
            },
        }
    }

    /// The reference to a target.
    fn object(&self, t: &Target) -> Result<ObjectRef, SystemException> {
        if let Target::Repository = t {
            return Ok(self.repository.clone());
        }
        self.poa
            .create_reference_with_id(self.object_id(t).as_bytes(), self.interface_of(t))
            .map_err(poa_error)
    }

    fn def_object(&self, d: DefId) -> Result<ObjectRef, SystemException> {
        self.object(&Target::Def(d))
    }

    /// The `IDLType` object of a type.
    fn type_object(&self, ty: &Type) -> Result<ir::IdlType, SystemException> {
        let t = match ty {
            Type::Ref(id) => Target::Def(self.model.find(id).ok_or_else(no_object)?),
            ty => Target::Anon(ty.clone()),
        };
        Ok(ir::IdlType::unchecked_narrow(self.object(&t)?))
    }

    fn contained(&self, d: DefId) -> Result<Option<ir::Contained>, SystemException> {
        Ok(Some(ir::Contained::unchecked_narrow(self.def_object(d)?)))
    }

    fn refs<T>(
        &self,
        ids: &[String],
        wrap: fn(ObjectRef) -> T,
    ) -> Result<Vec<Option<T>>, SystemException> {
        ids.iter()
            .map(|id| {
                let d = self.model.find(id).ok_or_else(no_object)?;
                Ok(Some(wrap(self.def_object(d)?)))
            })
            .collect()
    }

    // --- descriptions -------------------------------------------------------

    fn exception_description(&self, id: &str) -> Result<ir::ExceptionDescription, SystemException> {
        let d = self.model.find(id).ok_or_else(no_object)?;
        let def = self.model.def(d);
        Ok(ir::ExceptionDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            r#type: def.tc.clone().ok_or_else(bad_operation)?,
        })
    }

    fn exception_descriptions(
        &self,
        ids: &[String],
    ) -> Result<ir::ExcDescriptionSeq, SystemException> {
        ids.iter()
            .map(|id| self.exception_description(id))
            .collect()
    }

    fn struct_members(
        &self,
        members: &[crate::model::Member],
    ) -> Result<ir::StructMemberSeq, SystemException> {
        members
            .iter()
            .map(|m| {
                Ok(ir::StructMember {
                    name: m.name.clone(),
                    r#type: self.model.tc_of(&m.ty),
                    type_def: Some(self.type_object(&m.ty)?),
                })
            })
            .collect()
    }

    fn parameters(&self, d: DefId) -> Result<ir::ParDescriptionSeq, SystemException> {
        let Body::Operation { params, .. } = &self.model.def(d).body else {
            return Err(bad_operation());
        };
        params
            .iter()
            .map(|p| {
                Ok(ir::ParameterDescription {
                    name: p.name.clone(),
                    r#type: self.model.tc_of(&p.ty),
                    type_def: Some(self.type_object(&p.ty)?),
                    mode: match p.mode {
                        ParamMode::In => ParameterMode::ParamIn,
                        ParamMode::Out => ParameterMode::ParamOut,
                        ParamMode::InOut => ParameterMode::ParamInout,
                    },
                })
            })
            .collect()
    }

    fn operation_description(&self, d: DefId) -> Result<ir::OperationDescription, SystemException> {
        let def = self.model.def(d);
        let Body::Operation {
            result,
            oneway,
            exceptions,
            contexts,
            ..
        } = &def.body
        else {
            return Err(bad_operation());
        };
        Ok(ir::OperationDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            result: self.model.tc_of(result),
            mode: if *oneway {
                OperationMode::OpOneway
            } else {
                OperationMode::OpNormal
            },
            contexts: contexts.clone(),
            parameters: self.parameters(d)?,
            exceptions: self.exception_descriptions(exceptions)?,
        })
    }

    #[allow(clippy::type_complexity)]
    fn attribute_parts(
        &self,
        d: DefId,
    ) -> Result<(TypeCode, AttributeMode, &[String], &[String]), SystemException> {
        let Body::Attribute {
            ty,
            readonly,
            get_exceptions,
            put_exceptions,
        } = &self.model.def(d).body
        else {
            return Err(bad_operation());
        };
        let mode = if *readonly {
            AttributeMode::AttrReadonly
        } else {
            AttributeMode::AttrNormal
        };
        Ok((self.model.tc_of(ty), mode, get_exceptions, put_exceptions))
    }

    fn attribute_description(&self, d: DefId) -> Result<ir::AttributeDescription, SystemException> {
        let def = self.model.def(d);
        let (tc, mode, _, _) = self.attribute_parts(d)?;
        Ok(ir::AttributeDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            r#type: tc,
            mode,
        })
    }

    fn ext_attribute_description(
        &self,
        d: DefId,
    ) -> Result<ir::ExtAttributeDescription, SystemException> {
        let def = self.model.def(d);
        let (tc, mode, get, put) = self.attribute_parts(d)?;
        Ok(ir::ExtAttributeDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            r#type: tc,
            mode,
            get_exceptions: self.exception_descriptions(get)?,
            put_exceptions: self.exception_descriptions(put)?,
        })
    }

    fn value_member(&self, d: DefId) -> Result<ir::ValueMember, SystemException> {
        let def = self.model.def(d);
        let Body::ValueMember { ty, public } = &def.body else {
            return Err(bad_operation());
        };
        Ok(ir::ValueMember {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            r#type: self.model.tc_of(ty),
            type_def: Some(self.type_object(ty)?),
            access: if *public {
                ir::PUBLIC_MEMBER
            } else {
                ir::PRIVATE_MEMBER
            },
        })
    }

    /// The definitions of kind `kind` in `d` and, for an interface, in its
    /// bases (the operations and attributes `describe_interface` lists).
    fn with_inherited(&self, d: DefId, kind: Kind) -> Vec<DefId> {
        let mut out: Vec<DefId> = self.own(d, kind);
        if self.model.def(d).kind.is_interface() {
            for b in self.model.ancestors(d) {
                out.extend(self.own(b, kind));
            }
        }
        out
    }

    fn own(&self, d: DefId, kind: Kind) -> Vec<DefId> {
        self.model
            .def(d)
            .contents
            .iter()
            .copied()
            .filter(|&c| self.model.def(c).kind == kind)
            .collect()
    }

    fn base_ids(&self, d: DefId) -> Vec<String> {
        match &self.model.def(d).body {
            Body::Interface { bases } => bases.clone(),
            _ => Vec::new(),
        }
    }

    fn full_interface_description(
        &self,
        d: DefId,
    ) -> Result<ir::interface_def::FullInterfaceDescription, SystemException> {
        let def = self.model.def(d);
        Ok(ir::interface_def::FullInterfaceDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            operations: self
                .with_inherited(d, Kind::Operation)
                .into_iter()
                .map(|o| self.operation_description(o))
                .collect::<Result<_, _>>()?,
            attributes: self
                .with_inherited(d, Kind::Attribute)
                .into_iter()
                .map(|a| self.attribute_description(a))
                .collect::<Result<_, _>>()?,
            base_interfaces: self.base_ids(d),
            r#type: def.tc.clone().ok_or_else(bad_operation)?,
        })
    }

    fn ext_full_interface_description(
        &self,
        d: DefId,
    ) -> Result<ir::interface_attr_extension::ExtFullInterfaceDescription, SystemException> {
        let def = self.model.def(d);
        Ok(ir::interface_attr_extension::ExtFullInterfaceDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            operations: self
                .with_inherited(d, Kind::Operation)
                .into_iter()
                .map(|o| self.operation_description(o))
                .collect::<Result<_, _>>()?,
            attributes: self
                .with_inherited(d, Kind::Attribute)
                .into_iter()
                .map(|a| self.ext_attribute_description(a))
                .collect::<Result<_, _>>()?,
            base_interfaces: self.base_ids(d),
            r#type: def.tc.clone().ok_or_else(bad_operation)?,
        })
    }

    #[allow(clippy::type_complexity)]
    fn value_parts(
        &self,
        d: DefId,
    ) -> Result<
        (
            bool,
            bool,
            bool,
            &Option<String>,
            &[String],
            &[String],
            &[crate::model::Initializer],
        ),
        SystemException,
    > {
        match &self.model.def(d).body {
            Body::Value {
                is_abstract,
                custom,
                truncatable,
                base,
                abstract_bases,
                supports,
                initializers,
            } => Ok((
                *is_abstract,
                *custom,
                *truncatable,
                base,
                abstract_bases,
                supports,
                initializers,
            )),
            _ => Err(bad_operation()),
        }
    }

    fn initializers(&self, d: DefId) -> Result<ir::InitializerSeq, SystemException> {
        let (.., inits) = self.value_parts(d)?;
        inits
            .iter()
            .map(|i| {
                Ok(ir::Initializer {
                    members: self.struct_members(&i.params)?,
                    name: i.name.clone(),
                })
            })
            .collect()
    }

    fn ext_initializers(&self, d: DefId) -> Result<ir::ExtInitializerSeq, SystemException> {
        let (.., inits) = self.value_parts(d)?;
        inits
            .iter()
            .map(|i| {
                Ok(ir::ExtInitializer {
                    members: self.struct_members(&i.params)?,
                    exceptions: self.exception_descriptions(&i.exceptions)?,
                    name: i.name.clone(),
                })
            })
            .collect()
    }

    fn value_description(&self, d: DefId) -> Result<ir::ValueDescription, SystemException> {
        let def = self.model.def(d);
        let (is_abstract, is_custom, is_truncatable, base, abstract_bases, supports, _) =
            self.value_parts(d)?;
        Ok(ir::ValueDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            is_abstract,
            is_custom,
            defined_in: self.model.defined_in(d).to_owned(),
            version: def.version.clone(),
            supported_interfaces: supports.to_vec(),
            abstract_base_values: abstract_bases.to_vec(),
            is_truncatable,
            base_value: base.clone().unwrap_or_default(),
        })
    }

    fn full_value_description(
        &self,
        d: DefId,
    ) -> Result<ir::value_def::FullValueDescription, SystemException> {
        let v = self.value_description(d)?;
        Ok(ir::value_def::FullValueDescription {
            name: v.name,
            id: v.id,
            is_abstract: v.is_abstract,
            is_custom: v.is_custom,
            defined_in: v.defined_in,
            version: v.version,
            operations: self
                .own(d, Kind::Operation)
                .into_iter()
                .map(|o| self.operation_description(o))
                .collect::<Result<_, _>>()?,
            attributes: self
                .own(d, Kind::Attribute)
                .into_iter()
                .map(|a| self.attribute_description(a))
                .collect::<Result<_, _>>()?,
            members: self
                .own(d, Kind::ValueMember)
                .into_iter()
                .map(|m| self.value_member(m))
                .collect::<Result<_, _>>()?,
            initializers: self.initializers(d)?,
            supported_interfaces: v.supported_interfaces,
            abstract_base_values: v.abstract_base_values,
            is_truncatable: v.is_truncatable,
            base_value: v.base_value,
            r#type: self.model.def(d).tc.clone().ok_or_else(bad_operation)?,
        })
    }

    fn ext_full_value_description(
        &self,
        d: DefId,
    ) -> Result<ir::ext_value_def::ExtFullValueDescription, SystemException> {
        let v = self.value_description(d)?;
        Ok(ir::ext_value_def::ExtFullValueDescription {
            name: v.name,
            id: v.id,
            is_abstract: v.is_abstract,
            is_custom: v.is_custom,
            defined_in: v.defined_in,
            version: v.version,
            operations: self
                .own(d, Kind::Operation)
                .into_iter()
                .map(|o| self.operation_description(o))
                .collect::<Result<_, _>>()?,
            attributes: self
                .own(d, Kind::Attribute)
                .into_iter()
                .map(|a| self.ext_attribute_description(a))
                .collect::<Result<_, _>>()?,
            members: self
                .own(d, Kind::ValueMember)
                .into_iter()
                .map(|m| self.value_member(m))
                .collect::<Result<_, _>>()?,
            initializers: self.ext_initializers(d)?,
            supported_interfaces: v.supported_interfaces,
            abstract_base_values: v.abstract_base_values,
            is_truncatable: v.is_truncatable,
            base_value: v.base_value,
            r#type: self.model.def(d).tc.clone().ok_or_else(bad_operation)?,
        })
    }

    /// The description `Contained::describe` gives of `d`.
    fn describe(&self, d: DefId) -> Result<(DK, Any), SystemException> {
        let def = self.model.def(d);
        let defined_in = self.model.defined_in(d).to_owned();
        let type_description = || ir::TypeDescription {
            name: def.name.clone(),
            id: def.id.clone(),
            defined_in: defined_in.clone(),
            version: def.version.clone(),
            r#type: def.tc.clone().unwrap_or_else(TypeCode::null),
        };
        let value = match def.kind {
            Kind::Module => Any::insert::<ir::ModuleDescription>(&ir::ModuleDescription {
                name: def.name.clone(),
                id: def.id.clone(),
                defined_in,
                version: def.version.clone(),
            }),
            Kind::Constant => {
                let value = self.model.constant_value(d).map_err(internal)?;
                Any::insert::<ir::ConstantDescription>(&ir::ConstantDescription {
                    name: def.name.clone(),
                    id: def.id.clone(),
                    defined_in,
                    version: def.version.clone(),
                    r#type: value.typecode().clone(),
                    value,
                })
            }
            Kind::Struct
            | Kind::Union
            | Kind::Enum
            | Kind::Alias
            | Kind::Native
            | Kind::ValueBox => Any::insert::<ir::TypeDescription>(&type_description()),
            Kind::Exception => {
                Any::insert::<ir::ExceptionDescription>(&self.exception_description(&def.id)?)
            }
            Kind::Interface | Kind::AbstractInterface | Kind::LocalInterface => {
                Any::insert::<ir::InterfaceDescription>(&ir::InterfaceDescription {
                    name: def.name.clone(),
                    id: def.id.clone(),
                    defined_in,
                    version: def.version.clone(),
                    base_interfaces: self.base_ids(d),
                })
            }
            Kind::Operation => {
                Any::insert::<ir::OperationDescription>(&self.operation_description(d)?)
            }
            Kind::Attribute => {
                Any::insert::<ir::AttributeDescription>(&self.attribute_description(d)?)
            }
            Kind::Value => Any::insert::<ir::ValueDescription>(&self.value_description(d)?),
            Kind::ValueMember => Any::insert::<ir::ValueMember>(&self.value_member(d)?),
        }?;
        Ok((def_kind(def.kind), value))
    }

    // --- containers ---------------------------------------------------------

    fn children(&self, t: &Target) -> Result<&[DefId], SystemException> {
        match t {
            Target::Repository => Ok(&self.model.roots),
            Target::Def(d) if self.model.def(*d).kind.is_container() => {
                Ok(&self.model.def(*d).contents)
            }
            _ => Err(bad_operation()),
        }
    }

    /// The contents of a container, with the inherited ones of an
    /// interface or a valuetype unless `exclude_inherited`.
    fn contents_of(
        &self,
        t: &Target,
        exclude_inherited: bool,
    ) -> Result<Vec<DefId>, SystemException> {
        let mut out = self.children(t)?.to_vec();
        if let (Target::Def(d), false) = (t, exclude_inherited) {
            for b in self.model.ancestors(*d) {
                out.extend_from_slice(&self.model.def(b).contents);
            }
        }
        Ok(out)
    }

    fn lookup(&self, t: &Target, name: &str) -> Result<Option<DefId>, SystemException> {
        let (start, rest) = match name.strip_prefix("::") {
            Some(rest) => (Target::Repository, rest),
            None => (t.clone(), name),
        };
        let mut parts = rest.split("::");
        let Some(first) = parts.next().filter(|p| !p.is_empty()) else {
            return Ok(None);
        };
        // The first name is looked up in the container, then in the
        // enclosing scopes, as IDL resolves names.
        let mut scope = start;
        let mut found = loop {
            if let Some(d) = self.find_in(&scope, first)? {
                break d;
            }
            match scope {
                Target::Def(d) => {
                    scope = self
                        .model
                        .def(d)
                        .parent
                        .map_or(Target::Repository, Target::Def);
                }
                _ => return Ok(None),
            }
            if name.starts_with("::") {
                return Ok(None);
            }
        };
        for part in parts {
            if !self.model.def(found).kind.is_container() {
                return Ok(None);
            }
            match self.find_in(&Target::Def(found), part)? {
                Some(d) => found = d,
                None => return Ok(None),
            }
        }
        Ok(Some(found))
    }

    fn find_in(&self, t: &Target, name: &str) -> Result<Option<DefId>, SystemException> {
        Ok(self
            .contents_of(t, false)?
            .into_iter()
            .find(|&c| self.model.def(c).name == name))
    }

    fn lookup_name(
        &self,
        t: &Target,
        name: &str,
        levels: i32,
        limit: DK,
        exclude_inherited: bool,
        out: &mut Vec<DefId>,
    ) -> Result<(), SystemException> {
        for c in self.contents_of(t, exclude_inherited)? {
            let def = self.model.def(c);
            if def.name == name && kind_matches(limit, def.kind) && !out.contains(&c) {
                out.push(c);
            }
            if levels != 1 && def.kind.is_container() {
                self.lookup_name(
                    &Target::Def(c),
                    name,
                    levels - 1,
                    limit,
                    exclude_inherited,
                    out,
                )?;
            }
        }
        Ok(())
    }

    fn contained_seq(
        &self,
        ds: impl IntoIterator<Item = DefId>,
    ) -> Result<ir::ContainedSeq, SystemException> {
        ds.into_iter().map(|d| self.contained(d)).collect()
    }

    fn canonical_tc(&self, tc: &TypeCode) -> TypeCode {
        use rustorb_core::TCKind;
        match tc.kind() {
            TCKind::Sequence | TCKind::Array => {
                let (Ok(content), Ok(len)) = (tc.content_type(), tc.length()) else {
                    return tc.clone();
                };
                let content = self.canonical_tc(&content);
                let r = if tc.kind() == TCKind::Sequence {
                    TypeCode::sequence(&content, len)
                } else {
                    TypeCode::array(&content, len)
                };
                r.unwrap_or_else(|_| tc.clone())
            }
            _ => match tc.id() {
                Ok(id) if !id.is_empty() => self.model.type_code(id).unwrap_or_else(|| tc.clone()),
                _ => tc.clone(),
            },
        }
    }
}

fn def_kind(k: Kind) -> DK {
    match k {
        Kind::Module => DK::DkModule,
        Kind::Constant => DK::DkConstant,
        Kind::Struct => DK::DkStruct,
        Kind::Exception => DK::DkException,
        Kind::Union => DK::DkUnion,
        Kind::Enum => DK::DkEnum,
        Kind::Alias => DK::DkAlias,
        Kind::Native => DK::DkNative,
        Kind::Interface => DK::DkInterface,
        Kind::AbstractInterface => DK::DkAbstractInterface,
        Kind::LocalInterface => DK::DkLocalInterface,
        Kind::Operation => DK::DkOperation,
        Kind::Attribute => DK::DkAttribute,
        Kind::Value => DK::DkValue,
        Kind::ValueMember => DK::DkValueMember,
        Kind::ValueBox => DK::DkValueBox,
    }
}

/// Whether a definition of kind `k` is selected by `limit_type`:
/// `dk_all`, its own kind, or `dk_Typedef` for the typedef kinds.
fn kind_matches(limit: DK, k: Kind) -> bool {
    limit == DK::DkAll
        || limit == def_kind(k)
        || (limit == DK::DkTypedef
            && matches!(
                k,
                Kind::Alias
                    | Kind::Struct
                    | Kind::Union
                    | Kind::Enum
                    | Kind::Native
                    | Kind::ValueBox
            ))
}

fn primitive_kind(p: Primitive) -> PrimitiveKind {
    PrimitiveKind::VALUES[p.index() as usize]
}

/// Gives each request the servant of the definition its ObjectId names,
/// or `OBJECT_NOT_EXIST`.
struct Locator {
    ifr: Weak<Ifr>,
}

impl ServantLocator for Locator {
    fn preinvoke(
        &self,
        id: &[u8],
        _adapter: &Poa,
        _operation: &str,
    ) -> Result<(Arc<dyn Servant>, Cookie), ServantManagerError> {
        let ifr = self.ifr.upgrade().ok_or_else(no_object)?;
        let target = ifr.target(id).ok_or_else(no_object)?;
        let kind = match &target {
            Target::Def(d) => Some(ifr.model.def(*d).kind),
            _ => None,
        };
        let s = DefServant { ifr, target };
        let servant: Arc<dyn Servant> = match (&s.target, kind) {
            (Target::Repository, _) => Arc::new(ir::RepositoryPoa(s)),
            (Target::Anon(ty), _) => match ty {
                Type::String(_) => Arc::new(ir::StringDefPoa(s)),
                Type::WString(_) => Arc::new(ir::WstringDefPoa(s)),
                Type::Sequence(..) => Arc::new(ir::SequenceDefPoa(s)),
                Type::Array(..) => Arc::new(ir::ArrayDefPoa(s)),
                Type::Fixed(..) => Arc::new(ir::FixedDefPoa(s)),
                Type::Primitive(_) | Type::Ref(_) => Arc::new(ir::PrimitiveDefPoa(s)),
            },
            (Target::Def(_), Some(k)) => match k {
                Kind::Module => Arc::new(ir::ModuleDefPoa(s)),
                Kind::Constant => Arc::new(ir::ConstantDefPoa(s)),
                Kind::Struct => Arc::new(ir::StructDefPoa(s)),
                Kind::Exception => Arc::new(ir::ExceptionDefPoa(s)),
                Kind::Union => Arc::new(ir::UnionDefPoa(s)),
                Kind::Enum => Arc::new(ir::EnumDefPoa(s)),
                Kind::Alias => Arc::new(ir::AliasDefPoa(s)),
                Kind::Native => Arc::new(ir::NativeDefPoa(s)),
                Kind::Interface => Arc::new(ir::ExtInterfaceDefPoa(s)),
                Kind::AbstractInterface => Arc::new(ir::ExtAbstractInterfaceDefPoa(s)),
                Kind::LocalInterface => Arc::new(ir::ExtLocalInterfaceDefPoa(s)),
                Kind::Operation => Arc::new(ir::OperationDefPoa(s)),
                Kind::Attribute => Arc::new(ir::ExtAttributeDefPoa(s)),
                Kind::Value => Arc::new(ir::ExtValueDefPoa(s)),
                Kind::ValueMember => Arc::new(ir::ValueMemberDefPoa(s)),
                Kind::ValueBox => Arc::new(ir::ValueBoxDefPoa(s)),
            },
            (Target::Def(_), None) => return Err(no_object().into()),
        };
        Ok((servant, Box::new(())))
    }
}

/// The servant of one object of the repository. It implements every
/// interface of the IFR; the skeleton the locator wraps it in decides
/// which ones a client can call.
struct DefServant {
    ifr: Arc<Ifr>,
    target: Target,
}

type R<T> = Result<T, SystemException>;

impl DefServant {
    fn d(&self) -> R<DefId> {
        match self.target {
            Target::Def(d) => Ok(d),
            _ => Err(bad_operation()),
        }
    }

    fn model(&self) -> &Model {
        &self.ifr.model
    }

    fn body(&self) -> R<&Body> {
        Ok(&self.model().def(self.d()?).body)
    }

    /// The type of a constant, attribute, value member, alias or value
    /// box.
    fn member_type(&self) -> R<&Type> {
        match self.body()? {
            Body::Constant { ty, .. }
            | Body::Attribute { ty, .. }
            | Body::ValueMember { ty, .. }
            | Body::Alias { ty }
            | Body::ValueBox { ty } => Ok(ty),
            _ => Err(bad_operation()),
        }
    }

    fn anon(&self) -> R<&Type> {
        match &self.target {
            Target::Anon(ty) => Ok(ty),
            _ => Err(bad_operation()),
        }
    }

    fn element(&self) -> R<&Type> {
        match self.anon()? {
            Type::Sequence(_, e) | Type::Array(_, e) => Ok(e),
            _ => Err(bad_operation()),
        }
    }

    fn type_code(&self) -> R<TypeCode> {
        match &self.target {
            Target::Def(d) => self.model().def(*d).tc.clone().ok_or_else(bad_operation),
            Target::Anon(ty) => Ok(self.model().tc_of(ty)),
            Target::Repository => Err(bad_operation()),
        }
    }

    fn is_a_id(&self, id: &str) -> R<bool> {
        let d = self.d()?;
        let m = self.model();
        let def = m.def(d);
        if def.id == id {
            return Ok(true);
        }
        let mut related = m.ancestors(d);
        if let Body::Value { supports, .. } = &def.body {
            if id == VALUE_BASE_ID {
                return Ok(true);
            }
            for s in supports.iter().filter_map(|s| m.find(s)) {
                related.push(s);
                related.extend(m.ancestors(s));
            }
        } else if def.kind == Kind::Interface && id == OBJECT_ID {
            return Ok(true);
        }
        Ok(related.into_iter().any(|r| m.def(r).id == id))
    }
}

impl ir::IrObjectServant for DefServant {
    fn def_kind(&self) -> R<DK> {
        Ok(match &self.target {
            Target::Repository => DK::DkRepository,
            Target::Def(d) => def_kind(self.model().def(*d).kind),
            Target::Anon(ty) => match ty {
                Type::Primitive(_) | Type::Ref(_) => DK::DkPrimitive,
                Type::String(_) => DK::DkString,
                Type::WString(_) => DK::DkWstring,
                Type::Sequence(..) => DK::DkSequence,
                Type::Array(..) => DK::DkArray,
                Type::Fixed(..) => DK::DkFixed,
            },
        })
    }

    fn destroy(&self) -> R<()> {
        Err(no_implement())
    }
}

impl ir::ContainedServant for DefServant {
    fn id(&self) -> R<String> {
        Ok(self.model().def(self.d()?).id.clone())
    }

    fn set_id(&self, _: &str) -> R<()> {
        Err(no_implement())
    }

    fn name(&self) -> R<String> {
        Ok(self.model().def(self.d()?).name.clone())
    }

    fn set_name(&self, _: &str) -> R<()> {
        Err(no_implement())
    }

    fn version(&self) -> R<String> {
        Ok(self.model().def(self.d()?).version.clone())
    }

    fn set_version(&self, _: &str) -> R<()> {
        Err(no_implement())
    }

    fn defined_in(&self) -> R<Option<ir::Container>> {
        let t = self
            .model()
            .def(self.d()?)
            .parent
            .map_or(Target::Repository, Target::Def);
        Ok(Some(ir::Container::unchecked_narrow(self.ifr.object(&t)?)))
    }

    fn absolute_name(&self) -> R<String> {
        Ok(self.model().def(self.d()?).absolute_name.clone())
    }

    fn containing_repository(&self) -> R<Option<ir::Repository>> {
        Ok(Some(ir::Repository::unchecked_narrow(
            self.ifr.repository.clone(),
        )))
    }

    fn describe(&self) -> R<ir::contained::Description> {
        let (kind, value) = self.ifr.describe(self.d()?)?;
        Ok(ir::contained::Description { kind, value })
    }

    fn r#move(&self, _: Option<&ir::Container>, _: &str, _: &str) -> R<()> {
        Err(no_implement())
    }
}

impl ir::ContainerServant for DefServant {
    fn lookup(&self, search_name: &str) -> R<Option<ir::Contained>> {
        match self.ifr.lookup(&self.target, search_name)? {
            Some(d) => self.ifr.contained(d),
            None => Ok(None),
        }
    }

    fn contents(&self, limit_type: DK, exclude_inherited: bool) -> R<ir::ContainedSeq> {
        let m = self.model();
        let ds = self.ifr.contents_of(&self.target, exclude_inherited)?;
        self.ifr.contained_seq(
            ds.into_iter()
                .filter(|&c| kind_matches(limit_type, m.def(c).kind)),
        )
    }

    fn lookup_name(
        &self,
        search_name: &str,
        levels_to_search: i32,
        limit_type: DK,
        exclude_inherited: bool,
    ) -> R<ir::ContainedSeq> {
        let mut out = Vec::new();
        if levels_to_search != 0 {
            self.ifr.lookup_name(
                &self.target,
                search_name,
                levels_to_search,
                limit_type,
                exclude_inherited,
                &mut out,
            )?;
        }
        self.ifr.contained_seq(out)
    }

    fn describe_contents(
        &self,
        limit_type: DK,
        exclude_inherited: bool,
        max_returned_objs: i32,
    ) -> R<ir::container::DescriptionSeq> {
        let m = self.model();
        let max = usize::try_from(max_returned_objs).unwrap_or(usize::MAX);
        self.ifr
            .contents_of(&self.target, exclude_inherited)?
            .into_iter()
            .filter(|&c| kind_matches(limit_type, m.def(c).kind))
            .take(max)
            .map(|c| {
                let (kind, value) = self.ifr.describe(c)?;
                Ok(ir::container::Description {
                    contained_object: self.ifr.contained(c)?,
                    kind,
                    value,
                })
            })
            .collect()
    }

    fn create_module(&self, _: &str, _: &str, _: &str) -> R<Option<ir::ModuleDef>> {
        Err(no_implement())
    }

    fn create_constant(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: &Any,
    ) -> R<Option<ir::ConstantDef>> {
        Err(no_implement())
    }

    fn create_struct(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[ir::StructMember],
    ) -> R<Option<ir::StructDef>> {
        Err(no_implement())
    }

    fn create_union(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: &[ir::UnionMember],
    ) -> R<Option<ir::UnionDef>> {
        Err(no_implement())
    }

    fn create_enum(&self, _: &str, _: &str, _: &str, _: &[String]) -> R<Option<ir::EnumDef>> {
        Err(no_implement())
    }

    fn create_alias(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
    ) -> R<Option<ir::AliasDef>> {
        Err(no_implement())
    }

    fn create_interface(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[Option<ir::InterfaceDef>],
    ) -> R<Option<ir::InterfaceDef>> {
        Err(no_implement())
    }

    fn create_value(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: bool,
        _: bool,
        _: Option<&ir::ValueDef>,
        _: bool,
        _: &[Option<ir::ValueDef>],
        _: &[Option<ir::InterfaceDef>],
        _: &[ir::Initializer],
    ) -> R<Option<ir::ValueDef>> {
        Err(no_implement())
    }

    fn create_value_box(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
    ) -> R<Option<ir::ValueBoxDef>> {
        Err(no_implement())
    }

    fn create_exception(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[ir::StructMember],
    ) -> R<Option<ir::ExceptionDef>> {
        Err(no_implement())
    }

    fn create_native(&self, _: &str, _: &str, _: &str) -> R<Option<ir::NativeDef>> {
        Err(no_implement())
    }

    fn create_abstract_interface(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[Option<ir::AbstractInterfaceDef>],
    ) -> R<Option<ir::AbstractInterfaceDef>> {
        Err(no_implement())
    }

    fn create_local_interface(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[Option<ir::InterfaceDef>],
    ) -> R<Option<ir::LocalInterfaceDef>> {
        Err(no_implement())
    }

    fn create_ext_value(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: bool,
        _: bool,
        _: Option<&ir::ValueDef>,
        _: bool,
        _: &[Option<ir::ValueDef>],
        _: &[Option<ir::InterfaceDef>],
        _: &[ir::ExtInitializer],
    ) -> R<Option<ir::ExtValueDef>> {
        Err(no_implement())
    }
}

impl ir::IdlTypeServant for DefServant {
    fn r#type(&self) -> R<TypeCode> {
        self.type_code()
    }
}

impl ir::RepositoryServant for DefServant {
    fn lookup_id(&self, search_id: &str) -> R<Option<ir::Contained>> {
        match self.model().find(search_id) {
            Some(d) => self.ifr.contained(d),
            None => Ok(None),
        }
    }

    fn get_canonical_typecode(&self, tc: &TypeCode) -> R<TypeCode> {
        Ok(self.ifr.canonical_tc(tc))
    }

    fn get_primitive(&self, kind: PrimitiveKind) -> R<Option<ir::PrimitiveDef>> {
        let p = Primitive::from_index(kind as u32).ok_or_else(bad_operation)?;
        let obj = self.ifr.object(&Target::Anon(Type::Primitive(p)))?;
        Ok(Some(ir::PrimitiveDef::unchecked_narrow(obj)))
    }

    fn create_string(&self, _: u32) -> R<Option<ir::StringDef>> {
        Err(no_implement())
    }

    fn create_wstring(&self, _: u32) -> R<Option<ir::WstringDef>> {
        Err(no_implement())
    }

    fn create_sequence(&self, _: u32, _: Option<&ir::IdlType>) -> R<Option<ir::SequenceDef>> {
        Err(no_implement())
    }

    fn create_array(&self, _: u32, _: Option<&ir::IdlType>) -> R<Option<ir::ArrayDef>> {
        Err(no_implement())
    }

    fn create_fixed(&self, _: u16, _: i16) -> R<Option<ir::FixedDef>> {
        Err(no_implement())
    }
}

impl ir::ModuleDefServant for DefServant {}

impl ir::ConstantDefServant for DefServant {
    fn r#type(&self) -> R<TypeCode> {
        Ok(self.model().tc_of(self.member_type()?))
    }

    fn type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.member_type()?)?))
    }

    fn set_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }

    fn value(&self) -> R<Any> {
        self.model().constant_value(self.d()?).map_err(internal)
    }

    fn set_value(&self, _: &Any) -> R<()> {
        Err(no_implement())
    }
}

impl ir::TypedefDefServant for DefServant {}

impl ir::StructDefServant for DefServant {
    fn members(&self) -> R<ir::StructMemberSeq> {
        match self.body()? {
            Body::Struct { members } => self.ifr.struct_members(members),
            _ => Err(bad_operation()),
        }
    }

    fn set_members(&self, _: &[ir::StructMember]) -> R<()> {
        Err(no_implement())
    }
}

impl ir::UnionDefServant for DefServant {
    fn discriminator_type(&self) -> R<TypeCode> {
        match self.body()? {
            Body::Union { discriminator, .. } => Ok(self.model().tc_of(discriminator)),
            _ => Err(bad_operation()),
        }
    }

    fn discriminator_type_def(&self) -> R<Option<ir::IdlType>> {
        match self.body()? {
            Body::Union { discriminator, .. } => Ok(Some(self.ifr.type_object(discriminator)?)),
            _ => Err(bad_operation()),
        }
    }

    fn set_discriminator_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }

    fn members(&self) -> R<ir::UnionMemberSeq> {
        let d = self.d()?;
        let Body::Union { members, .. } = self.body()? else {
            return Err(bad_operation());
        };
        self.model()
            .union_labels(d)
            .into_iter()
            .map(|(i, label)| {
                let m = &members[i];
                Ok(ir::UnionMember {
                    name: m.name.clone(),
                    label,
                    r#type: self.model().tc_of(&m.ty),
                    type_def: Some(self.ifr.type_object(&m.ty)?),
                })
            })
            .collect()
    }

    fn set_members(&self, _: &[ir::UnionMember]) -> R<()> {
        Err(no_implement())
    }
}

impl ir::EnumDefServant for DefServant {
    fn members(&self) -> R<ir::EnumMemberSeq> {
        match self.body()? {
            Body::Enum { members } => Ok(members.clone()),
            _ => Err(bad_operation()),
        }
    }

    fn set_members(&self, _: &[String]) -> R<()> {
        Err(no_implement())
    }
}

impl ir::AliasDefServant for DefServant {
    fn original_type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.member_type()?)?))
    }

    fn set_original_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }
}

impl ir::NativeDefServant for DefServant {}

impl ir::PrimitiveDefServant for DefServant {
    fn kind(&self) -> R<PrimitiveKind> {
        match self.anon()? {
            Type::Primitive(p) => Ok(primitive_kind(*p)),
            _ => Err(bad_operation()),
        }
    }
}

impl ir::StringDefServant for DefServant {
    fn bound(&self) -> R<u32> {
        match self.anon()? {
            Type::String(b) => Ok(*b),
            _ => Err(bad_operation()),
        }
    }

    fn set_bound(&self, _: u32) -> R<()> {
        Err(no_implement())
    }
}

impl ir::WstringDefServant for DefServant {
    fn bound(&self) -> R<u32> {
        match self.anon()? {
            Type::WString(b) => Ok(*b),
            _ => Err(bad_operation()),
        }
    }

    fn set_bound(&self, _: u32) -> R<()> {
        Err(no_implement())
    }
}

impl ir::FixedDefServant for DefServant {
    fn digits(&self) -> R<u16> {
        match self.anon()? {
            Type::Fixed(d, _) => Ok(*d),
            _ => Err(bad_operation()),
        }
    }

    fn set_digits(&self, _: u16) -> R<()> {
        Err(no_implement())
    }

    fn scale(&self) -> R<i16> {
        match self.anon()? {
            Type::Fixed(_, s) => Ok(*s),
            _ => Err(bad_operation()),
        }
    }

    fn set_scale(&self, _: i16) -> R<()> {
        Err(no_implement())
    }
}

impl ir::SequenceDefServant for DefServant {
    fn bound(&self) -> R<u32> {
        match self.anon()? {
            Type::Sequence(b, _) => Ok(*b),
            _ => Err(bad_operation()),
        }
    }

    fn set_bound(&self, _: u32) -> R<()> {
        Err(no_implement())
    }

    fn element_type(&self) -> R<TypeCode> {
        Ok(self.model().tc_of(self.element()?))
    }

    fn element_type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.element()?)?))
    }

    fn set_element_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }
}

impl ir::ArrayDefServant for DefServant {
    fn length(&self) -> R<u32> {
        match self.anon()? {
            Type::Array(n, _) => Ok(*n),
            _ => Err(bad_operation()),
        }
    }

    fn set_length(&self, _: u32) -> R<()> {
        Err(no_implement())
    }

    fn element_type(&self) -> R<TypeCode> {
        Ok(self.model().tc_of(self.element()?))
    }

    fn element_type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.element()?)?))
    }

    fn set_element_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }
}

impl ir::ExceptionDefServant for DefServant {
    fn r#type(&self) -> R<TypeCode> {
        self.type_code()
    }

    fn members(&self) -> R<ir::StructMemberSeq> {
        match self.body()? {
            Body::Exception { members } => self.ifr.struct_members(members),
            _ => Err(bad_operation()),
        }
    }

    fn set_members(&self, _: &[ir::StructMember]) -> R<()> {
        Err(no_implement())
    }
}

impl ir::AttributeDefServant for DefServant {
    fn r#type(&self) -> R<TypeCode> {
        Ok(self.model().tc_of(self.member_type()?))
    }

    fn type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.member_type()?)?))
    }

    fn set_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }

    fn mode(&self) -> R<AttributeMode> {
        Ok(self.ifr.attribute_parts(self.d()?)?.1)
    }

    fn set_mode(&self, _: AttributeMode) -> R<()> {
        Err(no_implement())
    }
}

impl ir::ExtAttributeDefServant for DefServant {
    fn get_exceptions(&self) -> R<ir::ExcDescriptionSeq> {
        let (_, _, get, _) = self.ifr.attribute_parts(self.d()?)?;
        self.ifr.exception_descriptions(get)
    }

    fn set_get_exceptions(&self, _: &[ir::ExceptionDescription]) -> R<()> {
        Err(no_implement())
    }

    fn set_exceptions(&self) -> R<ir::ExcDescriptionSeq> {
        let (_, _, _, put) = self.ifr.attribute_parts(self.d()?)?;
        self.ifr.exception_descriptions(put)
    }

    fn set_set_exceptions(&self, _: &[ir::ExceptionDescription]) -> R<()> {
        Err(no_implement())
    }

    fn describe_attribute(&self) -> R<ir::ExtAttributeDescription> {
        self.ifr.ext_attribute_description(self.d()?)
    }
}

impl ir::OperationDefServant for DefServant {
    fn result(&self) -> R<TypeCode> {
        match self.body()? {
            Body::Operation { result, .. } => Ok(self.model().tc_of(result)),
            _ => Err(bad_operation()),
        }
    }

    fn result_def(&self) -> R<Option<ir::IdlType>> {
        match self.body()? {
            Body::Operation { result, .. } => Ok(Some(self.ifr.type_object(result)?)),
            _ => Err(bad_operation()),
        }
    }

    fn set_result_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }

    fn params(&self) -> R<ir::ParDescriptionSeq> {
        self.ifr.parameters(self.d()?)
    }

    fn set_params(&self, _: &[ir::ParameterDescription]) -> R<()> {
        Err(no_implement())
    }

    fn mode(&self) -> R<OperationMode> {
        match self.body()? {
            Body::Operation { oneway: true, .. } => Ok(OperationMode::OpOneway),
            Body::Operation { .. } => Ok(OperationMode::OpNormal),
            _ => Err(bad_operation()),
        }
    }

    fn set_mode(&self, _: OperationMode) -> R<()> {
        Err(no_implement())
    }

    fn contexts(&self) -> R<ir::ContextIdSeq> {
        match self.body()? {
            Body::Operation { contexts, .. } => Ok(contexts.clone()),
            _ => Err(bad_operation()),
        }
    }

    fn set_contexts(&self, _: &[String]) -> R<()> {
        Err(no_implement())
    }

    fn exceptions(&self) -> R<ir::ExceptionDefSeq> {
        match self.body()? {
            Body::Operation { exceptions, .. } => self
                .ifr
                .refs(exceptions, ir::ExceptionDef::unchecked_narrow),
            _ => Err(bad_operation()),
        }
    }

    fn set_exceptions(&self, _: &[Option<ir::ExceptionDef>]) -> R<()> {
        Err(no_implement())
    }
}

impl ir::InterfaceDefServant for DefServant {
    fn base_interfaces(&self) -> R<ir::InterfaceDefSeq> {
        match self.body()? {
            Body::Interface { bases } => self.ifr.refs(bases, ir::InterfaceDef::unchecked_narrow),
            _ => Err(bad_operation()),
        }
    }

    fn set_base_interfaces(&self, _: &[Option<ir::InterfaceDef>]) -> R<()> {
        Err(no_implement())
    }

    fn is_a(&self, interface_id: &str) -> R<bool> {
        self.is_a_id(interface_id)
    }

    fn describe_interface(&self) -> R<ir::interface_def::FullInterfaceDescription> {
        self.ifr.full_interface_description(self.d()?)
    }

    fn create_attribute(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: AttributeMode,
    ) -> R<Option<ir::AttributeDef>> {
        Err(no_implement())
    }

    fn create_operation(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: OperationMode,
        _: &[ir::ParameterDescription],
        _: &[Option<ir::ExceptionDef>],
        _: &[String],
    ) -> R<Option<ir::OperationDef>> {
        Err(no_implement())
    }
}

impl ir::InterfaceAttrExtensionServant for DefServant {
    fn describe_ext_interface(
        &self,
    ) -> R<ir::interface_attr_extension::ExtFullInterfaceDescription> {
        self.ifr.ext_full_interface_description(self.d()?)
    }

    fn create_ext_attribute(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: AttributeMode,
        _: &[Option<ir::ExceptionDef>],
        _: &[Option<ir::ExceptionDef>],
    ) -> R<Option<ir::ExtAttributeDef>> {
        Err(no_implement())
    }
}

impl ir::ExtInterfaceDefServant for DefServant {}
impl ir::AbstractInterfaceDefServant for DefServant {}
impl ir::ExtAbstractInterfaceDefServant for DefServant {}
impl ir::LocalInterfaceDefServant for DefServant {}
impl ir::ExtLocalInterfaceDefServant for DefServant {}

impl ir::ValueMemberDefServant for DefServant {
    fn r#type(&self) -> R<TypeCode> {
        Ok(self.model().tc_of(self.member_type()?))
    }

    fn type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.member_type()?)?))
    }

    fn set_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }

    fn access(&self) -> R<ir::Visibility> {
        match self.body()? {
            Body::ValueMember { public: true, .. } => Ok(ir::PUBLIC_MEMBER),
            Body::ValueMember { .. } => Ok(ir::PRIVATE_MEMBER),
            _ => Err(bad_operation()),
        }
    }

    fn set_access(&self, _: ir::Visibility) -> R<()> {
        Err(no_implement())
    }
}

impl ir::ValueDefServant for DefServant {
    fn supported_interfaces(&self) -> R<ir::InterfaceDefSeq> {
        let (.., supports, _) = self.ifr.value_parts(self.d()?)?;
        self.ifr.refs(supports, ir::InterfaceDef::unchecked_narrow)
    }

    fn set_supported_interfaces(&self, _: &[Option<ir::InterfaceDef>]) -> R<()> {
        Err(no_implement())
    }

    fn initializers(&self) -> R<ir::InitializerSeq> {
        self.ifr.initializers(self.d()?)
    }

    fn set_initializers(&self, _: &[ir::Initializer]) -> R<()> {
        Err(no_implement())
    }

    fn base_value(&self) -> R<Option<ir::ValueDef>> {
        let (_, _, _, base, ..) = self.ifr.value_parts(self.d()?)?;
        match base {
            Some(b) => Ok(self
                .ifr
                .refs(std::slice::from_ref(b), ir::ValueDef::unchecked_narrow)?
                .pop()
                .flatten()),
            None => Ok(None),
        }
    }

    fn set_base_value(&self, _: Option<&ir::ValueDef>) -> R<()> {
        Err(no_implement())
    }

    fn abstract_base_values(&self) -> R<ir::ValueDefSeq> {
        let (_, _, _, _, abstract_bases, ..) = self.ifr.value_parts(self.d()?)?;
        self.ifr
            .refs(abstract_bases, ir::ValueDef::unchecked_narrow)
    }

    fn set_abstract_base_values(&self, _: &[Option<ir::ValueDef>]) -> R<()> {
        Err(no_implement())
    }

    fn is_abstract(&self) -> R<bool> {
        Ok(self.ifr.value_parts(self.d()?)?.0)
    }

    fn set_is_abstract(&self, _: bool) -> R<()> {
        Err(no_implement())
    }

    fn is_custom(&self) -> R<bool> {
        Ok(self.ifr.value_parts(self.d()?)?.1)
    }

    fn set_is_custom(&self, _: bool) -> R<()> {
        Err(no_implement())
    }

    fn is_truncatable(&self) -> R<bool> {
        Ok(self.ifr.value_parts(self.d()?)?.2)
    }

    fn set_is_truncatable(&self, _: bool) -> R<()> {
        Err(no_implement())
    }

    fn is_a(&self, id: &str) -> R<bool> {
        self.is_a_id(id)
    }

    fn describe_value(&self) -> R<ir::value_def::FullValueDescription> {
        self.ifr.full_value_description(self.d()?)
    }

    fn create_value_member(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: ir::Visibility,
    ) -> R<Option<ir::ValueMemberDef>> {
        Err(no_implement())
    }

    fn create_attribute(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: AttributeMode,
    ) -> R<Option<ir::AttributeDef>> {
        Err(no_implement())
    }

    fn create_operation(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: OperationMode,
        _: &[ir::ParameterDescription],
        _: &[Option<ir::ExceptionDef>],
        _: &[String],
    ) -> R<Option<ir::OperationDef>> {
        Err(no_implement())
    }
}

impl ir::ExtValueDefServant for DefServant {
    fn ext_initializers(&self) -> R<ir::ExtInitializerSeq> {
        self.ifr.ext_initializers(self.d()?)
    }

    fn set_ext_initializers(&self, _: &[ir::ExtInitializer]) -> R<()> {
        Err(no_implement())
    }

    fn describe_ext_value(&self) -> R<ir::ext_value_def::ExtFullValueDescription> {
        self.ifr.ext_full_value_description(self.d()?)
    }

    fn create_ext_attribute(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&ir::IdlType>,
        _: AttributeMode,
        _: &[Option<ir::ExceptionDef>],
        _: &[Option<ir::ExceptionDef>],
    ) -> R<Option<ir::ExtAttributeDef>> {
        Err(no_implement())
    }
}

impl ir::ValueBoxDefServant for DefServant {
    fn original_type_def(&self) -> R<Option<ir::IdlType>> {
        Ok(Some(self.ifr.type_object(self.member_type()?)?))
    }

    fn set_original_type_def(&self, _: Option<&ir::IdlType>) -> R<()> {
        Err(no_implement())
    }
}
