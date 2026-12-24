use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustorb_cdr::CdrDecode;
use rustorb_giop::{
    AddressingDisposition, AlternateIiopAddress, Body, CancelRequestHeader, CodeSetComponentInfo,
    Ior, LocateRequestHeader, LocateStatus, Message, MessageEncoder, OutMessage, ReplyStatus,
    RequestHeader, RequestParts, ServiceContext, SslSecTrans, SystemExceptionBody,
    TAG_INTERNET_IOP, TAG_MULTIPLE_COMPONENTS, TargetAddress, TargetRef, UnixTrans, Version,
    component_tag, decode_message, response_flags,
};

use crate::connection::{
    Answer, Closed, Connection, EndpointKey, ReplyWait, SendError, Transport, Waiting,
};
use crate::pi::{
    self, ClientEnding, ClientRequest, ClientRequestInfo, DiiParams, Interceptors, sync_scope,
};
use crate::policy;
use crate::server::{Direct, Server, WeakTypedTarget};
use crate::stats::{self, Counter};
use crate::stream::{InStream, OutStream, marshal};
use crate::trace;
use crate::{
    CodeSets, CompletionStatus, Exception, Orb, SystemException, SystemExceptionKind,
    UserException, minor, timeout,
};

/// A reference to a CORBA object, from an IOR.
///
/// Invocations try each IIOP profile of the IOR, and each address in it,
/// until one can be reached. An address of the ORB's own server side is
/// not reached through the network: the request is dispatched on the
/// calling thread. A `LOCATION_FORWARD` reply makes the
/// reference use the forwarded IOR from then on (shared by its clones);
/// when the forwarded object cannot be reached any more, the original IOR
/// is used again.
#[derive(Clone)]
pub struct ObjectRef {
    orb: Orb,
    ior: Arc<Ior>,
    forward: Arc<Mutex<Option<Arc<Ior>>>>,
    /// [`ObjectRef::set_call_timeout`], shared by clones.
    call_timeout: Arc<AtomicU64>,
    /// The `SyncScopePolicy` override, shared by clones.
    sync_scope: Arc<AtomicI32>,
    /// The addresses of the target last called, shared by clones: worked
    /// out of the IOR's profiles once, not for every call.
    targets: Arc<Mutex<Option<Targets>>>,
}

/// The addresses of one IOR, as [`endpoints`] gives them.
struct Targets {
    ior: Arc<Ior>,
    can_tls: bool,
    endpoints: Arc<[Arc<Endpoint>]>,
    /// The servant side of the first endpoint when it is this process,
    /// for [`ObjectRef::call_typed`]: found once, kept while it works.
    local: Option<WeakTypedTarget>,
}

impl fmt::Debug for ObjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectRef")
            .field("type_id", &self.ior.type_id)
            .field("profiles", &self.ior.profiles.len())
            .finish_non_exhaustive()
    }
}

/// `==` is [`ObjectRef::is_equivalent`].
impl PartialEq for ObjectRef {
    fn eq(&self, other: &ObjectRef) -> bool {
        self.is_equivalent(other)
    }
}

type ArgsFn<'a> = dyn Fn(&mut OutStream<'_>) -> Result<(), SystemException> + 'a;

/// The arguments of an [`AsyncRequest`], whose future may move between
/// threads.
type SendArgsFn<'a> = dyn Fn(&mut OutStream<'_>) -> Result<(), SystemException> + Send + Sync + 'a;

/// Writes the `in` and `inout` arguments of a request: either kind of
/// argument function.
trait WriteArgs {
    fn write_args(&self, out: &mut OutStream<'_>) -> Result<(), SystemException>;
}

impl<F> WriteArgs for F
where
    F: Fn(&mut OutStream<'_>) -> Result<(), SystemException> + ?Sized,
{
    fn write_args(&self, out: &mut OutStream<'_>) -> Result<(), SystemException> {
        self(out)
    }
}

impl ObjectRef {
    pub(crate) fn new(orb: Orb, ior: Ior) -> ObjectRef {
        ObjectRef {
            orb,
            ior: Arc::new(ior),
            forward: Arc::new(Mutex::new(None)),
            call_timeout: Arc::new(AtomicU64::new(timeout::UNSET)),
            sync_scope: Arc::new(policy::new_sync_scope_cell(None)),
            targets: Arc::new(Mutex::new(None)),
        }
    }

    /// The addresses of `ior` (the reference's own IOR or the one it is
    /// forwarded to), from the cache when they were worked out before.
    fn targets(&self, ior: &Arc<Ior>) -> Arc<[Arc<Endpoint>]> {
        let can_tls = self.orb.has_tls_client();
        let mut targets = self.targets.lock().unwrap();
        if let Some(t) = &*targets {
            if Arc::ptr_eq(&t.ior, ior) && t.can_tls == can_tls {
                return Arc::clone(&t.endpoints);
            }
        }
        let endpoints: Arc<[Arc<Endpoint>]> =
            endpoints(ior, can_tls).into_iter().map(Arc::new).collect();
        *targets = Some(Targets {
            ior: Arc::clone(ior),
            can_tls,
            endpoints: Arc::clone(&endpoints),
            local: None,
        });
        endpoints
    }

    /// A reference to the same object (sharing its forward) whose call
    /// timeout and sync scope are its own, starting from this one's.
    pub(crate) fn with_own_settings(&self) -> ObjectRef {
        ObjectRef {
            call_timeout: Arc::new(AtomicU64::new(self.call_timeout.load(Ordering::Relaxed))),
            sync_scope: Arc::new(policy::new_sync_scope_cell(self.sync_scope_override())),
            ..self.clone()
        }
    }

    /// The `SyncScopePolicy` override of the reference.
    pub(crate) fn sync_scope_override(&self) -> Option<i16> {
        policy::load_sync_scope(&self.sync_scope)
    }

    /// Sets the `SyncScopePolicy` override of the reference and its clones.
    pub(crate) fn set_sync_scope_override(&self, v: Option<i16>) {
        policy::store_sync_scope(&self.sync_scope, v);
    }

    pub(crate) fn ior_arc(&self) -> Arc<Ior> {
        Arc::clone(&self.ior)
    }

    /// The IOR the reference was created from.
    pub fn ior(&self) -> &Ior {
        &self.ior
    }

    /// The IOR invocations currently go to: the last forwarded one, or the
    /// original.
    pub fn effective_ior(&self) -> Ior {
        (*self.current_target()).clone()
    }

    /// The repository id in the IOR, which may be empty.
    pub fn type_id(&self) -> &str {
        &self.ior.type_id
    }

    /// The ORB the reference belongs to.
    pub fn orb(&self) -> &Orb {
        &self.orb
    }

    /// `CORBA::Object::_is_equivalent`: whether both references have the
    /// same profiles, so they certainly denote the same object. IIOP
    /// profiles count as the same when their host, port and object key
    /// are, however they are encoded: another ORB that passes a reference
    /// on may write its profiles again in its own byte order (the JDK's ORB
    /// does). `false` does not mean they are different objects.
    pub fn is_equivalent(&self, other: &ObjectRef) -> bool {
        Arc::ptr_eq(&self.ior, &other.ior)
            || self.ior.profiles == other.ior.profiles
            || (self.ior.profiles.len() == other.ior.profiles.len()
                && self
                    .ior
                    .profiles
                    .iter()
                    .zip(&other.ior.profiles)
                    .all(|(a, b)| profile_identity(a) == profile_identity(b)))
    }

    /// A hash of the reference that equivalent references
    /// ([`is_equivalent`](ObjectRef::is_equivalent)) share: of the host,
    /// port and object key of IIOP profiles and the bytes of the others.
    pub fn equivalence_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in &self.ior.profiles {
            profile_identity(p).hash(&mut h);
        }
        h.finish()
    }

    /// Starts a request for `operation`.
    pub fn request<'a>(&'a self, operation: &str) -> Request<'a> {
        Request {
            obj: self,
            operation: operation.to_owned(),
            args: None,
            timeout: None,
            dii: None,
        }
    }

    /// Starts a request for `operation` that runs as a future
    /// ([`AsyncRequest`]).
    pub fn request_async<'a>(&'a self, operation: &str) -> AsyncRequest<'a> {
        AsyncRequest {
            obj: self,
            operation: operation.to_owned(),
            args: None,
            timeout: None,
            dii: None,
            slots: None,
        }
    }

    /// Starts a request for `operation` whose reply goes to a callback
    /// ([`CallbackRequest`]): the base of the asynchronous method
    /// invocation (AMI) of the language bindings.
    pub fn request_callback(&self, operation: &str) -> CallbackRequest {
        CallbackRequest {
            obj: self.clone(),
            operation: operation.to_owned(),
            args: None,
            timeout: None,
        }
    }

    /// The slots of the calling thread for a request on this reference,
    /// if its ORB has client interceptors.
    pub(crate) fn request_slots(&self) -> Option<Vec<crate::Any>> {
        request_slots(self)
    }

    /// Sets how long calls on this reference and its clones wait for a
    /// reply: `Some(t)` (where `t` is `None` for no limit) overrides the
    /// ORB's [`call_timeout`](Orb::call_timeout) and the calling thread's
    /// ([`set_thread_call_timeout`](crate::set_thread_call_timeout)), and
    /// `None` unsets it. Like omniORB's `setClientCallTimeout(obj,
    /// millisecs)`. References made from the same IOR by
    /// [`Orb::string_to_object`] do not share it.
    pub fn set_call_timeout(&self, timeout: Option<Option<Duration>>) {
        let v = timeout.map_or(timeout::UNSET, timeout::encode);
        self.call_timeout.store(v, Ordering::Relaxed);
    }

    /// The setting of [`set_call_timeout`](ObjectRef::set_call_timeout).
    pub fn call_timeout(&self) -> Option<Option<Duration>> {
        match self.call_timeout.load(Ordering::Relaxed) {
            timeout::UNSET => None,
            v => Some(timeout::decode(v)),
        }
    }

    /// The timeout of a call on this reference from the calling thread:
    /// the reference's, else the thread's, else the ORB's (the order
    /// omniORB uses).
    pub(crate) fn effective_timeout(&self) -> Option<Duration> {
        self.call_timeout()
            .or_else(timeout::thread_call_timeout)
            .unwrap_or_else(|| self.orb.call_timeout())
    }

    /// `CORBA::Object::_is_a`.
    pub fn is_a(&self, repository_id: &str) -> Result<bool, Exception> {
        let reply = self
            .request("_is_a")
            .args(|out| out.write_string(repository_id))
            .invoke()?;
        Ok(reply.input().read::<bool>()?)
    }

    /// `CORBA::Object::_non_existent`. `OBJECT_NOT_EXIST` from the server
    /// counts as `true`.
    pub fn non_existent(&self) -> Result<bool, Exception> {
        match self.request("_non_existent").invoke() {
            Ok(reply) => Ok(reply.input().read::<bool>()?),
            Err(Exception::System(e)) if e.is(SystemExceptionKind::OBJECT_NOT_EXIST) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// `CORBA::Object::_get_interface`: sends `_interface`, and returns
    /// the target's `InterfaceDef` in its Interface Repository. The
    /// server raises `INTF_REPOS` when it has no repository or the
    /// repository has no entry for the interface. `rustorb_ifr::client`
    /// narrows the result to the typed `InterfaceDef`.
    pub fn get_interface(&self) -> Result<Option<ObjectRef>, Exception> {
        let reply = self.request("_interface").invoke()?;
        Ok(reply.input().read_object()?)
    }

    /// The async form of [`get_interface`](ObjectRef::get_interface).
    pub async fn get_interface_async(&self) -> Result<Option<ObjectRef>, Exception> {
        let reply = self.request_async("_interface").invoke().await?;
        Ok(reply.input().read_object()?)
    }

    /// The async form of [`is_a`](ObjectRef::is_a).
    pub async fn is_a_async(&self, repository_id: &str) -> Result<bool, Exception> {
        let id = repository_id.to_owned();
        let reply = self
            .request_async("_is_a")
            .args(move |out| out.write_string(&id))
            .invoke()
            .await?;
        Ok(reply.input().read::<bool>()?)
    }

    /// The async form of [`non_existent`](ObjectRef::non_existent).
    pub async fn non_existent_async(&self) -> Result<bool, Exception> {
        match self.request_async("_non_existent").invoke().await {
            Ok(reply) => Ok(reply.input().read::<bool>()?),
            Err(Exception::System(e)) if e.is(SystemExceptionKind::OBJECT_NOT_EXIST) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// Sends a `LocateRequest`, following forwards. Returns whether the
    /// server has the object (`OBJECT_HERE`) or not (`UNKNOWN_OBJECT`).
    pub fn locate(&self) -> Result<bool, Exception> {
        let kind = Kind::<ArgsFn<'_>>::Locate;
        let outcome = invoke(self, &kind, self.effective_timeout(), None)?;
        match outcome {
            Outcome::Located(here) => Ok(here),
            Outcome::Reply(_) => unreachable!("a locate request gives a locate outcome"),
        }
    }

    /// The async form of [`locate`](ObjectRef::locate).
    pub fn locate_async(&self) -> impl Future<Output = Result<bool, Exception>> + Send + '_ {
        let timeout = self.effective_timeout();
        self.orb.in_runtime(async move {
            let kind = Kind::<SendArgsFn<'_>>::Locate;
            match invoke_async(self, &kind, timeout, None).await? {
                Outcome::Located(here) => Ok(here),
                Outcome::Reply(_) => unreachable!("a locate request gives a locate outcome"),
            }
        })
    }

    /// `CORBA::Object::validate_connection`: binds the reference with a
    /// `LocateRequest` (following forwards) and returns true. rustorb has
    /// no policy that can forbid a call, so it never returns false. The
    /// failure to bind raises its exception (`TRANSIENT`, `TIMEOUT`...),
    /// and an object the server does not have `OBJECT_NOT_EXIST`.
    pub fn validate_connection(&self) -> Result<bool, Exception> {
        if self.locate()? {
            Ok(true)
        } else {
            Err(SystemException::new(
                SystemExceptionKind::OBJECT_NOT_EXIST,
                minor::NO_SUCH_OBJECT,
                CompletionStatus::No,
            )
            .into())
        }
    }

    /// Calls `operation` on a servant in this process with its arguments
    /// and results in `call`, a record of the generated Rust types, without
    /// CDR (docs/typed-local-calls.md). For generated stubs: they try this
    /// first and make the usual request when it returns `Ok(false)` (the
    /// object is not in this process, interceptors are registered, the POA
    /// or its manager does not let the call run at once on this thread, or
    /// the servant does not take the record). `Err` is an exception the
    /// servant raised.
    #[doc(hidden)]
    pub fn call_typed(
        &self,
        operation: &str,
        call: &mut dyn std::any::Any,
    ) -> Result<bool, SystemException> {
        if self.orb.check_running().is_err() || self.orb.interceptors().is_some() {
            return Ok(false);
        }
        // Kept for the IOR calls go to now: a forward drops it.
        let cached = self
            .targets
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|t| t.local.as_ref().and_then(WeakTypedTarget::upgrade));
        let target = match cached {
            Some(target) => target,
            None => {
                let ior = self.current_target();
                let targets = self.targets(&ior);
                let Some(ep) = targets.first() else {
                    return Ok(false);
                };
                let Some(server) = self.orb.local_server(&ep.host, ep.port, ep.transport) else {
                    return Ok(false);
                };
                let Some(target) = server.typed_target(&ep.object_key) else {
                    return Ok(false);
                };
                self.keep_typed_target(&ior, Some(target.downgrade()));
                target
            }
        };
        let done = target
            .server
            .call_typed(&self.orb, &target.poa, &target.id, operation, call)?;
        if done {
            stats::count(Counter::local_typed);
        } else {
            // Found again on the next call: the POA may have been
            // destroyed, or the object deactivated.
            if let Some(t) = &mut *self.targets.lock().unwrap() {
                t.local = None;
            }
        }
        Ok(done)
    }

    /// Keeps `local` as the typed target of `ior` if calls still go to
    /// `ior` (checked under the forward's lock, which
    /// [`set_forward`](Self::set_forward) takes before it drops the kept
    /// target).
    fn keep_typed_target(&self, ior: &Arc<Ior>, local: Option<WeakTypedTarget>) {
        let forward = self.forward.lock().unwrap();
        if !Arc::ptr_eq(forward.as_ref().unwrap_or(&self.ior), ior) {
            return;
        }
        if let Some(t) = &mut *self.targets.lock().unwrap() {
            if Arc::ptr_eq(&t.ior, ior) {
                t.local = local;
            }
        }
    }

    fn current_target(&self) -> Arc<Ior> {
        match &*self.forward.lock().unwrap() {
            Some(ior) => Arc::clone(ior),
            None => Arc::clone(&self.ior),
        }
    }

    fn set_forward(&self, ior: Option<Arc<Ior>>) {
        *self.forward.lock().unwrap() = ior;
        // The typed target was the old IOR's.
        if let Some(t) = &mut *self.targets.lock().unwrap() {
            t.local = None;
        }
    }
}

/// A request being built: the operation, its arguments, and a timeout.
pub struct Request<'a> {
    obj: &'a ObjectRef,
    operation: String,
    args: Option<Box<ArgsFn<'a>>>,
    /// Set by [`Request::timeout`].
    timeout: Option<Option<Duration>>,
    /// The parameters of a DII request, for the interceptors.
    dii: Option<DiiParams>,
}

impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("operation", &self.operation)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl<'a> Request<'a> {
    /// Sets the function that writes the `in` and `inout` arguments. It may
    /// run more than once, when the request is forwarded or retried.
    pub fn args<F>(mut self, f: F) -> Request<'a>
    where
        F: Fn(&mut OutStream<'_>) -> Result<(), SystemException> + 'a,
    {
        self.args = Some(Box::new(f));
        self
    }

    /// Sets how long this request waits for a reply (`None`: no limit),
    /// overriding the timeouts of the thread, the reference and the ORB
    /// (see [`Orb::set_call_timeout`]).
    pub fn timeout(mut self, timeout: Option<Duration>) -> Request<'a> {
        self.timeout = Some(timeout);
        self
    }

    fn effective_timeout(&self) -> Option<Duration> {
        self.timeout.unwrap_or_else(|| self.obj.effective_timeout())
    }

    /// The DII parameters, for the interceptors.
    pub(crate) fn dii(mut self, params: DiiParams) -> Request<'a> {
        self.dii = Some(params);
        self
    }

    /// Sends the request and waits for the reply.
    pub fn invoke(self) -> Result<Reply, Exception> {
        let kind = Kind::Request {
            operation: &self.operation,
            args: self.args.as_deref(),
            response: true,
            sync: sync_scope::SYNC_WITH_TARGET,
            dii: self.dii.as_ref(),
        };
        let slots = request_slots(self.obj);
        match invoke(self.obj, &kind, self.effective_timeout(), slots)? {
            Outcome::Reply(Some(reply)) => Ok(reply),
            _ => unreachable!("a two-way request gives a reply"),
        }
    }

    /// Sends the request as a oneway call, with no reply. When the call
    /// returns depends on the `Messaging::SyncScopePolicy` of the
    /// reference, the thread or the ORB (`docs/sync-scope.md`): by default
    /// (`SYNC_WITH_TRANSPORT`) once the message is written; with
    /// `SYNC_NONE` before; with `SYNC_WITH_SERVER` or `SYNC_WITH_TARGET`
    /// once the server answers, which may raise the system exceptions of
    /// a two-way call.
    pub fn send_oneway(self) -> Result<(), SystemException> {
        let kind = Kind::Request {
            operation: &self.operation,
            args: self.args.as_deref(),
            response: false,
            sync: self.obj.effective_sync_scope(),
            dii: self.dii.as_ref(),
        };
        let slots = request_slots(self.obj);
        match invoke(self.obj, &kind, self.effective_timeout(), slots) {
            Ok(_) => Ok(()),
            Err(Exception::System(e)) => Err(e),
            Err(Exception::User(_)) => unreachable!("a oneway request has no reply"),
        }
    }
}

/// A request that runs as a future: [`Request`] for async code.
///
/// The future can be polled by any executor, or none in particular: the
/// sockets and timers of the call belong to the ORB's runtime. It does not
/// block the thread that polls it, except that a call to an object of the
/// ORB's own server side runs the servant on an upcall thread and waits
/// for it without blocking. The timeout is taken when
/// [`invoke`](AsyncRequest::invoke) is called, so a timeout of the calling
/// thread ([`set_thread_call_timeout`](crate::set_thread_call_timeout))
/// counts as it does for [`Request`].
pub struct AsyncRequest<'a> {
    obj: &'a ObjectRef,
    operation: String,
    args: Option<Box<SendArgsFn<'a>>>,
    timeout: Option<Option<Duration>>,
    dii: Option<DiiParams>,
    /// The request scope slots, when taken on another thread.
    slots: Option<Option<Vec<crate::Any>>>,
}

impl fmt::Debug for AsyncRequest<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AsyncRequest")
            .field("operation", &self.operation)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl<'a> AsyncRequest<'a> {
    /// [`Request::args`]; the function must be `Send` and `Sync`, as the
    /// future may move between threads.
    pub fn args<F>(mut self, f: F) -> AsyncRequest<'a>
    where
        F: Fn(&mut OutStream<'_>) -> Result<(), SystemException> + Send + Sync + 'a,
    {
        self.args = Some(Box::new(f));
        self
    }

    /// [`Request::timeout`].
    pub fn timeout(mut self, timeout: Option<Duration>) -> AsyncRequest<'a> {
        self.timeout = Some(timeout);
        self
    }

    /// The DII parameters, for the interceptors.
    pub(crate) fn dii(mut self, params: DiiParams) -> AsyncRequest<'a> {
        self.dii = Some(params);
        self
    }

    /// The request scope slots, taken by
    /// [`ObjectRef::request_slots`] on the thread that made the call.
    pub(crate) fn slots(mut self, slots: Option<Vec<crate::Any>>) -> AsyncRequest<'a> {
        self.slots = Some(slots);
        self
    }

    /// Sends the request; the future resolves to the reply.
    pub fn invoke(mut self) -> impl Future<Output = Result<Reply, Exception>> + Send + 'a {
        let timeout = self.timeout.unwrap_or_else(|| self.obj.effective_timeout());
        // The slots of the thread that makes the call.
        let slots = self.slots.take().unwrap_or_else(|| request_slots(self.obj));
        let orb = self.obj.orb.clone();
        orb.in_runtime(async move {
            let kind = Kind::Request {
                operation: &self.operation,
                args: self.args.as_deref(),
                response: true,
                sync: sync_scope::SYNC_WITH_TARGET,
                dii: self.dii.as_ref(),
            };
            match invoke_async(self.obj, &kind, timeout, slots).await? {
                Outcome::Reply(Some(reply)) => Ok(reply),
                _ => unreachable!("a two-way request gives a reply"),
            }
        })
    }

    /// Sends the request as a oneway call; the future resolves when
    /// [`Request::send_oneway`] would return. The sync scope is taken when
    /// this is called, like the timeout.
    pub fn send_oneway(mut self) -> impl Future<Output = Result<(), SystemException>> + Send + 'a {
        let timeout = self.timeout.unwrap_or_else(|| self.obj.effective_timeout());
        let sync = self.obj.effective_sync_scope();
        let slots = self.slots.take().unwrap_or_else(|| request_slots(self.obj));
        let orb = self.obj.orb.clone();
        orb.in_runtime(async move {
            let kind = Kind::Request {
                operation: &self.operation,
                args: self.args.as_deref(),
                response: false,
                sync,
                dii: self.dii.as_ref(),
            };
            match invoke_async(self.obj, &kind, timeout, slots).await {
                Ok(_) => Ok(()),
                Err(Exception::System(e)) => Err(e),
                Err(Exception::User(_)) => unreachable!("a oneway request has no reply"),
            }
        })
    }
}

/// A request that returns at once and hands its reply to a callback: what
/// the `sendc_` operations of AMI (`docs/ami.md`) are built on.
///
/// The request is sent by the ORB's runtime, as [`AsyncRequest`] does,
/// and the callback runs on a thread of the ORB's reply pool, not on the
/// thread that sent it nor on a tokio worker, so it may use the
/// synchronous API (to call a `ReplyHandler`, say). The timeout and the
/// Portable Interceptors' request scope slots are those of the thread
/// that calls [`send`](CallbackRequest::send).
pub struct CallbackRequest {
    obj: ObjectRef,
    operation: String,
    args: Option<Box<SendArgsFn<'static>>>,
    timeout: Option<Option<Duration>>,
}

impl fmt::Debug for CallbackRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallbackRequest")
            .field("operation", &self.operation)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl CallbackRequest {
    /// [`Request::args`]. The function owns what it writes: it runs after
    /// [`send`](CallbackRequest::send) has returned, on the ORB's runtime,
    /// once or more (when the request is forwarded or sent again).
    pub fn args<F>(mut self, f: F) -> CallbackRequest
    where
        F: Fn(&mut OutStream<'_>) -> Result<(), SystemException> + Send + Sync + 'static,
    {
        self.args = Some(Box::new(f));
        self
    }

    /// [`Request::timeout`].
    pub fn timeout(mut self, timeout: Option<Duration>) -> CallbackRequest {
        self.timeout = Some(timeout);
        self
    }

    /// Sends the request without waiting for it. `done` gets the reply or
    /// the exception exactly once, on a thread of the reply pool. Fails
    /// only when the ORB is shut down (`BAD_INV_ORDER`), and then `done`
    /// is not called.
    ///
    /// If the ORB is destroyed or its runtime ends before the reply
    /// arrives, `done` gets the exception of the failed call
    /// (`COMM_FAILURE` or `TRANSIENT`), on the thread that ends it.
    pub fn send<F>(self, done: F) -> Result<(), SystemException>
    where
        F: FnOnce(Result<Reply, Exception>) + Send + 'static,
    {
        let CallbackRequest {
            obj,
            operation,
            args,
            timeout,
        } = self;
        let orb = obj.orb.clone();
        orb.check_running()?;
        let timeout = timeout.unwrap_or_else(|| obj.effective_timeout());
        let slots = request_slots(&obj);
        let pending = PendingReply {
            orb: orb.clone(),
            done: Some(done),
            result: None,
        };
        orb.runtime_handle().spawn(async move {
            let mut pending = pending;
            let request = AsyncRequest {
                obj: &obj,
                operation,
                args: args.map(|a| a as Box<SendArgsFn<'_>>),
                timeout: Some(timeout),
                dii: None,
                slots: Some(slots),
            };
            pending.result = Some(request.invoke().await);
            pending.deliver();
        });
        Ok(())
    }
}

/// The callback of a [`CallbackRequest`] and, once known, its result.
/// Dropped without being delivered (its task or its job dropped by an
/// ending runtime or pool), it calls the callback where it is dropped.
struct PendingReply<F: FnOnce(Result<Reply, Exception>) + Send + 'static> {
    orb: Orb,
    done: Option<F>,
    result: Option<Result<Reply, Exception>>,
}

impl<F: FnOnce(Result<Reply, Exception>) + Send + 'static> PendingReply<F> {
    /// Runs the callback on the reply pool.
    fn deliver(self) {
        let orb = self.orb.clone();
        orb.submit_reply(Box::new(move || drop(self)));
    }
}

impl<F: FnOnce(Result<Reply, Exception>) + Send + 'static> Drop for PendingReply<F> {
    /// Calls the callback: on the reply pool through `deliver`; here when
    /// dropped undelivered (the task or the job was dropped), with
    /// `COMM_FAILURE`, off the threads of a runtime.
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            let result = self.result.take().unwrap_or_else(|| {
                Err(sys(
                    SystemExceptionKind::COMM_FAILURE,
                    0,
                    CompletionStatus::Maybe,
                )
                .into())
            });
            crate::orb::run_reply_job(Box::new(move || done(result)));
        }
    }
}

/// A normal reply: the return value and the `out` and `inout` arguments.
#[derive(Debug, Clone)]
pub struct Reply {
    body: Body,
    code_sets: CodeSets,
    orb: Orb,
}

impl Reply {
    /// A stream over the reply body.
    pub fn input(&self) -> InStream<'_> {
        InStream {
            dec: self.body.decoder(),
            code_sets: self.code_sets,
            orb: Some(&self.orb),
            completed: CompletionStatus::Yes,
            wchar_needs_code_set: false,
            values: Vec::new(),
            typed_values: Vec::new(),
            custom_items: None,
            body: Some(&self.body),
        }
    }

    /// The raw reply body.
    pub fn body(&self) -> &Body {
        &self.body
    }
}

enum Kind<'k, A: ?Sized = ArgsFn<'k>> {
    Request {
        operation: &'k str,
        args: Option<&'k A>,
        /// A two-way request.
        response: bool,
        /// The `Messaging::SyncScope` of a oneway request
        /// (`SYNC_WITH_TARGET` for a two-way one).
        sync: i16,
        dii: Option<&'k DiiParams>,
    },
    Locate,
}

enum Outcome {
    Reply(Option<Reply>),
    Located(bool),
}

enum Attempt {
    Done(Result<Outcome, Exception>),
    /// The request was not processed here; try the next address.
    NotSent(SystemException),
    Forward(Ior),
    Addressing(AddressingDisposition),
    /// The server closed the connection before it processed the request:
    /// send it again to the same address. Only with client interceptors,
    /// which see each sending; without, [`attempt`] sends it again itself.
    Resend,
}

/// One address an object can be reached at.
struct Endpoint {
    profile_index: usize,
    version: Version,
    host: String,
    port: u16,
    /// TCP, TLS (from `TAG_SSL_SEC_TRANS`), or a Unix socket (from
    /// `TAG_OMNIORB_UNIX_TRANS`; `host` is then the socket's path).
    transport: Transport,
    object_key: Vec<u8>,
    code_sets: Option<CodeSetComponentInfo>,
    /// `host`, `port` and `transport`, as the ORB pools connections by.
    key: EndpointKey,
    /// The request headers last written to this address, by operation
    /// ([`RequestPrefix`]): a request with the same header is started
    /// from them, its request id changed.
    prefixes: Mutex<Vec<RequestPrefix>>,
}

/// The message and request header of a GIOP 1.2 request to an
/// [`Endpoint`], addressed by object key, with no service contexts but the
/// code set one: all a later request with the same operation, flags and
/// code sets writes again ([`MessageEncoder::request_from_prefix`]).
struct RequestPrefix {
    operation: Box<str>,
    flags: u8,
    version: Version,
    order: rustorb_cdr::ByteOrder,
    /// The code sets the context announced, `None` without one.
    code_sets: Option<CodeSets>,
    bytes: Box<[u8]>,
}

/// Prefixes kept per address: the operations of one object a program
/// calls in turn.
const PREFIXES: usize = 16;

/// Every IIOP address in `ior` this ORB can use, in order: for each
/// profile, its `giop:unix` sockets on this host (docs/unix-transport.md),
/// then its TLS endpoint if it has one and the ORB can use TLS
/// (docs/ssliop.md), else its own address and its alternate addresses.
/// A port of 0 is no address.
fn endpoints(ior: &Ior, can_tls: bool) -> Vec<Endpoint> {
    #[cfg(unix)]
    let local_host = Some(crate::unix::host());
    #[cfg(not(unix))]
    let local_host: Option<&str> = None;
    let shared: Vec<_> = ior
        .profiles
        .iter()
        .filter(|p| p.tag == TAG_MULTIPLE_COMPONENTS)
        .filter_map(|p| p.multiple_components().ok())
        .flatten()
        .collect();
    let mut out = Vec::new();
    for (index, profile) in ior.profiles.iter().enumerate() {
        if profile.tag != TAG_INTERNET_IOP {
            continue;
        }
        let Ok(iiop) = profile.iiop() else { continue };
        if iiop.version.major != 1 {
            continue;
        }
        // IIOP 1.0 profiles have no components of their own; they use
        // those of the TAG_MULTIPLE_COMPONENTS profile.
        let components = if iiop.version.minor == 0 {
            &shared
        } else {
            &iiop.components
        };
        let code_sets = components
            .iter()
            .find(|c| c.tag == component_tag::CODE_SETS)
            .and_then(|c| CodeSetComponentInfo::from_component(c).ok());
        let ssl = components
            .iter()
            .find(|c| c.tag == component_tag::SSL_SEC_TRANS)
            .and_then(|c| SslSecTrans::from_component(c).ok());
        let mut addrs = Vec::new();
        if let Some(local_host) = local_host {
            // Only sockets on this host can be reached; the host name is
            // compared like omniORB does (seen from outside).
            addrs.extend(
                components
                    .iter()
                    .filter(|c| c.tag == component_tag::OMNIORB_UNIX_TRANS)
                    .filter_map(|c| UnixTrans::from_component(c).ok())
                    .filter(|u| !u.path.is_empty() && u.host.eq_ignore_ascii_case(local_host))
                    .map(|u| (u.path, 0, Transport::Unix)),
            );
        }
        if let (Some(ssl), true) = (ssl, can_tls) {
            // Not unprotected instead, should the TLS endpoint fail.
            addrs.push((iiop.host.clone(), ssl.port, Transport::Tls));
        } else {
            addrs.push((iiop.host.clone(), iiop.port, Transport::Tcp));
            addrs.extend(
                components
                    .iter()
                    .filter(|c| c.tag == component_tag::ALTERNATE_IIOP_ADDRESS)
                    .filter_map(|c| AlternateIiopAddress::from_component(c).ok())
                    .map(|a| (a.host, a.port, Transport::Tcp)),
            );
        }
        for (host, port, transport) in addrs {
            if port == 0 && transport != Transport::Unix {
                continue;
            }
            out.push(Endpoint {
                profile_index: index,
                version: iiop.version,
                key: (host.clone(), port, transport),
                host,
                port,
                transport,
                object_key: iiop.object_key.clone(),
                code_sets: code_sets.clone(),
                prefixes: Mutex::new(Vec::new()),
            });
        }
    }
    out
}

fn sys(kind: SystemExceptionKind, minor: u32, completed: CompletionStatus) -> SystemException {
    SystemException::new(kind, minor, completed)
}

/// The walk of a call over the addresses of its target, the forwards and
/// the addressing modes; the same for blocking and async calls.
struct Walk<'o> {
    obj: &'o ObjectRef,
    max_hops: u32,
    hops: u32,
    ior: Arc<Ior>,
    disposition: AddressingDisposition,
    endpoints: Arc<[Arc<Endpoint>]>,
    /// The next of `endpoints` to try.
    at: usize,
    /// Why the addresses tried so far could not be used; `None` for [`no_usable_profile`], made only when needed (an
    /// exception allocates).
    last: Option<SystemException>,
    /// The target was just set (and is still to be checked for nil).
    fresh: bool,
}

enum Step {
    Try(Arc<Endpoint>),
    Done(Result<Outcome, Exception>),
}

impl<'o> Walk<'o> {
    fn new(obj: &'o ObjectRef) -> Walk<'o> {
        let ior = obj.current_target();
        Walk {
            obj,
            max_hops: obj.orb.inner.options.max_forwards,
            hops: 0,
            endpoints: obj.targets(&ior),
            ior,
            disposition: AddressingDisposition::Key,
            at: 0,
            last: None,
            fresh: true,
        }
    }

    fn retarget(&mut self, ior: Arc<Ior>) {
        self.endpoints = self.obj.targets(&ior);
        self.at = 0;
        self.ior = ior;
        self.last = None;
        self.fresh = true;
    }

    /// The next address to try, or the end of the call.
    fn next(&mut self) -> Step {
        loop {
            if std::mem::take(&mut self.fresh) && self.ior.is_nil() {
                return Step::Done(Err(sys(
                    SystemExceptionKind::INV_OBJREF,
                    0,
                    CompletionStatus::No,
                )
                .into()));
            }
            if let Some(ep) = self.endpoints.get(self.at) {
                self.at += 1;
                return Step::Try(Arc::clone(ep));
            }
            // Nothing could be reached. A forwarded target falls back to
            // the original reference.
            if !Arc::ptr_eq(&self.ior, &self.obj.ior) {
                self.hops += 1;
                if self.hops <= self.max_hops {
                    self.obj.set_forward(None);
                    self.disposition = AddressingDisposition::Key;
                    self.retarget(Arc::clone(&self.obj.ior));
                    continue;
                }
            }
            let last = self.last.clone().unwrap_or_else(no_usable_profile);
            return Step::Done(Err(last.into()));
        }
    }

    /// Takes in the attempt at the address [`next`](Walk::next) gave:
    /// `Some` ends the call.
    fn record(&mut self, attempt: Attempt) -> Option<Result<Outcome, Exception>> {
        match attempt {
            Attempt::Done(result) => Some(result),
            Attempt::NotSent(e) => {
                self.last = Some(e);
                None
            }
            // The caller sends again; here only after too many tries.
            Attempt::Resend => {
                self.last = Some(sys(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No));
                None
            }
            Attempt::Forward(next) => {
                trace::info!("LOCATION_FORWARD to {}", trace::IorSummary(&next));
                self.hops += 1;
                if self.hops > self.max_hops {
                    return Some(Err(sys(
                        SystemExceptionKind::TRANSIENT,
                        0,
                        CompletionStatus::No,
                    )
                    .into()));
                }
                let next = Arc::new(next);
                self.obj.set_forward(Some(Arc::clone(&next)));
                self.disposition = AddressingDisposition::Key;
                self.retarget(next);
                None
            }
            Attempt::Addressing(wanted) => {
                trace::debug!("NEEDS_ADDRESSING_MODE: {wanted:?}");
                self.hops += 1;
                if self.hops > self.max_hops || wanted == self.disposition {
                    return Some(Err(sys(
                        SystemExceptionKind::MARSHAL,
                        0,
                        CompletionStatus::No,
                    )
                    .into()));
                }
                self.disposition = wanted;
                self.retarget(Arc::clone(&self.ior));
                None
            }
        }
    }
}

fn no_usable_profile() -> SystemException {
    sys(
        SystemExceptionKind::TRANSIENT,
        minor::NO_USABLE_PROFILE,
        CompletionStatus::No,
    )
}

/// The slots of the calling thread for a request on `obj`, if its ORB has
/// client interceptors.
fn request_slots(obj: &ObjectRef) -> Option<Vec<crate::Any>> {
    obj.orb
        .interceptors()
        .filter(|pi| pi.has_client())
        .map(|pi| pi::thread_slots(&pi))
}

/// The client interceptors of a call, with the request scope slots.
struct ClientPi {
    pi: Arc<Interceptors>,
    slots: Vec<crate::Any>,
}

impl ClientPi {
    fn new<A: ?Sized>(
        obj: &ObjectRef,
        kind: &Kind<'_, A>,
        slots: Option<Vec<crate::Any>>,
    ) -> Option<ClientPi> {
        if !matches!(kind, Kind::Request { .. }) {
            return None;
        }
        let slots = slots?;
        let pi = obj.orb.interceptors().filter(|pi| pi.has_client())?;
        Some(ClientPi { pi, slots })
    }

    /// The information of an attempt at `ep`, and `send_request`. `Err`
    /// ends the attempt before anything is sent.
    fn start<'i, A: ?Sized>(
        &self,
        obj: &'i ObjectRef,
        kind: &Kind<'i, A>,
        ior: &Arc<Ior>,
        ep: &Endpoint,
        timeout: Option<Duration>,
    ) -> Result<ClientRequestInfo<'i>, Attempt> {
        let Kind::Request {
            operation,
            response,
            sync,
            dii,
            ..
        } = *kind
        else {
            unreachable!("interceptors only see requests");
        };
        let info = ClientRequestInfo::new(
            &self.pi,
            ClientRequest {
                operation,
                response_expected: response,
                sync_scope: sync,
                target: obj,
                effective: Arc::clone(ior),
                profile_index: Some(ep.profile_index),
                timeout,
                slots: self.slots.clone(),
                dii,
            },
        );
        match pi::send_request(&self.pi, &info) {
            Ok(()) => Ok(info),
            Err(ending) => Err(from_ending(ending, None, None)),
        }
    }

    /// Runs the ending points for `attempt`, and returns the attempt as
    /// they leave it.
    fn finish(
        &self,
        orb: &Orb,
        info: &ClientRequestInfo<'_>,
        attempt: Attempt,
        reply_contexts: Vec<ServiceContext>,
    ) -> Attempt {
        info.set_reply_contexts(reply_contexts);
        let mut not_sent = None;
        let mut addressing = None;
        let ending = match attempt {
            Attempt::Done(Ok(Outcome::Reply(Some(reply)))) => ClientEnding::Reply(reply),
            Attempt::Done(Ok(Outcome::Reply(None))) => ClientEnding::Oneway,
            Attempt::Done(Ok(Outcome::Located(_))) => return attempt,
            Attempt::Done(Err(e)) => ClientEnding::Exception(e),
            Attempt::NotSent(e) => {
                not_sent = Some(e.clone());
                ClientEnding::Exception(Exception::System(e))
            }
            Attempt::Forward(ior) => ClientEnding::Forward(ObjectRef::new(orb.clone(), ior)),
            Attempt::Addressing(d) => {
                addressing = Some(d);
                ClientEnding::Retry
            }
            Attempt::Resend => ClientEnding::Retry,
        };
        from_ending(pi::receive(&self.pi, info, ending), not_sent, addressing)
    }
}

/// The attempt an interception ended with. An exception that is still the
/// one of an attempt that sent nothing (`not_sent`) lets the call go on to
/// the next address; a retry is the one the ORB was about to make.
fn from_ending(
    ending: ClientEnding,
    not_sent: Option<SystemException>,
    addressing: Option<AddressingDisposition>,
) -> Attempt {
    match ending {
        ClientEnding::Reply(reply) => Attempt::Done(Ok(Outcome::Reply(Some(reply)))),
        ClientEnding::Oneway => Attempt::Done(Ok(Outcome::Reply(None))),
        ClientEnding::Exception(Exception::System(e)) if not_sent.as_ref() == Some(&e) => {
            Attempt::NotSent(e)
        }
        ClientEnding::Exception(e) => Attempt::Done(Err(e)),
        ClientEnding::Forward(to) => Attempt::Forward(to.ior().clone()),
        ClientEnding::Retry => match addressing {
            Some(d) => Attempt::Addressing(d),
            None => Attempt::Resend,
        },
    }
}

fn invoke<A: WriteArgs + ?Sized>(
    obj: &ObjectRef,
    kind: &Kind<'_, A>,
    timeout: Option<Duration>,
    slots: Option<Vec<crate::Any>>,
) -> Result<Outcome, Exception> {
    let orb = &obj.orb;
    orb.check_running()?;
    // The timeout covers the whole call: connecting, forwards and the
    // wait for the reply.
    let deadline = timeout.map(|t| Instant::now() + t);
    let pi = ClientPi::new(obj, kind, slots);
    let mut walk = Walk::new(obj);
    let mut again: Option<(Arc<Endpoint>, usize)> = None;
    loop {
        let (ep, resent) = match again.take() {
            Some(again) => again,
            None => match walk.next() {
                Step::Try(ep) => (ep, 0),
                Step::Done(result) => return traced(kind, result),
            },
        };
        let (ior, disposition) = (Arc::clone(&walk.ior), walk.disposition);
        let info = match &pi {
            Some(pi) => match pi.start(obj, kind, &ior, &ep, timeout) {
                Ok(info) => Some(info),
                Err(done) => {
                    if let Some(result) = walk.record(done) {
                        return traced(kind, result);
                    }
                    continue;
                }
            },
            None => None,
        };
        let contexts = info
            .as_ref()
            .map(|i| i.take_request_contexts())
            .unwrap_or_default();
        let mut reply_contexts = Vec::new();
        let mut attempt = match orb.local_server(&ep.host, ep.port, ep.transport) {
            Some(server) => {
                match local_call(orb, &ior, &ep, kind, deadline, disposition, &contexts) {
                    Ok(call) => {
                        let result = call.run(&server);
                        local_outcome(orb, result, &mut reply_contexts)
                    }
                    Err(done) => done,
                }
            }
            None => {
                // Pinned where it is made: the future is large, and moving
                // it into `block_on` showed up in the profile of a call.
                let fut = std::pin::pin!(attempt(
                    orb,
                    &ior,
                    &ep,
                    kind,
                    Exchange {
                        deadline,
                        disposition,
                        own_thread: true,
                        resend: info.is_none(),
                        contexts: &contexts,
                        reply_contexts: &mut reply_contexts,
                        want_reply_contexts: info.is_some(),
                    },
                ));
                orb.block_on(fut)?
            }
        };
        attempt = without_reply(kind, attempt);
        if let (Some(pi), Some(info)) = (&pi, &info) {
            attempt = pi.finish(orb, info, attempt, reply_contexts);
        }
        if let Attempt::Resend = attempt {
            if resent + 1 < CLOSED_ATTEMPTS {
                again = Some((ep, resent + 1));
                continue;
            }
            attempt =
                Attempt::NotSent(sys(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No));
        }
        if let Some(result) = walk.record(attempt) {
            return traced(kind, result);
        }
    }
}

/// What one attempt sends besides the request, and what it brings back.
struct Exchange<'x> {
    deadline: Option<Instant>,
    disposition: AddressingDisposition,
    /// The caller is a thread of its own (a blocking call), which may
    /// block reading the reply.
    own_thread: bool,
    /// Send the request again after a `CloseConnection` (no client
    /// interceptors): else the attempt ends with [`Attempt::Resend`].
    resend: bool,
    /// The service contexts of the interceptors.
    contexts: &'x [ServiceContext],
    /// The service contexts of the reply.
    reply_contexts: &'x mut Vec<ServiceContext>,
    /// Whether anything reads `reply_contexts` (client interceptors).
    want_reply_contexts: bool,
}

/// [`invoke`] as a future, run inside the ORB's runtime
/// ([`Orb::in_runtime`]). A call to the ORB's own server side runs on an
/// upcall thread.
async fn invoke_async<A: WriteArgs + ?Sized>(
    obj: &ObjectRef,
    kind: &Kind<'_, A>,
    timeout: Option<Duration>,
    slots: Option<Vec<crate::Any>>,
) -> Result<Outcome, Exception> {
    let orb = &obj.orb;
    orb.check_running()?;
    let deadline = timeout.map(|t| Instant::now() + t);
    let pi = ClientPi::new(obj, kind, slots);
    let mut walk = Walk::new(obj);
    let mut again: Option<(Arc<Endpoint>, usize)> = None;
    loop {
        let (ep, resent) = match again.take() {
            Some(again) => again,
            None => match walk.next() {
                Step::Try(ep) => (ep, 0),
                Step::Done(result) => return traced(kind, result),
            },
        };
        let (ior, disposition) = (Arc::clone(&walk.ior), walk.disposition);
        let info = match &pi {
            Some(pi) => match pi.start(obj, kind, &ior, &ep, timeout) {
                Ok(info) => Some(info),
                Err(done) => {
                    if let Some(result) = walk.record(done) {
                        return traced(kind, result);
                    }
                    continue;
                }
            },
            None => None,
        };
        let contexts = info
            .as_ref()
            .map(|i| i.take_request_contexts())
            .unwrap_or_default();
        let mut reply_contexts = Vec::new();
        let mut attempt = match orb.local_server(&ep.host, ep.port, ep.transport) {
            Some(server) => {
                match local_call(orb, &ior, &ep, kind, deadline, disposition, &contexts) {
                    Ok(call) => {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        let on_pool = Arc::clone(&server);
                        let call = call.into_owned();
                        server.submit(Box::new(move || {
                            let _ = tx.send(call.run(&on_pool));
                        }));
                        // The pool is gone when the ORB is being destroyed.
                        let gone =
                            || Err(sys(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No));
                        // The call timeout holds as for a remote object: the
                        // servant may still be running when it passes.
                        let result = match deadline {
                            Some(at) => match tokio::time::timeout_at(at.into(), rx).await {
                                Ok(r) => r.unwrap_or_else(|_| gone()),
                                Err(_) => Err(sys(
                                    SystemExceptionKind::TIMEOUT,
                                    0,
                                    CompletionStatus::Maybe,
                                )),
                            },
                            None => rx.await.unwrap_or_else(|_| gone()),
                        };
                        local_outcome(orb, result, &mut reply_contexts)
                    }
                    Err(done) => done,
                }
            }
            None => {
                attempt(
                    orb,
                    &ior,
                    &ep,
                    kind,
                    Exchange {
                        deadline,
                        disposition,
                        own_thread: false,
                        resend: info.is_none(),
                        contexts: &contexts,
                        reply_contexts: &mut reply_contexts,
                        want_reply_contexts: info.is_some(),
                    },
                )
                .await
            }
        };
        attempt = without_reply(kind, attempt);
        if let (Some(pi), Some(info)) = (&pi, &info) {
            attempt = pi.finish(orb, info, attempt, reply_contexts);
        }
        if let Attempt::Resend = attempt {
            if resent + 1 < CLOSED_ATTEMPTS {
                again = Some((ep, resent + 1));
                continue;
            }
            attempt =
                Attempt::NotSent(sys(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No));
        }
        if let Some(result) = walk.record(attempt) {
            return traced(kind, result);
        }
    }
}

/// The end of a call, with a trace line for a system exception.
fn traced<A: WriteArgs + ?Sized>(
    kind: &Kind<'_, A>,
    result: Result<Outcome, Exception>,
) -> Result<Outcome, Exception> {
    if let Err(Exception::System(e)) = &result {
        trace::debug!("{} raised {e}", KindName(kind));
    }
    result
}

/// What a call is in trace lines: `request "op"` or `LocateRequest`.
struct KindName<'a, 'k, A: ?Sized>(&'a Kind<'k, A>);

impl<A: ?Sized> fmt::Display for KindName<'_, '_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Kind::Request { operation, .. } => write!(f, "request {operation:?}"),
            Kind::Locate => f.write_str("LocateRequest"),
        }
    }
}

/// How long a `CancelRequest` after a timeout may take to go out.
const CANCEL_SEND_TIME: Duration = Duration::from_millis(100);

/// How many times one endpoint is tried when its connections close
/// before the reply: a request left without a reply by `CloseConnection`
/// was not processed, and a connection the server (or this ORB) chose to
/// close as idle may close under a request sent at the same moment.
/// Each further connection the ORB may hold to the endpoint
/// (`-ORBmaxConnectionsPerServer`) adds one.
const CLOSED_ATTEMPTS: usize = 4;

/// Sends the request to one endpoint. A `CloseConnection` before the reply
/// means the server did not process it, so it is sent again on a new
/// connection, up to [`CLOSED_ATTEMPTS`] times in all.
///
/// With `own_thread`, the caller is a thread of its own (a blocking call),
/// which may block reading the reply.
async fn attempt<A: WriteArgs + ?Sized>(
    orb: &Orb,
    ior: &Ior,
    ep: &Endpoint,
    kind: &Kind<'_, A>,
    mut x: Exchange<'_>,
) -> Attempt {
    let deadline = x.deadline;
    for _ in 0..CLOSED_ATTEMPTS + orb.max_connections_per_server() - 1 {
        let conn = match orb.connection(&ep.key, deadline).await {
            Ok(conn) => conn,
            // Out of time: the other addresses are not tried.
            Err(e) if e.is(SystemExceptionKind::TIMEOUT) => return Attempt::Done(Err(e.into())),
            Err(e) => return Attempt::NotSent(e),
        };
        match attempt_on(orb, &conn, ior, ep, kind, &mut x).await {
            Ok(done) => return done,
            Err(Closed::Orderly) => {
                orb.closed_by_server(&conn);
                if !x.resend {
                    return Attempt::Resend;
                }
            }
            Err(Closed::Failed(_)) => {
                orb.discard(&conn);
                return Attempt::Done(Err(sys(
                    SystemExceptionKind::COMM_FAILURE,
                    0,
                    CompletionStatus::Maybe,
                )
                .into()));
            }
        }
    }
    Attempt::NotSent(sys(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No))
}

/// `Err(Closed::Orderly)` asks for a retry on a new connection;
/// `Err(Closed::Failed)` after the request was sent is `COMM_FAILURE`.
async fn attempt_on<A: WriteArgs + ?Sized>(
    orb: &Orb,
    conn: &Arc<Connection>,
    ior: &Ior,
    ep: &Endpoint,
    kind: &Kind<'_, A>,
    x: &mut Exchange<'_>,
) -> Result<Attempt, Closed> {
    let (deadline, disposition, own_thread) = (x.deadline, x.disposition, x.own_thread);
    let options = &orb.inner.options;
    let order = options.byte_order;
    let version = ep.version.min(options.max_giop_version);
    // Code sets: negotiated from the IOR for GIOP 1.1 and later, fixed for
    // the connection by its first request, and announced in every request.
    let (code_sets, code_set_context) = match (&ep.code_sets, version >= Version::V1_1) {
        (Some(info), true) => {
            let proposed = match conn.code_sets() {
                Some(cs) => cs,
                None => match CodeSets::negotiate(info) {
                    Ok(cs) => cs,
                    Err(e) => return Ok(Attempt::Done(Err(e.into()))),
                },
            };
            let cs = conn.claim_code_sets(proposed);
            (cs, Some(conn.code_set_context(cs, order)))
        }
        _ => (CodeSets::DEFAULT, None),
    };
    // Bidirectional GIOP: the first GIOP 1.2 request offers the connection.
    let bidir = (version >= Version::V1_2 && matches!(kind, Kind::Request { .. }))
        .then(|| conn.bidir_context())
        .flatten();
    let offer = bidir.is_some();
    let contexts: [&[ServiceContext]; 3] = [
        code_set_context
            .as_deref()
            .map(std::slice::from_ref)
            .unwrap_or(&[]),
        x.contexts,
        bidir.map(std::slice::from_ref).unwrap_or(&[]),
    ];

    let request_id = conn.next_request_id();
    let flags = flags_of(kind);
    // A reply comes to a two-way request, and to a oneway one sent with
    // SYNC_WITH_SERVER or SYNC_WITH_TARGET.
    let response = flags & 0x01 != 0;
    // SYNC_NONE: the call returns before the request is written.
    let detached = matches!(
        kind,
        Kind::Request {
            response: false,
            sync: sync_scope::SYNC_NONE,
            ..
        }
    );
    let msg = match kind {
        Kind::Request {
            operation, args, ..
        } => {
            let header = RequestParts {
                request_id,
                response_flags: flags,
                target: target_ref(ior, ep, version, disposition),
                operation,
                service_context: &contexts,
                requesting_principal: &[],
            };
            // The header of the last such request, if this one has the same
            // (most do: same object, operation and connection settings).
            let reuse = (version >= Version::V1_2
                && disposition == AddressingDisposition::Key
                && x.contexts.is_empty()
                && bidir.is_none())
            .then(|| {
                (
                    *operation,
                    flags,
                    version,
                    order,
                    code_set_context.is_some().then_some(code_sets),
                )
            });
            match encode_request_reusing(ep, reuse, version, order, &header, *args, code_sets) {
                Ok(msg) if msg.len() > options.max_message_size => {
                    trace::warning!(
                        "request {operation:?} of {} bytes is over the largest GIOP message \
                         ({} bytes, -ORBgiopMaxMsgSize): not sent",
                        msg.len(),
                        options.max_message_size
                    );
                    return Ok(Attempt::Done(Err(sys(
                        SystemExceptionKind::MARSHAL,
                        0,
                        CompletionStatus::No,
                    )
                    .into())));
                }
                Ok(msg) if options.fragment_size > 0 => msg.fragment(options.fragment_size),
                Ok(msg) => msg,
                Err(e) => return Ok(Attempt::Done(Err(e))),
            }
        }
        Kind::Locate => match MessageEncoder::locate_request(
            version,
            order,
            &LocateRequestHeader {
                request_id,
                target: target_address(ior, ep, version, disposition),
            },
        ) {
            Ok(msg) => msg.into(),
            Err(_) => {
                return Ok(Attempt::Done(Err(sys(
                    SystemExceptionKind::MARSHAL,
                    0,
                    CompletionStatus::No,
                )
                .into())));
            }
        },
    };

    trace::debug!(
        "{} (id {request_id}{}) to {}:{}, GIOP {}.{}",
        KindName(kind),
        OnewayNote(kind),
        ep.host,
        ep.port,
        version.major,
        version.minor
    );
    let waiting = if response {
        // A blocking call reads its reply on its own thread, mostly, and
        // needs no channel for it.
        match conn.expect_reply(request_id, own_thread) {
            Ok(waiting) => Some(waiting),
            Err(Closed::Orderly) => return Err(Closed::Orderly),
            // The connection broke before anything was sent: not processed.
            Err(Closed::Failed(_)) => {
                orb.discard(conn);
                return Ok(Attempt::NotSent(sys(
                    SystemExceptionKind::COMM_FAILURE,
                    0,
                    CompletionStatus::No,
                )));
            }
        }
    } else {
        None
    };
    if detached {
        // The request goes out on the ORB's runtime after the call has
        // returned; a failure is only traced.
        let (orb, conn) = (orb.clone(), Arc::clone(conn));
        orb.inner.handle.clone().spawn(async move {
            match conn.send(&msg, deadline).await {
                Ok(()) if offer => conn.offered(),
                Ok(()) => {}
                Err(e) => {
                    trace::debug!("oneway request (id {request_id}, SYNC_NONE) not sent: {e:?}");
                    if matches!(e, SendError::Failed) || !conn.is_usable() {
                        orb.discard(&conn);
                    }
                }
            }
        });
        return Ok(Attempt::Done(Ok(Outcome::Reply(None))));
    }
    match conn.send(&msg, deadline).await {
        Ok(()) if offer => conn.offered(),
        Ok(()) => {}
        // Out of time before the whole request went out (a peer that
        // stopped reading, say): the server did not get it.
        Err(SendError::TimedOut) => {
            conn.forget(request_id);
            if !conn.is_usable() {
                orb.discard(conn);
            }
            return Ok(Attempt::Done(Err(sys(
                SystemExceptionKind::TIMEOUT,
                0,
                CompletionStatus::No,
            )
            .into())));
        }
        // Chosen to close as idle just now: nothing was written.
        Err(SendError::Closing) => {
            conn.forget(request_id);
            return Err(Closed::Orderly);
        }
        Err(SendError::Failed) => {
            conn.forget(request_id);
            orb.discard(conn);
            return Ok(Attempt::NotSent(sys(
                SystemExceptionKind::COMM_FAILURE,
                0,
                CompletionStatus::No,
            )));
        }
    }
    // Written: its buffer goes to the next message on this thread.
    msg.recycle();
    let Some(waiting) = waiting else {
        return Ok(Attempt::Done(Ok(Outcome::Reply(None))));
    };

    // A blocking call runs on the caller's own thread (`Orb::block_on`),
    // which may block reading the reply.
    let here = if matches!(waiting, Waiting::Here) {
        let keep = (!options.follow_linger.is_zero()).then_some(&orb.inner.lag);
        conn.read_reply_here(request_id, deadline, keep)
    } else {
        None
    };
    let delivered = match here {
        Some(Some(message)) => {
            stats::count(Counter::replies_read_here);
            Some(Ok(Ok(message)))
        }
        Some(None) => None,
        None => {
            stats::count(Counter::replies_from_task);
            // Another caller may keep the reading after its reply.
            conn.resume();
            // The reply, if it came already, or the channel to wait on.
            let rx = match waiting {
                Waiting::Channel(rx) => Ok(rx),
                Waiting::Here => match conn.wait_reply(request_id) {
                    ReplyWait::Ready(delivery) => Err(delivery),
                    ReplyWait::Channel(rx) => Ok(rx),
                },
            };
            match rx {
                Err(delivery) => Some(Ok(delivery)),
                Ok(rx) => match deadline {
                    Some(at) => tokio::time::timeout_at(at.into(), rx).await.ok(),
                    None => Some(rx.await),
                },
            }
        }
    };
    let delivered = match delivered {
        Some(delivered) => delivered,
        None => {
            trace::debug!("{} (id {request_id}) timed out", KindName(kind));
            conn.forget(request_id);
            if let Ok(cancel) =
                MessageEncoder::cancel_request(version, order, &CancelRequestHeader { request_id })
            {
                // The caller is out of time already, and the connection
                // may be the reason: a short wait at most.
                let at = Instant::now() + CANCEL_SEND_TIME;
                let _ = conn.send(&cancel.into(), Some(at)).await;
            }
            return Ok(Attempt::Done(Err(sys(
                SystemExceptionKind::TIMEOUT,
                0,
                CompletionStatus::Maybe,
            )
            .into())));
        }
    };
    let message = match delivered {
        Ok(Ok(message)) => message,
        Ok(Err(closed)) => return Err(closed),
        Err(_) => return Err(Closed::Failed("reply channel dropped".into())),
    };
    Ok(match message {
        Answer::Reply(view, body) => {
            if !matches!(kind, Kind::Request { .. }) {
                return Err(Closed::Failed("Reply to a LocateRequest".into()));
            }
            let status = view.reply_status();
            // Decoded only for the client interceptors, the one reader.
            if x.want_reply_contexts && view.has_service_contexts() {
                *x.reply_contexts = view.into_service_contexts();
            }
            trace::debug!("reply to {} (id {request_id}): {status:?}", KindName(kind));
            reply_outcome(orb, status, body, code_sets)
        }
        Answer::LocateReply(header, body) => {
            if !matches!(kind, Kind::Locate) {
                return Err(Closed::Failed("LocateReply to a Request".into()));
            }
            trace::debug!("LocateReply (id {request_id}): {:?}", header.locate_status);
            locate_outcome(header.locate_status, &body)
        }
    })
}

/// How a request names its target, in the addressing disposition the
/// server asked for (GIOP 1.2), or by object key.
fn target_address(
    ior: &Ior,
    ep: &Endpoint,
    version: Version,
    disposition: AddressingDisposition,
) -> TargetAddress {
    if version < Version::V1_2 {
        return TargetAddress::Key(ep.object_key.clone());
    }
    match disposition {
        AddressingDisposition::Key => TargetAddress::Key(ep.object_key.clone()),
        AddressingDisposition::Profile => {
            TargetAddress::Profile(ior.profiles[ep.profile_index].clone())
        }
        AddressingDisposition::Reference => TargetAddress::Reference {
            selected_profile_index: ep.profile_index as u32,
            ior: ior.clone(),
        },
    }
}

/// [`target_address`], borrowed from `ior` and `ep`.
fn target_ref<'a>(
    ior: &'a Ior,
    ep: &'a Endpoint,
    version: Version,
    disposition: AddressingDisposition,
) -> TargetRef<'a> {
    if version < Version::V1_2 {
        return TargetRef::Key(&ep.object_key);
    }
    match disposition {
        AddressingDisposition::Key => TargetRef::Key(&ep.object_key),
        AddressingDisposition::Profile => TargetRef::Profile(&ior.profiles[ep.profile_index]),
        AddressingDisposition::Reference => TargetRef::Reference {
            selected_profile_index: ep.profile_index as u32,
            ior,
        },
    }
}

/// The `response_flags` of a request: `SYNC_WITH_TARGET` for a two-way
/// request; for a oneway one, the flags of its sync scope (the
/// `RequestHeader` of GIOP 1.2). GIOP 1.0 and 1.1 send `response_expected`
/// for the low bit.
fn flags_of<A: ?Sized>(kind: &Kind<'_, A>) -> u8 {
    match *kind {
        Kind::Request { response: true, .. } | Kind::Locate => response_flags::SYNC_WITH_TARGET,
        Kind::Request { sync, .. } => match sync {
            sync_scope::SYNC_WITH_TARGET => response_flags::SYNC_WITH_TARGET,
            sync_scope::SYNC_WITH_SERVER => response_flags::SYNC_WITH_SERVER,
            _ => response_flags::NONE,
        },
    }
}

/// `, oneway` and its sync scope in trace lines, for a oneway request.
struct OnewayNote<'a, 'k, A: ?Sized>(&'a Kind<'k, A>);

impl<A: ?Sized> fmt::Display for OnewayNote<'_, '_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self.0 {
            Kind::Request {
                response: false,
                sync,
                ..
            } => {
                let name = match sync {
                    sync_scope::SYNC_NONE => "SYNC_NONE",
                    sync_scope::SYNC_WITH_SERVER => "SYNC_WITH_SERVER",
                    sync_scope::SYNC_WITH_TARGET => "SYNC_WITH_TARGET",
                    _ => "SYNC_WITH_TRANSPORT",
                };
                write!(f, ", oneway {name}")
            }
            _ => Ok(()),
        }
    }
}

/// A oneway request answered by the server (`SYNC_WITH_SERVER`,
/// `SYNC_WITH_TARGET`) ends as one without a reply: the reply has no body,
/// and the interceptors see `receive_other` as for any oneway request.
fn without_reply<A: ?Sized>(kind: &Kind<'_, A>, attempt: Attempt) -> Attempt {
    match (kind, attempt) {
        (
            Kind::Request {
                response: false, ..
            },
            Attempt::Done(Ok(Outcome::Reply(Some(_)))),
        ) => Attempt::Done(Ok(Outcome::Reply(None))),
        (_, attempt) => attempt,
    }
}

/// The whole `Request` message, with the arguments `args` writes.
/// [`encode_request`], starting from the request header kept in `ep` for
/// `reuse` (operation, flags, version, byte order, code sets) if there is
/// one, and keeping it there if not. `None`: a request whose header is not
/// kept (service contexts of its own, or another addressing).
#[allow(clippy::type_complexity)]
fn encode_request_reusing<A: WriteArgs + ?Sized>(
    ep: &Endpoint,
    reuse: Option<(&str, u8, Version, rustorb_cdr::ByteOrder, Option<CodeSets>)>,
    version: Version,
    order: rustorb_cdr::ByteOrder,
    header: &RequestParts<'_>,
    args: Option<&A>,
    code_sets: CodeSets,
) -> Result<OutMessage, Exception> {
    let Some((operation, flags, version_, order_, cs)) = reuse else {
        return encode_request(version, order, header, args, code_sets);
    };
    let marshal =
        || -> Exception { sys(SystemExceptionKind::MARSHAL, 0, CompletionStatus::No).into() };
    let started = {
        let prefixes = ep.prefixes.lock().unwrap();
        prefixes
            .iter()
            .find(|p| {
                &*p.operation == operation
                    && p.flags == flags
                    && p.version == version_
                    && p.order == order_
                    && p.code_sets == cs
            })
            .map(|p| MessageEncoder::request_from_prefix(&p.bytes, header.request_id))
    };
    let m = match started {
        Some(m) => m.map_err(|_| marshal())?,
        None => {
            let m = MessageEncoder::request_parts(version, order, header).map_err(|_| marshal())?;
            let mut prefixes = ep.prefixes.lock().unwrap();
            if prefixes.len() >= PREFIXES {
                prefixes.remove(0);
            }
            prefixes.push(RequestPrefix {
                operation: operation.into(),
                flags,
                version: version_,
                order: order_,
                code_sets: cs,
                bytes: m.header_bytes().into(),
            });
            m
        }
    };
    finish_request(m, args, code_sets)
}

fn encode_request<A: WriteArgs + ?Sized>(
    version: Version,
    order: rustorb_cdr::ByteOrder,
    header: &RequestParts<'_>,
    args: Option<&A>,
    code_sets: CodeSets,
) -> Result<OutMessage, Exception> {
    let marshal =
        || -> Exception { sys(SystemExceptionKind::MARSHAL, 0, CompletionStatus::No).into() };
    let m = MessageEncoder::request_parts(version, order, header).map_err(|_| marshal())?;
    finish_request(m, args, code_sets)
}

/// Writes the arguments of a request started in `m`, and ends it.
fn finish_request<A: WriteArgs + ?Sized>(
    mut m: MessageEncoder,
    args: Option<&A>,
    code_sets: CodeSets,
) -> Result<OutMessage, Exception> {
    let marshal =
        || -> Exception { sys(SystemExceptionKind::MARSHAL, 0, CompletionStatus::No).into() };
    if let Some(args) = args {
        let mut out = OutStream {
            enc: m.body(),
            code_sets,
            orb: None,
            values: None,
        };
        args.write_args(&mut out)?;
    }
    m.finish_shared().map_err(|_| marshal())
}

/// A request to an object of the ORB's own server side, without the
/// network (docs/colocated-calls.md). From GIOP 1.2 on, only the arguments
/// are marshalled, and the server runs the request without a message
/// around them ([`Server::call_direct`]) or, when it needs its general path
/// (server interceptors, a POA thread policy or manager state that may make
/// the request wait), with a request header made here. Before GIOP 1.2 the
/// whole request message is made and decoded, as for the network.
enum LocalCall<'k> {
    Locate(TargetAddress),
    Body {
        ep: Arc<Endpoint>,
        target: TargetAddress,
        operation: std::borrow::Cow<'k, str>,
        flags: u8,
        /// The service contexts of the client interceptors.
        contexts: Vec<ServiceContext>,
        version: Version,
        body: Body,
        code_sets: CodeSets,
        timeout: Option<Duration>,
    },
    Request {
        version: Version,
        header: RequestHeader,
        body: Body,
        code_sets: CodeSets,
        timeout: Option<Duration>,
    },
}

/// The answer of the server side to a [`LocalCall`].
enum LocalAnswer {
    Located(bool),
    /// The reply message (none for a oneway request).
    Reply(Option<Vec<u8>>, CodeSets),
    /// The answer without a message.
    Direct(Direct, CodeSets),
}

/// The [`LocalCall`] for `kind`, or the end of the attempt.
fn local_call<'k, A: WriteArgs + ?Sized>(
    orb: &Orb,
    ior: &Ior,
    ep: &Arc<Endpoint>,
    kind: &Kind<'k, A>,
    deadline: Option<Instant>,
    disposition: AddressingDisposition,
    contexts: &[ServiceContext],
) -> Result<LocalCall<'k>, Attempt> {
    let options = &orb.inner.options;
    let order = options.byte_order;
    let version = ep.version.min(options.max_giop_version);
    let code_sets = match (&ep.code_sets, version >= Version::V1_1) {
        (Some(info), true) => match CodeSets::negotiate(info) {
            Ok(cs) => cs,
            Err(e) => return Err(Attempt::Done(Err(e.into()))),
        },
        _ => CodeSets::DEFAULT,
    };
    let flags = flags_of(kind);
    let (operation, args) = match kind {
        Kind::Locate => {
            return Ok(LocalCall::Locate(target_address(
                ior,
                ep,
                version,
                disposition,
            )));
        }
        Kind::Request {
            operation, args, ..
        } => (*operation, *args),
    };
    trace::debug!(
        "request {operation:?}{} to this ORB's own object (colocated)",
        OnewayNote(kind)
    );
    let timeout = deadline.map(|at| at.saturating_duration_since(Instant::now()));
    if version >= Version::V1_2 {
        let mut enc = rustorb_cdr::Encoder::new(order, version.cdr_version());
        if let Some(args) = args {
            let mut out = OutStream {
                enc: &mut enc,
                code_sets,
                orb: None,
                values: None,
            };
            if let Err(e) = args.write_args(&mut out) {
                return Err(Attempt::Done(Err(e.into())));
            }
        }
        let body = Body::from_vec(enc.into_bytes(), 0, order, version.cdr_version());
        return Ok(LocalCall::Body {
            ep: Arc::clone(ep),
            target: match disposition {
                // Taken from `ep` if the request goes the general path.
                AddressingDisposition::Key => TargetAddress::Key(Vec::new()),
                _ => target_address(ior, ep, version, disposition),
            },
            operation: std::borrow::Cow::Borrowed(operation),
            flags,
            contexts: contexts.to_vec(),
            version,
            body,
            code_sets,
            timeout,
        });
    }
    let target = target_address(ior, ep, version, disposition);
    let mut context = match (&ep.code_sets, version >= Version::V1_1) {
        (Some(_), true) => vec![code_sets.context().to_service_context(order)],
        _ => Vec::new(),
    };
    context.extend_from_slice(contexts);
    let header = RequestParts {
        request_id: 0,
        response_flags: flags,
        target: target.as_ref(),
        operation,
        service_context: &[&context],
        requesting_principal: &[],
    };
    let msg = match encode_request(version, order, &header, args, code_sets) {
        Ok(msg) => msg.into_vec(),
        Err(e) => return Err(Attempt::Done(Err(e))),
    };
    let Ok((_, Message::Request { header, body })) = decode_message(&msg) else {
        return Err(Attempt::Done(Err(local_internal())));
    };
    Ok(LocalCall::Request {
        version,
        header,
        body,
        code_sets,
        timeout,
    })
}

impl LocalCall<'_> {
    /// The call, owning everything it borrowed (to run on another
    /// thread).
    fn into_owned(self) -> LocalCall<'static> {
        match self {
            LocalCall::Locate(target) => LocalCall::Locate(target),
            LocalCall::Body {
                ep,
                target,
                operation,
                flags,
                contexts,
                version,
                body,
                code_sets,
                timeout,
            } => LocalCall::Body {
                ep,
                target,
                operation: std::borrow::Cow::Owned(operation.into_owned()),
                flags,
                contexts,
                version,
                body,
                code_sets,
                timeout,
            },
            LocalCall::Request {
                version,
                header,
                body,
                code_sets,
                timeout,
            } => LocalCall::Request {
                version,
                header,
                body,
                code_sets,
                timeout,
            },
        }
    }

    /// Runs the call on the calling thread.
    fn run(self, server: &Arc<Server>) -> Result<LocalAnswer, SystemException> {
        match self {
            LocalCall::Locate(target) => server.locate_local(&target).map(LocalAnswer::Located),
            LocalCall::Body {
                ep,
                target,
                operation,
                flags,
                mut contexts,
                version,
                body,
                code_sets,
                timeout,
            } => {
                let by_key = matches!(&target, TargetAddress::Key(_));
                let body = if by_key {
                    match server.call_direct(&ep.object_key, &operation, flags, body, code_sets) {
                        Ok(direct) => {
                            stats::count(Counter::local_direct);
                            return Ok(LocalAnswer::Direct(direct, code_sets));
                        }
                        Err(body) => body,
                    }
                } else {
                    body
                };
                stats::count(Counter::local_general);
                let target = match target {
                    TargetAddress::Key(_) => TargetAddress::Key(ep.object_key.clone()),
                    target => target,
                };
                if ep.code_sets.is_some() {
                    contexts.insert(
                        0,
                        code_sets.context().to_service_context(server.byte_order()),
                    );
                }
                let header = RequestHeader {
                    request_id: 0,
                    response_flags: flags,
                    target,
                    operation: operation.into_owned(),
                    service_context: contexts,
                    requesting_principal: Vec::new(),
                };
                server
                    .call_local(version, header, body, code_sets, timeout)
                    .map(|reply| LocalAnswer::Reply(reply, code_sets))
            }
            LocalCall::Request {
                version,
                header,
                body,
                code_sets,
                timeout,
            } => {
                stats::count(Counter::local_general);
                server
                    .call_local(version, header, body, code_sets, timeout)
                    .map(|reply| LocalAnswer::Reply(reply, code_sets))
            }
        }
    }
}

fn local_outcome(
    orb: &Orb,
    answer: Result<LocalAnswer, SystemException>,
    reply_contexts: &mut Vec<ServiceContext>,
) -> Attempt {
    match answer {
        Ok(LocalAnswer::Located(here)) => Attempt::Done(Ok(Outcome::Located(here))),
        Ok(LocalAnswer::Reply(None, _)) => Attempt::Done(Ok(Outcome::Reply(None))),
        Ok(LocalAnswer::Reply(Some(reply), code_sets)) => match decode_message(&reply) {
            Ok((_, Message::Reply { header, body })) => {
                *reply_contexts = header.service_context;
                reply_outcome(orb, header.reply_status, body, code_sets)
            }
            _ => Attempt::Done(Err(local_internal())),
        },
        Ok(LocalAnswer::Direct(direct, code_sets)) => match direct {
            Direct::None => Attempt::Done(Ok(Outcome::Reply(None))),
            Direct::Reply(status, body) => reply_outcome(orb, status, body, code_sets),
            Direct::System(e) => Attempt::Done(Err(e.into())),
            Direct::Forward(to) if to.ior().is_nil() => Attempt::Done(Err(sys(
                SystemExceptionKind::INV_OBJREF,
                0,
                CompletionStatus::No,
            )
            .into())),
            Direct::Forward(to) => Attempt::Forward(to.ior().clone()),
        },
        Err(e) => Attempt::Done(Err(e.into())),
    }
}

fn local_internal() -> Exception {
    sys(SystemExceptionKind::INTERNAL, 0, CompletionStatus::Maybe).into()
}

fn reply_outcome(orb: &Orb, status: ReplyStatus, body: Body, code_sets: CodeSets) -> Attempt {
    match status {
        ReplyStatus::NoException => Attempt::Done(Ok(Outcome::Reply(Some(Reply {
            body,
            code_sets,
            orb: orb.clone(),
        })))),
        ReplyStatus::UserException => {
            let reply = Reply {
                body,
                code_sets,
                orb: orb.clone(),
            };
            let id = reply.input().read_string();
            Attempt::Done(Err(match id {
                Ok(repository_id) => Exception::User(UserException {
                    repository_id,
                    reply,
                }),
                Err(e) => Exception::System(e),
            }))
        }
        ReplyStatus::SystemException => {
            let mut dec = body.decoder();
            Attempt::Done(Err(match SystemExceptionBody::decode(&mut dec) {
                Ok(e) => Exception::System(e.into()),
                Err(e) => Exception::System(marshal(e)),
            }))
        }
        ReplyStatus::LocationForward | ReplyStatus::LocationForwardPerm => forward(&body),
        ReplyStatus::NeedsAddressingMode => addressing(&body),
    }
}

fn locate_outcome(status: LocateStatus, body: &Body) -> Attempt {
    match status {
        LocateStatus::ObjectHere => Attempt::Done(Ok(Outcome::Located(true))),
        LocateStatus::UnknownObject => Attempt::Done(Ok(Outcome::Located(false))),
        LocateStatus::ObjectForward | LocateStatus::ObjectForwardPerm => forward(body),
        LocateStatus::LocSystemException => {
            let mut dec = body.decoder();
            Attempt::Done(Err(match SystemExceptionBody::decode(&mut dec) {
                Ok(e) => Exception::System(e.into()),
                Err(e) => Exception::System(marshal(e)),
            }))
        }
        LocateStatus::LocNeedsAddressingMode => addressing(body),
    }
}

fn forward(body: &Body) -> Attempt {
    let mut dec = body.decoder();
    match Ior::decode(&mut dec) {
        Ok(ior) if !ior.is_nil() => Attempt::Forward(ior),
        Ok(_) => Attempt::Done(Err(sys(
            SystemExceptionKind::INV_OBJREF,
            0,
            CompletionStatus::No,
        )
        .into())),
        Err(e) => Attempt::Done(Err(Exception::System(marshal(e)))),
    }
}

fn addressing(body: &Body) -> Attempt {
    let mut dec = body.decoder();
    match dec
        .read_i16()
        .ok()
        .and_then(|d| AddressingDisposition::from_i16(d).ok())
    {
        Some(d) => Attempt::Addressing(d),
        None => Attempt::Done(Err(sys(
            SystemExceptionKind::MARSHAL,
            0,
            CompletionStatus::No,
        )
        .into())),
    }
}

/// What a profile says about the object, apart from how it is encoded: the
/// host, port and object key of an IIOP profile (one that cannot be read
/// counts by its bytes), else the tag and bytes.
#[derive(PartialEq, Eq, Hash)]
enum ProfileIdentity<'a> {
    Iiop(String, u16, Vec<u8>),
    Other(u32, &'a [u8]),
}

fn profile_identity(p: &rustorb_giop::TaggedProfile) -> ProfileIdentity<'_> {
    match rustorb_giop::IiopProfile::from_tagged_profile(p) {
        Ok(iiop) => ProfileIdentity::Iiop(iiop.host, iiop.port, iiop.object_key),
        Err(_) => ProfileIdentity::Other(p.tag, &p.profile_data),
    }
}
