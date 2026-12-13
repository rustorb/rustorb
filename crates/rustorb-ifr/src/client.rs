//! The client side of the Interface Repository: the typed stubs of the
//! IFR interfaces (from [`crate::idl::corba`]) and helpers.

use rustorb_core::dii::NamedValue;
use rustorb_core::{Exception, ObjectRef, Orb, ResolveError, SystemException};

pub use crate::idl::corba::{
    AliasDef, ArrayDef, AttributeDef, AttributeMode, ConstantDef, Contained, Container,
    DefinitionKind, EnumDef, ExceptionDef, ExtAbstractInterfaceDef, ExtAttributeDef,
    ExtInterfaceDef, ExtLocalInterfaceDef, ExtValueDef, FixedDef, IdlType, InterfaceDef, IrObject,
    ModuleDef, NativeDef, OperationDef, OperationMode, ParameterMode, PrimitiveDef, PrimitiveKind,
    Repository, SequenceDef, StringDef, StructDef, UnionDef, ValueBoxDef, ValueDef, ValueMemberDef,
    WstringDef,
};

/// The name of the initial reference of the Interface Repository
/// (`-ORBInitRef InterfaceRepository=...`).
pub const INITIAL_REFERENCE: &str = "InterfaceRepository";

/// Why a repository could not be found.
#[derive(Debug)]
pub enum FindError {
    /// The ORB has no initial reference `InterfaceRepository`.
    Resolve(ResolveError),
    /// The call failed, or the URL is not valid.
    System(SystemException),
    /// The object is nil or not a Repository.
    NotARepository,
}

impl std::fmt::Display for FindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FindError::Resolve(e) => write!(f, "{e}"),
            FindError::System(e) => write!(f, "{e}"),
            FindError::NotARepository => f.write_str("the object is not an Interface Repository"),
        }
    }
}

impl std::error::Error for FindError {}

impl From<SystemException> for FindError {
    fn from(e: SystemException) -> Self {
        FindError::System(e)
    }
}

fn narrow(obj: Option<ObjectRef>) -> Result<Repository, FindError> {
    let obj = obj.ok_or(FindError::NotARepository)?;
    Repository::narrow(&obj)?.ok_or(FindError::NotARepository)
}

/// The repository at `url` (`corbaloc::host:port/InterfaceRepository`,
/// `IOR:...`), checked with `_is_a`.
pub fn repository_at(orb: &Orb, url: &str) -> Result<Repository, FindError> {
    narrow(orb.string_to_object(url)?)
}

/// The ORB's initial reference `InterfaceRepository`, checked with
/// `_is_a`.
pub fn resolve_repository(orb: &Orb) -> Result<Repository, FindError> {
    let obj = orb
        .resolve_initial_references(INITIAL_REFERENCE)
        .map_err(FindError::Resolve)?;
    narrow(Some(obj))
}

/// `CORBA::Object::_get_interface` with the typed result: the
/// `InterfaceDef` of `obj` in the Interface Repository of `obj`'s server
/// (one `_interface` call, narrowed without another call). The server
/// raises `INTF_REPOS` when it has no repository or the repository has
/// no entry for the interface.
pub fn interface_of(obj: &ObjectRef) -> Result<Option<InterfaceDef>, Exception> {
    Ok(obj.get_interface()?.map(InterfaceDef::unchecked_narrow))
}

/// `CORBA::ORB::create_operation_list` for a typed `OperationDef`: its
/// arguments as a DII argument list (see
/// [`Orb::create_operation_list`]).
pub fn create_operation_list(orb: &Orb, op: &OperationDef) -> Result<Vec<NamedValue>, Exception> {
    orb.create_operation_list(op.object())
}

/// A definition seen as its own kind, after asking its `def_kind`.
/// Interfaces, attributes and valuetypes are the `Ext` interfaces, which
/// rustorb's repository serves (another repository may serve only the
/// base ones: call the base interface's operations on them).
#[derive(Debug, Clone)]
#[non_exhaustive]
#[allow(missing_docs)]
pub enum Definition {
    Module(ModuleDef),
    Constant(ConstantDef),
    Struct(StructDef),
    Exception(ExceptionDef),
    Union(UnionDef),
    Enum(EnumDef),
    Alias(AliasDef),
    Native(NativeDef),
    Interface(ExtInterfaceDef),
    AbstractInterface(ExtAbstractInterfaceDef),
    LocalInterface(ExtLocalInterfaceDef),
    Operation(OperationDef),
    Attribute(ExtAttributeDef),
    Value(ExtValueDef),
    ValueMember(ValueMemberDef),
    ValueBox(ValueBoxDef),
    /// Another kind (CCM, or a kind this crate does not know).
    Other(DefinitionKind, Contained),
}

impl Definition {
    /// Asks `def` its kind (one call) and narrows it without another
    /// call.
    pub fn of(def: Contained) -> Result<Definition, SystemException> {
        use DefinitionKind as K;
        let kind = def.def_kind()?;
        let obj = def.object().clone();
        Ok(match kind {
            K::DkModule => Definition::Module(ModuleDef::unchecked_narrow(obj)),
            K::DkConstant => Definition::Constant(ConstantDef::unchecked_narrow(obj)),
            K::DkStruct => Definition::Struct(StructDef::unchecked_narrow(obj)),
            K::DkException => Definition::Exception(ExceptionDef::unchecked_narrow(obj)),
            K::DkUnion => Definition::Union(UnionDef::unchecked_narrow(obj)),
            K::DkEnum => Definition::Enum(EnumDef::unchecked_narrow(obj)),
            K::DkAlias => Definition::Alias(AliasDef::unchecked_narrow(obj)),
            K::DkNative => Definition::Native(NativeDef::unchecked_narrow(obj)),
            K::DkInterface => Definition::Interface(ExtInterfaceDef::unchecked_narrow(obj)),
            K::DkAbstractInterface => {
                Definition::AbstractInterface(ExtAbstractInterfaceDef::unchecked_narrow(obj))
            }
            K::DkLocalInterface => {
                Definition::LocalInterface(ExtLocalInterfaceDef::unchecked_narrow(obj))
            }
            K::DkOperation => Definition::Operation(OperationDef::unchecked_narrow(obj)),
            K::DkAttribute => Definition::Attribute(ExtAttributeDef::unchecked_narrow(obj)),
            K::DkValue => Definition::Value(ExtValueDef::unchecked_narrow(obj)),
            K::DkValueMember => Definition::ValueMember(ValueMemberDef::unchecked_narrow(obj)),
            K::DkValueBox => Definition::ValueBox(ValueBoxDef::unchecked_narrow(obj)),
            k => Definition::Other(k, def),
        })
    }
}
