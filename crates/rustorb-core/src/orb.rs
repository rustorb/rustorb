use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rustorb_giop::{CorbaName, Corbaloc, Ior, ObjectUrl};
use tokio::runtime::{Handle, Runtime};

use crate::connection::{Connection, ConnectionPool, EndpointKey, Lease, Peer, Pick, Transport};
use crate::options::OrbOptions;
use crate::poa::{self, MainThreadGuard, Poa};
use crate::pool::Job;
use crate::server::Server;
use crate::{
    CompletionStatus, Exception, ObjectRef, SystemException, SystemExceptionKind, minor, name,
    timeout,
};
use crate::{tls, trace};

fn bad_param() -> SystemException {
    SystemException::new(SystemExceptionKind::BAD_PARAM, 0, CompletionStatus::No)
}

/// Why `resolve_initial_references` failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    /// `CORBA::ORB::InvalidName`: no initial reference has this name.
    InvalidName(String),
    /// The configured URL could not be turned into a reference.
    System(SystemException),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResolveError::InvalidName(name) => write!(f, "no initial reference named {name:?}"),
            ResolveError::System(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ResolveError {}

impl From<SystemException> for ResolveError {
    fn from(e: SystemException) -> Self {
        ResolveError::System(e)
    }
}

/// An ORB: the client side, and the server side once the RootPOA is used.
///
/// Network I/O runs on a tokio runtime owned by the ORB, or on one the
/// application shares with it ([`with_runtime`](Orb::with_runtime)); the
/// methods here and on [`ObjectRef`] block the calling thread. They must
/// not be called from inside a tokio runtime, the threads of
/// `spawn_blocking` included (they fail with `BAD_INV_ORDER`): async code
/// uses [`ObjectRef::request_async`] and [`run_async`](Orb::run_async)
/// instead. Servants run on a pool of upcall threads owned by the ORB.
///
/// `Orb` is a cheap handle: clones share the same ORB, which shuts down
/// when the last clone and the last [`ObjectRef`] are gone. Servants that
/// hold the ORB keep it alive until [`shutdown`](Orb::shutdown) or
/// [`destroy`](Orb::destroy) drops them.
#[derive(Clone)]
pub struct Orb {
    pub(crate) inner: Arc<OrbInner>,
}

pub(crate) struct OrbInner {
    runtime: Option<Runtime>,
    pub(crate) handle: Handle,
    pub(crate) options: OrbOptions,
    /// [`Orb::set_call_timeout`] and [`Orb::set_connect_timeout`], as
    /// [`timeout::encode`](crate::timeout::encode) stores them.
    call_timeout: AtomicU64,
    connect_timeout: AtomicU64,
    pub(crate) connections: Arc<ConnectionPool>,
    /// The task closing idle client connections, started with the first
    /// connection when [`OrbOptions::client_idle_timeout`] is set.
    idle_scan: OnceLock<tokio::task::JoinHandle<()>>,
    /// The configuration of client TLS connections, made when first used.
    tls_client: OnceLock<Result<Arc<rustls::ClientConfig>, String>>,
    /// [`Orb::register_initial_reference`] and
    /// [`Orb::register_local_initial_reference`]. IORs rather than
    /// references, which would hold the ORB.
    registered: Mutex<BTreeMap<String, Registered>>,
    shut_down: AtomicBool,
    server: Mutex<Option<Arc<Server>>>,
    /// The MAIN_THREAD_MODEL requests, and whether shutdown has completed;
    /// `run` waits for both.
    main: Mutex<MainQueue>,
    main_cond: Condvar,
    /// Wakes [`Orb::run_async`] when shutdown has completed.
    stopped: tokio::sync::Notify,
    /// A number no other ORB of the process has, for the Portable
    /// Interceptors' slots.
    pub(crate) serial: u64,
    /// Whether `pi` is set: what each request looks at first.
    pi_on: AtomicBool,
    /// The Portable Interceptors, until the ORB is destroyed.
    pi: Mutex<Option<Arc<crate::pi::Interceptors>>>,
    /// The `BidirectionalPolicy` set with [`Orb::set_policy_overrides`]
    /// ([`BidirOverride`]): read on every call, so not behind a lock.
    pub(crate) bidir_override: BidirOverride,
    /// The `SyncScopePolicy` override of the ORB's `PolicyManager`.
    pub(crate) sync_scope: std::sync::atomic::AtomicI32,
    /// The threads that run the callbacks of
    /// [`CallbackRequest`](crate::CallbackRequest)s, started with the
    /// first; `Err` once the ORB is destroyed.
    replies: Mutex<Result<Option<crate::pool::Pool>, ()>>,
    /// Gives the reading of a client connection back to its I/O task once
    /// the caller that read its reply has made no new call for
    /// [`OrbOptions::follow_linger`] ([`Connection::read_reply_here`]).
    pub(crate) lag: crate::wire::Lag,
}

/// An initial reference registered at run time.
enum Registered {
    Object(Ior),
    Local(Arc<dyn std::any::Any + Send + Sync>),
}

#[derive(Default)]
struct MainQueue {
    jobs: VecDeque<Job>,
    /// No more requests are queued (the server is shutting down).
    closed: bool,
    /// Shutdown has completed.
    stopped: bool,
}

impl OrbInner {
    /// Queues a MAIN_THREAD_MODEL request.
    pub(crate) fn push_main(&self, job: Job) {
        let mut main = self.main.lock().unwrap();
        if main.closed {
            return;
        }
        main.jobs.push_back(job);
        self.main_cond.notify_one();
    }

    /// Drops the queued MAIN_THREAD_MODEL requests and refuses new ones.
    pub(crate) fn close_main(&self) {
        let jobs = {
            let mut main = self.main.lock().unwrap();
            main.closed = true;
            std::mem::take(&mut main.jobs)
        };
        drop(jobs);
    }
}

impl Drop for OrbInner {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Clones of one ORB are equal.
impl PartialEq for Orb {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for Orb {}

impl fmt::Debug for Orb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Orb")
            .field("options", &self.inner.options)
            .finish_non_exhaustive()
    }
}

impl Orb {
    /// Initialises an ORB from command line arguments, removing the ORB
    /// options (see [`OrbOptions::parse_args`]).
    pub fn init(args: &mut Vec<String>) -> Result<Orb, SystemException> {
        let mut options = OrbOptions {
            arguments: args.clone(),
            ..OrbOptions::default()
        };
        options.parse_args(args)?;
        Orb::with_options(options)
    }

    /// Initialises an ORB with `options`. Fails with the exception of an
    /// [`OrbInitializer`](crate::pi::OrbInitializer) that failed.
    pub fn with_options(options: OrbOptions) -> Result<Orb, SystemException> {
        ignore_sigpipe();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(options.io_threads.max(1))
            .thread_name("rustorb-io")
            .enable_io()
            .enable_time()
            .build()
            .map_err(|_| {
                SystemException::new(SystemExceptionKind::INITIALIZE, 0, CompletionStatus::No)
            })?;
        let handle = runtime.handle().clone();
        Orb::new(options, Some(runtime), handle)
    }

    /// Initialises an ORB with `options` whose network I/O runs on the
    /// application's runtime `handle` instead of a runtime of its own
    /// ([`OrbOptions::io_threads`] is not used). The runtime must have I/O
    /// and time enabled. A `current_thread` runtime does I/O only while a
    /// thread runs its `block_on`, so blocking calls (from servants, say)
    /// wait until one does; a multi-thread runtime has no such limit.
    ///
    /// Shutting the ORB down needs the runtime to run. On a
    /// `current_thread` runtime, a blocking [`shutdown(true)`](Orb::shutdown)
    /// or [`destroy`](Orb::destroy) outside its `block_on` waits for it, and
    /// inside it blocks the runtime: shut down from inside instead, with
    /// `shutdown(false)` and [`run_async`](Orb::run_async), and destroy
    /// after that.
    ///
    /// Destroy the ORB before the runtime shuts down. Destroying it closes
    /// its connections and stops its listening tasks; the runtime keeps no
    /// task of the ORB. Once the runtime is gone, calls fail with
    /// `COMM_FAILURE` or `TRANSIENT`.
    ///
    /// When an [`OrbInitializer`](crate::pi::OrbInitializer) fails, the
    /// ORB is returned shut down (calls fail with `BAD_INV_ORDER`); use
    /// [`try_with_runtime`](Orb::try_with_runtime) to get the exception.
    pub fn with_runtime(options: OrbOptions, handle: Handle) -> Orb {
        match Orb::build(options, None, handle) {
            (orb, Ok(())) => orb,
            (orb, Err(_)) => {
                orb.inner.shut_down.store(true, Ordering::Release);
                orb
            }
        }
    }

    /// [`with_runtime`](Orb::with_runtime), failing with the exception of
    /// an [`OrbInitializer`](crate::pi::OrbInitializer) that failed.
    pub fn try_with_runtime(options: OrbOptions, handle: Handle) -> Result<Orb, SystemException> {
        Orb::new(options, None, handle)
    }

    fn new(
        options: OrbOptions,
        runtime: Option<Runtime>,
        handle: Handle,
    ) -> Result<Orb, SystemException> {
        let (orb, result) = Orb::build(options, runtime, handle);
        result.map(|()| orb)
    }

    /// Makes the ORB and runs its initializers.
    fn build(
        options: OrbOptions,
        runtime: Option<Runtime>,
        handle: Handle,
    ) -> (Orb, Result<(), SystemException>) {
        start_winsock();
        if let Some(level) = options.trace_level {
            crate::trace::set_trace_level(level);
        }
        if let Some(on) = options.trace_time {
            crate::trace::set_trace_time(on);
        }
        if let Some(on) = options.statistics {
            crate::stats::set_enabled(on);
        }
        let orb = Orb {
            inner: Arc::new(OrbInner {
                runtime,
                handle,
                lag: crate::wire::Lag::new(options.follow_linger),
                call_timeout: AtomicU64::new(timeout::encode(options.request_timeout)),
                connect_timeout: AtomicU64::new(timeout::encode(options.connect_timeout)),
                options,
                connections: Arc::default(),
                idle_scan: OnceLock::new(),
                tls_client: OnceLock::new(),
                registered: Mutex::default(),
                shut_down: AtomicBool::new(false),
                server: Mutex::new(None),
                main: Mutex::default(),
                main_cond: Condvar::new(),
                stopped: tokio::sync::Notify::new(),
                serial: crate::pi::new_serial(),
                pi_on: AtomicBool::new(false),
                pi: Mutex::new(None),
                bidir_override: BidirOverride::default(),
                sync_scope: crate::policy::new_sync_scope_cell(None),
                replies: Mutex::new(Ok(None)),
            }),
        };
        let mut initializers = crate::pi::registered_initializers();
        initializers.extend(orb.inner.options.initializers.iter().cloned());
        match crate::pi::initialize(&orb, &initializers) {
            Ok(Some(pi)) => {
                *orb.inner.pi.lock().unwrap() = Some(pi);
                orb.inner.pi_on.store(true, Ordering::Release);
                (orb, Ok(()))
            }
            Ok(None) => (orb, Ok(())),
            Err(e) => (orb, Err(e)),
        }
    }

    /// The interceptors of the ORB, if it has any.
    pub(crate) fn interceptors(&self) -> Option<Arc<crate::pi::Interceptors>> {
        if !self.inner.pi_on.load(Ordering::Acquire) {
            return None;
        }
        self.inner.pi.lock().unwrap().clone()
    }

    /// `resolve_initial_references("PICurrent")`: the slots of the
    /// Portable Interceptors for the calling thread.
    pub fn pi_current(&self) -> crate::pi::PiCurrent {
        crate::pi::PiCurrent::new(self)
    }

    /// `resolve_initial_references("CodecFactory")`.
    pub fn codec_factory(&self) -> crate::iop::CodecFactory {
        crate::iop::CodecFactory::new(self)
    }

    /// The handle of the runtime the ORB's network I/O runs on: its own,
    /// or the one given to [`with_runtime`](Orb::with_runtime).
    pub fn runtime_handle(&self) -> &Handle {
        &self.inner.handle
    }

    /// The options the ORB was created with.
    pub fn options(&self) -> &OrbOptions {
        &self.inner.options
    }

    /// Sets how long calls through this ORB may take (`None`: no limit),
    /// like omniORB's `setClientCallTimeout(millisecs)`. The time covers
    /// connecting (unless a [connect timeout](Orb::set_connect_timeout)
    /// is set), following forwards and waiting for the reply. When it
    /// expires the call raises `TIMEOUT`: completed maybe once the request
    /// was sent, and then a `CancelRequest` goes to the server; completed
    /// no before.
    ///
    /// A timeout of the calling thread
    /// ([`set_thread_call_timeout`](crate::set_thread_call_timeout))
    /// overrides it, one of the object reference
    /// ([`ObjectRef::set_call_timeout`]) overrides both, and one given for
    /// the request ([`Request::timeout`](crate::Request::timeout)) all of
    /// them.
    pub fn set_call_timeout(&self, timeout: Option<Duration>) {
        self.inner
            .call_timeout
            .store(timeout::encode(timeout), Ordering::Relaxed);
    }

    /// The timeout [`set_call_timeout`](Orb::set_call_timeout) set, or
    /// [`OrbOptions::request_timeout`].
    pub fn call_timeout(&self) -> Option<Duration> {
        timeout::decode(self.inner.call_timeout.load(Ordering::Relaxed))
    }

    /// Sets how long to wait for a new TCP connection, like omniORB's
    /// `setClientConnectTimeout`: while connecting it replaces the call
    /// timeout. `None` connects until the call timeout expires, or as long
    /// as the operating system waits. Expiry raises `TIMEOUT`, completed
    /// no.
    pub fn set_connect_timeout(&self, timeout: Option<Duration>) {
        self.inner
            .connect_timeout
            .store(timeout::encode(timeout), Ordering::Relaxed);
    }

    /// The timeout [`set_connect_timeout`](Orb::set_connect_timeout) set,
    /// or [`OrbOptions::connect_timeout`].
    pub fn connect_timeout(&self) -> Option<Duration> {
        timeout::decode(self.inner.connect_timeout.load(Ordering::Relaxed))
    }

    /// Turns a stringified IOR, a `corbaloc:` or a `corbaname:` URL into a
    /// reference. Returns `None` for a nil IOR, or a name bound to nil.
    ///
    /// `corbaloc:rir:` goes through
    /// [`resolve_initial_references`](Orb::resolve_initial_references).
    /// `corbaname:` resolves the name after `#` in the naming context the
    /// rest of the URL denotes (with no name, the context itself is
    /// returned). The name must be a valid stringified name
    /// (`BAD_PARAM`, minor `BAD_SCHEME_SPECIFIC_PART`); a name the naming
    /// service cannot resolve raises `BAD_PARAM` with minor
    /// `STRING_TO_OBJECT_OTHER`, and system exceptions from the naming
    /// service are passed on.
    pub fn string_to_object(&self, s: &str) -> Result<Option<ObjectRef>, SystemException> {
        self.check_running()?;
        let url = ObjectUrl::parse(s).map_err(|_| {
            let trimmed = s.trim_ascii_start();
            let known = ["IOR:", "corbaloc:", "corbaname:"].iter().any(|scheme| {
                trimmed
                    .get(..scheme.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
            });
            let minor = if known {
                minor::BAD_SCHEME_SPECIFIC_PART
            } else {
                minor::BAD_SCHEME_NAME
            };
            SystemException::new(SystemExceptionKind::BAD_PARAM, minor, CompletionStatus::No)
        })?;
        match url {
            ObjectUrl::Ior(ior) if ior.is_nil() => Ok(None),
            ObjectUrl::Ior(ior) => Ok(Some(ObjectRef::new(self.clone(), ior))),
            ObjectUrl::Corbaloc(loc) => self.corbaloc_to_object(loc).map(Some),
            ObjectUrl::CorbaName(url) => self.resolve_corbaname(url),
        }
    }

    fn corbaloc_to_object(&self, loc: Corbaloc) -> Result<ObjectRef, SystemException> {
        if loc.is_rir() {
            let name = String::from_utf8(loc.key).map_err(|_| {
                SystemException::new(
                    SystemExceptionKind::BAD_PARAM,
                    minor::BAD_SCHEME_SPECIFIC_PART,
                    CompletionStatus::No,
                )
            })?;
            return match self.resolve_initial_references(&name) {
                Ok(obj) => Ok(obj),
                Err(ResolveError::System(e)) => Err(e),
                Err(ResolveError::InvalidName(_)) => Err(SystemException::new(
                    SystemExceptionKind::BAD_PARAM,
                    minor::STRING_TO_OBJECT_OTHER,
                    CompletionStatus::No,
                )),
            };
        }
        let ior = loc.to_ior(self.inner.options.byte_order).map_err(|_| {
            SystemException::new(
                SystemExceptionKind::BAD_PARAM,
                minor::BAD_ADDRESS,
                CompletionStatus::No,
            )
        })?;
        Ok(ObjectRef::new(self.clone(), ior))
    }

    /// Resolves a `corbaname:` URL: the `corbaloc` part gives the naming
    /// context, and the name after `#`, if any, is resolved in it with
    /// `CosNaming::NamingContext::resolve`.
    fn resolve_corbaname(&self, url: CorbaName) -> Result<Option<ObjectRef>, SystemException> {
        let context = self.corbaloc_to_object(url.context)?;
        if url.name.is_empty() {
            return Ok(Some(context));
        }
        let name = name::to_name(&url.name).map_err(|_| {
            SystemException::new(
                SystemExceptionKind::BAD_PARAM,
                minor::BAD_SCHEME_SPECIFIC_PART,
                CompletionStatus::No,
            )
        })?;
        let reply = context
            .request("resolve")
            .args(|out| name::write_name(out, &name))
            .invoke();
        match reply {
            Ok(reply) => reply.input().read_object(),
            Err(Exception::System(e)) => Err(e),
            // NotFound, CannotProceed or InvalidName.
            Err(Exception::User(_)) => Err(SystemException::new(
                SystemExceptionKind::BAD_PARAM,
                minor::STRING_TO_OBJECT_OTHER,
                CompletionStatus::No,
            )),
        }
    }

    /// Writes a reference as a stringified IOR; `None` gives the nil IOR.
    pub fn object_to_string(&self, obj: Option<&ObjectRef>) -> Result<String, SystemException> {
        let nil = Ior::nil();
        let ior = obj.map_or(&nil, |obj| obj.ior());
        ior.to_ior_string(self.inner.options.byte_order)
            .map_err(|_| {
                SystemException::new(SystemExceptionKind::MARSHAL, 0, CompletionStatus::No)
            })
    }

    /// Looks up an initial reference: first among those
    /// [registered](Orb::register_initial_reference), then in
    /// [`init_refs`](OrbOptions::init_refs), then under
    /// [`default_init_ref`](OrbOptions::default_init_ref).
    pub fn resolve_initial_references(&self, name: &str) -> Result<ObjectRef, ResolveError> {
        match self.inner.registered.lock().unwrap().get(name) {
            Some(Registered::Object(ior)) => {
                return Ok(ObjectRef::new(self.clone(), ior.clone()));
            }
            Some(Registered::Local(_)) => {
                return Err(ResolveError::InvalidName(name.to_owned()));
            }
            None => {}
        }
        let options = &self.inner.options;
        let url = match (options.init_refs.get(name), &options.default_init_ref) {
            (Some(url), _) => url.clone(),
            (None, Some(base)) => format!("{}/{name}", base.trim_end_matches('/')),
            (None, None) => return Err(ResolveError::InvalidName(name.to_owned())),
        };
        // An init ref pointing at rir: again would loop.
        if url
            .trim_ascii()
            .to_ascii_lowercase()
            .starts_with("corbaloc:rir:")
        {
            return Err(ResolveError::InvalidName(name.to_owned()));
        }
        self.string_to_object(&url)?
            .ok_or_else(|| ResolveError::InvalidName(name.to_owned()))
    }

    /// The names [`resolve_initial_references`](Orb::resolve_initial_references)
    /// knows without the default URL, sorted.
    pub fn list_initial_services(&self) -> Vec<String> {
        let mut names: Vec<_> = self.inner.options.init_refs.keys().cloned().collect();
        names.extend(self.inner.registered.lock().unwrap().keys().cloned());
        names.sort();
        names.dedup();
        names
    }

    /// `CORBA::ORB::register_initial_reference`: makes
    /// [`resolve_initial_references`](Orb::resolve_initial_references)
    /// return `obj` for `name`. `InvalidName` if `name` is empty or
    /// already an initial reference (registered or given with
    /// `-ORBInitRef`), `BAD_PARAM` (minor
    /// [`NIL_INITIAL_REFERENCE`](crate::minor::NIL_INITIAL_REFERENCE)) for
    /// a nil `obj`. The names a binding resolves itself, such as
    /// `RootPOA`, are the binding's to refuse.
    pub fn register_initial_reference(
        &self,
        name: &str,
        obj: Option<&ObjectRef>,
    ) -> Result<(), ResolveError> {
        let obj = obj.ok_or_else(|| {
            SystemException::new(
                SystemExceptionKind::BAD_PARAM,
                minor::NIL_INITIAL_REFERENCE,
                CompletionStatus::No,
            )
        });
        self.register(name, || Ok(Registered::Object(obj?.ior().clone())))
    }

    /// [`register_initial_reference`](Orb::register_initial_reference) for
    /// an object of a binding that has no reference, such as a local
    /// object: the ORB keeps `obj` under `name` until it is destroyed, for
    /// [`resolve_local_initial_reference`](Orb::resolve_local_initial_reference).
    /// `resolve_initial_references` does not resolve it.
    pub fn register_local_initial_reference(
        &self,
        name: &str,
        obj: Arc<dyn std::any::Any + Send + Sync>,
    ) -> Result<(), ResolveError> {
        self.register(name, || Ok(Registered::Local(obj)))
    }

    /// An object registered with
    /// [`register_local_initial_reference`](Orb::register_local_initial_reference).
    pub fn resolve_local_initial_reference(
        &self,
        name: &str,
    ) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        match self.inner.registered.lock().unwrap().get(name) {
            Some(Registered::Local(obj)) => Some(Arc::clone(obj)),
            _ => None,
        }
    }

    fn register(
        &self,
        name: &str,
        entry: impl FnOnce() -> Result<Registered, SystemException>,
    ) -> Result<(), ResolveError> {
        let mut registered = self.inner.registered.lock().unwrap();
        if name.is_empty()
            || registered.contains_key(name)
            || self.inner.options.init_refs.contains_key(name)
        {
            return Err(ResolveError::InvalidName(name.to_owned()));
        }
        registered.insert(name.to_owned(), entry()?);
        Ok(())
    }

    /// The RootPOA. The first call starts the server side: it opens the
    /// [`endpoints`](OrbOptions::endpoints) (`INITIALIZE` if one cannot be
    /// opened) and the upcall thread pool.
    pub fn root_poa(&self) -> Result<Poa, SystemException> {
        self.check_running()?;
        // The IOR interceptors run without the lock (they may use the ORB).
        let root_components = match &*self.inner.server.lock().unwrap() {
            Some(_) => Vec::new(),
            None => crate::pi::establish_components(self, &poa::Policies::root(), &[]),
        };
        let mut server = self.inner.server.lock().unwrap();
        let server = match &*server {
            Some(s) => Arc::clone(s),
            None => {
                let s = Server::start(self, root_components)?;
                *server = Some(Arc::clone(&s));
                s
            }
        };
        Ok(Poa {
            orb: self.clone(),
            inner: Arc::clone(server.root()),
        })
    }

    /// Makes `obj`, an object of this ORB's POAs, answer to the simple
    /// object key `key`, as in `corbaloc::host:port/NameService`, and
    /// returns a reference with that key. Requests with the key are
    /// dispatched to `obj` as if they had its own key: no
    /// `LOCATION_FORWARD` is involved, so the reference stays valid as
    /// long as the key is registered, also across restarts that register
    /// it again.
    ///
    /// `BAD_PARAM` if `key` is empty or `obj` is not an object of this
    /// ORB's POAs.
    pub fn register_object_key(
        &self,
        key: &str,
        obj: &ObjectRef,
    ) -> Result<ObjectRef, SystemException> {
        let server = self.server().ok_or_else(bad_param)?;
        if key.is_empty() {
            return Err(bad_param());
        }
        let target = obj
            .ior()
            .iiop_profiles()
            .filter_map(Result::ok)
            .find(|p| {
                server.is_own_profile(p)
                    && matches!(poa::parse_key(&p.object_key), poa::ParsedKey::Poa { .. })
            })
            .map(|p| p.object_key)
            .ok_or_else(bad_param)?;
        let ior = server.ior(obj.type_id(), key.as_bytes().to_vec(), &[])?;
        server.set_simple_key(key.as_bytes(), Some(target));
        Ok(ObjectRef::new(self.clone(), ior))
    }

    /// Removes a key registered with
    /// [`register_object_key`](Orb::register_object_key); requests with it
    /// then raise `OBJECT_NOT_EXIST`.
    pub fn unregister_object_key(&self, key: &str) {
        if let Some(server) = self.server() {
            server.set_simple_key(key.as_bytes(), None);
        }
    }

    /// The server side, if the RootPOA was used.
    /// Whether connections opened from now on are offered for
    /// bidirectional GIOP: [`OrbOptions::offer_bidir`], or a
    /// `BidirectionalPolicy` override of the ORB.
    pub(crate) fn offers_bidir(&self) -> bool {
        match self.inner.bidir_override.get() {
            Some(v) => v == crate::Bidirectional::Both,
            None => self.inner.options.offer_bidir,
        }
    }

    /// Whether a client's offer of bidirectional GIOP is taken:
    /// [`OrbOptions::accept_bidir`], or a `BidirectionalPolicy` override
    /// of the ORB.
    pub(crate) fn accepts_bidir(&self) -> bool {
        match self.inner.bidir_override.get() {
            Some(v) => v == crate::Bidirectional::Both,
            None => self.inner.options.accept_bidir,
        }
    }

    pub(crate) fn server(&self) -> Option<Arc<Server>> {
        self.inner.server.lock().unwrap().clone()
    }

    /// The server side, if `host:port` is one of its endpoints over
    /// `transport` (for a Unix socket, `host` is its path).
    pub(crate) fn local_server(
        &self,
        host: &str,
        port: u16,
        transport: Transport,
    ) -> Option<Arc<Server>> {
        self.server().filter(|s| s.is_local(host, port, transport))
    }

    /// The paths of the `giop:unix` sockets the server side listens on
    /// and publishes in IORs; empty until the RootPOA is used.
    pub fn unix_endpoints(&self) -> Vec<String> {
        self.server()
            .map(|s| s.published_unix().to_vec())
            .unwrap_or_default()
    }

    /// The addresses the server side publishes in IORs, as host and port;
    /// empty until the RootPOA is used.
    pub fn endpoints(&self) -> Vec<(String, u16)> {
        self.server()
            .map(|s| s.published().to_vec())
            .unwrap_or_default()
    }

    /// The TLS endpoints the server side publishes in IORs, as host and
    /// port; empty until the RootPOA is used.
    pub fn tls_endpoints(&self) -> Vec<(String, u16)> {
        self.server()
            .map(|s| s.published_tls().to_vec())
            .unwrap_or_default()
    }

    /// `CORBA::ORB::run`: blocks until the ORB has shut down, running the
    /// requests of MAIN_THREAD_MODEL POAs meanwhile. Other requests are
    /// processed on the upcall threads whether or not a thread runs this.
    /// Several threads may run it at once.
    pub fn run(&self) {
        while !self.run_timeout(None) {}
    }

    /// [`run`](Orb::run) for at most `timeout` (`None` for no limit).
    /// Returns true when the ORB has shut down, false when the time ran
    /// out. For a binding that must look at its own events, such as
    /// signals, while it runs the ORB.
    pub fn run_timeout(&self, timeout: Option<Duration>) -> bool {
        let deadline = timeout.map(|t| Instant::now() + t);
        let _main = MainThreadGuard::enter();
        let mut main = self.inner.main.lock().unwrap();
        loop {
            if let Some(job) = main.jobs.pop_front() {
                drop(main);
                run_job(job);
                main = self.inner.main.lock().unwrap();
                continue;
            }
            if main.stopped {
                return true;
            }
            main = match deadline {
                None => self.inner.main_cond.wait(main).unwrap(),
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    self.inner
                        .main_cond
                        .wait_timeout(main, deadline - now)
                        .unwrap()
                        .0
                }
            };
        }
    }

    /// [`run`](Orb::run) for async code: resolves when the ORB has shut
    /// down. It does not run MAIN_THREAD_MODEL requests, which need
    /// [`run`](Orb::run) or [`perform_work`](Orb::perform_work) on a
    /// thread. With [`shutdown(false)`](Orb::shutdown), the way to shut the
    /// ORB down from async code and wait for it.
    pub async fn run_async(&self) {
        loop {
            let notified = std::pin::pin!(self.inner.stopped.notified());
            let mut notified = notified;
            notified.as_mut().enable();
            let stopped = self.inner.main.lock().unwrap().stopped;
            if stopped {
                return;
            }
            notified.await;
        }
    }

    /// `CORBA::ORB::work_pending`: whether a MAIN_THREAD_MODEL request
    /// waits for [`perform_work`](Orb::perform_work). `BAD_INV_ORDER` after
    /// shutdown.
    pub fn work_pending(&self) -> Result<bool, SystemException> {
        self.check_running()?;
        Ok(!self.inner.main.lock().unwrap().jobs.is_empty())
    }

    /// `CORBA::ORB::perform_work`: runs one waiting MAIN_THREAD_MODEL
    /// request on the calling thread, if there is one, and returns without
    /// waiting otherwise. For an application's own event loop.
    /// `BAD_INV_ORDER` after shutdown.
    pub fn perform_work(&self) -> Result<(), SystemException> {
        self.check_running()?;
        let job = self.inner.main.lock().unwrap().jobs.pop_front();
        if let Some(job) = job {
            let _main = MainThreadGuard::enter();
            run_job(job);
        }
        Ok(())
    }

    /// `CORBA::ORB::shutdown`. Refuses new invocations (`BAD_INV_ORDER`)
    /// and new requests, drops the requests the POA managers hold, lets the
    /// running ones finish and send their replies, destroys every POA, and
    /// then closes every connection, client and server side, with
    /// `CloseConnection`. Invocations still waiting for a reply fail with
    /// `COMM_FAILURE` or `TRANSIENT`.
    ///
    /// With `wait_for_completion`, returns when all that is done; called
    /// from a servant it fails with `BAD_INV_ORDER` (would deadlock).
    /// Without it, the shutdown runs on another thread and the call returns
    /// at once, so a servant can call it and still send its reply.
    pub fn shutdown(&self, wait_for_completion: bool) -> Result<(), SystemException> {
        if wait_for_completion && poa::in_upcall() {
            return Err(SystemException::new(
                SystemExceptionKind::BAD_INV_ORDER,
                minor::WOULD_DEADLOCK,
                CompletionStatus::No,
            ));
        }
        if self.inner.shut_down.swap(true, Ordering::AcqRel) {
            if wait_for_completion {
                self.run();
            }
            return Ok(());
        }
        if wait_for_completion {
            // The shutdown blocks on the runtime, which cannot be done from
            // inside a runtime (the caller's own, say).
            if Handle::try_current().is_ok() {
                std::thread::scope(|s| {
                    let _ = s.spawn(|| self.complete_shutdown()).join();
                });
            } else {
                self.complete_shutdown();
            }
        } else {
            let orb = self.clone();
            std::thread::Builder::new()
                .name("rustorb-shutdown".into())
                .spawn(move || orb.complete_shutdown())
                .map_err(|_| {
                    SystemException::new(SystemExceptionKind::NO_RESOURCES, 0, CompletionStatus::No)
                })?;
        }
        Ok(())
    }

    fn complete_shutdown(&self) {
        if let Some(server) = self.server() {
            server.shutdown(&self.inner.handle);
        }
        let conns: Vec<_> = self
            .inner
            .connections
            .lock()
            .unwrap()
            .drain()
            .flat_map(|(_, mut slot)| slot.take(|_| true))
            .collect();
        if let Some(task) = self.inner.idle_scan.get() {
            task.abort();
        }
        let version = self.inner.options.max_giop_version;
        let order = self.inner.options.byte_order;
        let _ = self.block_on(async move {
            for conn in conns {
                conn.close(Some((version, order))).await;
            }
        });
        self.inner.close_main();
        self.inner.main.lock().unwrap().stopped = true;
        self.inner.main_cond.notify_all();
        self.inner.stopped.notify_waiters();
    }

    /// `CORBA::ORB::destroy`: [`shutdown(true)`](Orb::shutdown), and then
    /// ends the upcall threads. Fails like `shutdown(true)` when called
    /// from a servant.
    pub fn destroy(&self) -> Result<(), SystemException> {
        self.shutdown(true)?;
        if let Some(server) = self.inner.server.lock().unwrap().take() {
            server.stop_pool();
        }
        // The callbacks queued run on this thread (the pool drops them).
        let replies = std::mem::replace(&mut *self.inner.replies.lock().unwrap(), Err(()));
        drop(replies);
        // Local objects may hold the ORB.
        let registered = std::mem::take(&mut *self.inner.registered.lock().unwrap());
        drop(registered);
        // So may interceptors.
        self.inner.pi_on.store(false, Ordering::Release);
        let pi = self.inner.pi.lock().unwrap().take();
        if let Some(pi) = pi {
            pi.destroy();
        }
        Ok(())
    }

    /// Runs `job` on the reply pool of [`CallbackRequest`]s, or on the
    /// calling thread once the ORB is destroyed.
    ///
    /// [`CallbackRequest`]: crate::CallbackRequest
    pub(crate) fn submit_reply(&self, job: Job) {
        let mut replies = self.inner.replies.lock().unwrap();
        match &mut *replies {
            Ok(pool) => {
                let options = &self.inner.options;
                pool.get_or_insert_with(|| {
                    crate::pool::Pool::new(
                        0,
                        options.max_server_threads,
                        options.server_thread_idle_timeout,
                    )
                })
                .submit(job);
            }
            Err(()) => {
                drop(replies);
                run_reply_job(job);
            }
        }
    }

    pub(crate) fn check_running(&self) -> Result<(), SystemException> {
        if self.inner.shut_down.load(Ordering::Acquire) {
            return Err(SystemException::new(
                SystemExceptionKind::BAD_INV_ORDER,
                minor::ORB_SHUT_DOWN,
                CompletionStatus::No,
            ));
        }
        Ok(())
    }

    /// `fut`, polled inside the ORB's runtime: the sockets, timers and
    /// tasks it makes belong to that runtime whichever executor polls it.
    pub(crate) fn in_runtime<F: Future>(&self, fut: F) -> InRuntime<F> {
        InRuntime {
            handle: self.inner.handle.clone(),
            fut: Box::pin(fut),
        }
    }

    /// Runs `fut` on the ORB's runtime and waits for it. A large future is
    /// best passed pinned (`Pin<&mut F>`), so that it is not moved.
    pub(crate) fn block_on<F: Future>(&self, fut: F) -> Result<F::Output, SystemException> {
        if Handle::try_current().is_ok() {
            return Err(SystemException::new(
                SystemExceptionKind::BAD_INV_ORDER,
                0,
                CompletionStatus::No,
            ));
        }
        Ok(self.inner.handle.block_on(fut))
    }

    /// Whether this ORB can make TLS connections: it has CA certificates
    /// to check servers with.
    pub(crate) fn has_tls_client(&self) -> bool {
        self.inner.options.tls.ca_file.is_some()
    }

    /// The configuration of client TLS connections. A configuration that
    /// cannot be loaded makes every TLS connection fail with `TRANSIENT`.
    fn tls_client(&self) -> Result<Arc<rustls::ClientConfig>, SystemException> {
        self.inner
            .tls_client
            .get_or_init(|| tls::client_config(&self.inner.options.tls))
            .clone()
            .map_err(|_| {
                SystemException::new(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No)
            })
    }

    /// A usable connection to `host:port`, with TLS if `tls`, opened if
    /// needed: one no other call is on if it can
    /// ([`OrbOptions::max_connections_per_server`], [`Slot`]). The call
    /// holds it until it drops the [`Lease`].
    ///
    /// Connecting stops at the connect timeout, else at `deadline` (the
    /// end of the call), with `TIMEOUT`, completed no, like omniORB. The
    /// TLS handshake counts as part of connecting.
    pub(crate) async fn connection(
        &self,
        key: &EndpointKey,
        deadline: Option<Instant>,
    ) -> Result<Lease, SystemException> {
        self.check_running()?;
        let max = self.max_connections_per_server();
        let limit = match self.connect_timeout() {
            Some(t) => Some(Instant::now() + t),
            None => deadline,
        };
        loop {
            let notify;
            let opened;
            {
                let mut conns = self.inner.connections.lock().unwrap();
                // Looked up first: `entry` would copy the key on every call.
                let slot = match conns.get_mut(key) {
                    Some(slot) => slot,
                    None => conns.entry(key.clone()).or_default(),
                };
                match slot.pick(max) {
                    Pick::Use(lease) => return Ok(lease),
                    Pick::Open => break,
                    // Made under the lock: the wake-up of a connection
                    // opened from now on is not missed.
                    Pick::Wait(n) => {
                        notify = n;
                        opened = notify.notified();
                    }
                }
            }
            match limit {
                Some(at) => {
                    if tokio::time::timeout_at(at.into(), opened).await.is_err() {
                        return Err(SystemException::new(
                            SystemExceptionKind::TIMEOUT,
                            0,
                            CompletionStatus::No,
                        ));
                    }
                }
                None => opened.await,
            }
        }
        // Counted as opening in the slot until `opened`, also when this
        // future is dropped or fails.
        let mut opening = Opening {
            pool: &self.inner.connections,
            key,
            max,
            done: false,
        };
        let conn = self.open_connection(key, limit).await?;
        opening.done = true;
        let (lease, extra) = {
            let mut conns = self.inner.connections.lock().unwrap();
            conns
                .entry(key.clone())
                .or_default()
                .opened(Some(conn), max)
                .expect("a connection")
        };
        // Others opened enough meanwhile: this one is closed (its reader
        // task would keep it open).
        if let Some(extra) = extra {
            tokio::spawn(async move { extra.close(None).await });
        }
        Ok(lease)
    }

    /// How many connections to one server endpoint a call may open.
    pub(crate) fn max_connections_per_server(&self) -> usize {
        // Callbacks from a server come over the connection offered for
        // bidirectional GIOP: one is offered.
        if self.offers_bidir() {
            1
        } else {
            self.inner.options.max_connections_per_server.max(1)
        }
    }

    /// Opens a new connection to `key`, giving up at `limit`.
    async fn open_connection(
        &self,
        key: &EndpointKey,
        limit: Option<Instant>,
    ) -> Result<Arc<Connection>, SystemException> {
        let (host, port, transport) = (key.0.as_str(), key.1, key.2);
        let config = if transport == Transport::Tls {
            Some(self.tls_client()?)
        } else {
            None
        };
        if let Some(timeout) = self.inner.options.client_idle_timeout {
            self.inner.idle_scan.get_or_init(|| {
                self.inner.handle.spawn(close_idle(
                    Arc::downgrade(&self.inner.connections),
                    timeout,
                    self.inner.options.byte_order,
                ))
            });
        }
        let connect = Connection::connect(
            host,
            port,
            transport == Transport::Unix,
            config,
            &self.inner.options,
            Arc::downgrade(&self.inner.connections),
        );
        let result = match limit {
            Some(at) => match tokio::time::timeout_at(at.into(), connect).await {
                Ok(result) => result,
                Err(_) => {
                    return Err(SystemException::new(
                        SystemExceptionKind::TIMEOUT,
                        0,
                        CompletionStatus::No,
                    ));
                }
            },
            None => connect.await,
        };
        let conn = result.map_err(|_| {
            SystemException::new(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No)
        })?;
        // Bidirectional GIOP: offered when the ORB has endpoints to give.
        if self.offers_bidir() {
            if let Some(server) = self.server() {
                let (serving, context) =
                    server.serve_connection(&conn, conn.inbound(), self.inner.handle.clone());
                if let Some(context) = context {
                    conn.serve(Arc::downgrade(&server), serving, context);
                }
            }
        }
        Ok(conn)
    }

    /// Drops `conn` from the pool, if it is still the pooled one.
    pub(crate) fn discard(&self, conn: &Arc<Connection>) {
        conn.leave_pool();
    }

    /// Drops `conn`, closed in order (`CloseConnection`) under a request,
    /// and closes the other connections to the endpoint that no call is
    /// on: a server closing its idle connections likely closed them too,
    /// and the call sent again would meet them one by one.
    pub(crate) fn closed_by_server(&self, conn: &Arc<Connection>) {
        conn.leave_pool();
        let idle = {
            let mut conns = self.inner.connections.lock().unwrap();
            match conns.get_mut(conn.endpoint()) {
                Some(slot) => slot.take(|c| c.is_free() && c.choose_idle(Duration::ZERO)),
                None => return,
            }
        };
        let order = self.inner.options.byte_order;
        for conn in idle {
            trace::info!(
                "closing the connection to {}: another to it was closed",
                Peer(conn.endpoint())
            );
            self.inner
                .handle
                .spawn(async move { conn.close_idle(order).await });
        }
    }
}

/// A connection a call is opening, counted in its [`Slot`] until done:
/// a call that fails or is dropped while connecting gives the count back.
///
/// [`Slot`]: crate::connection::Slot
struct Opening<'a> {
    pool: &'a ConnectionPool,
    key: &'a EndpointKey,
    max: usize,
    done: bool,
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let mut conns = self.pool.lock().unwrap();
        if let Some(slot) = conns.get_mut(self.key) {
            slot.opened(None, self.max);
            if slot.is_empty() {
                conns.remove(self.key);
            }
        }
    }
}

/// Closes the client connections of `pool` idle for `timeout`, until the
/// ORB is gone or shut down (which aborts the task).
async fn close_idle(
    pool: std::sync::Weak<ConnectionPool>,
    timeout: Duration,
    order: rustorb_cdr::ByteOrder,
) {
    let period = crate::idle::scan_period(timeout);
    loop {
        tokio::time::sleep(period).await;
        let Some(pool) = pool.upgrade() else {
            return;
        };
        let idle: Vec<_> = {
            let mut conns = pool.lock().unwrap();
            let idle: Vec<_> = conns
                .values_mut()
                .flat_map(|slot| slot.take(|c| c.choose_idle(timeout)))
                .collect();
            conns.retain(|_, slot| !slot.is_empty());
            idle
        };
        drop(pool);
        for conn in idle {
            trace::info!(
                "closing the connection to {}: idle for {timeout:?}",
                Peer(conn.endpoint())
            );
            tokio::spawn(async move { conn.close_idle(order).await });
        }
    }
}

/// Runs a MAIN_THREAD_MODEL request. Requests catch the panics of user
/// code themselves; this keeps the loop going if anything else panics.
fn run_job(job: Job) {
    let _ = panic::catch_unwind(AssertUnwindSafe(job));
}

/// Runs a reply callback that cannot go to the reply pool (the ORB is
/// destroyed, or it was dropped undelivered): on this thread, unless this
/// is a thread of a runtime, where the synchronous API the callback may
/// use fails; then on a thread of [`REPLY_FALLBACK`].
/// Sets SIGPIPE to be ignored, once, if nothing in the process has set it
/// (a Rust program ignores it already; a C++ one does not). The ORB writes
/// to sockets with `writev`, which raises SIGPIPE when the other side has
/// closed: the write should fail with EPIPE instead of ending the process.
#[cfg(unix)]
fn ignore_sigpipe() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: sigaction with a zeroed, then filled, struct; the old
        // action is kept unless it is the default one.
        unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(libc::SIGPIPE, std::ptr::null(), &mut old) == 0
                && old.sa_sigaction == libc::SIG_DFL
            {
                let mut ignore: libc::sigaction = std::mem::zeroed();
                ignore.sa_sigaction = libc::SIG_IGN;
                libc::sigemptyset(&mut ignore.sa_mask);
                libc::sigaction(libc::SIGPIPE, &ignore, std::ptr::null_mut());
            }
        }
    });
}

#[cfg(not(unix))]
fn ignore_sigpipe() {}

/// Starts Winsock, once. The first socket of a Windows process starts it
/// (`WSAStartup`, loading its providers): about 1 ms, which otherwise falls
/// on the first call, when the first connection is made. Starting it here
/// moves that time into ORB_init (the process takes as long as before) and
/// makes the first call as fast as the next connections. Started on a
/// thread of its own instead, it slowed down the first call of the C++ and
/// Python clients when the call came soon after ORB_init (#229). Binding a
/// UDP socket to the loopback starts it, as mio does.
#[cfg(windows)]
fn start_winsock() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        drop(std::net::UdpSocket::bind((
            std::net::Ipv4Addr::LOCALHOST,
            0,
        )));
    });
}

#[cfg(not(windows))]
fn start_winsock() {}

pub(crate) fn run_reply_job(job: Job) {
    if Handle::try_current().is_err() {
        run_job(job);
        return;
    }
    REPLY_FALLBACK
        .get_or_init(|| crate::pool::Pool::new(0, 64, Duration::from_secs(600)))
        .submit(job);
}

/// The threads of the reply callbacks of [`run_reply_job`], for every
/// ORB. Threads that stay, rather than one started for each callback: a
/// JVM called on a thread that ended right after crashed now and then on
/// Windows.
static REPLY_FALLBACK: std::sync::OnceLock<crate::pool::Pool> = std::sync::OnceLock::new();

/// See [`Orb::in_runtime`].
pub(crate) struct InRuntime<F> {
    handle: Handle,
    fut: std::pin::Pin<Box<F>>,
}

impl<F: Future> Future for InRuntime<F> {
    type Output = F::Output;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<F::Output> {
        let this = &mut *self;
        let _runtime = this.handle.enter();
        this.fut.as_mut().poll(cx)
    }
}

/// An `Option<Bidirectional>` in an atomic: 0 none, 1 `Normal`, 2 `Both`.
#[derive(Debug, Default)]
pub(crate) struct BidirOverride(std::sync::atomic::AtomicU8);

impl BidirOverride {
    pub(crate) fn get(&self) -> Option<crate::Bidirectional> {
        match self.0.load(Ordering::Acquire) {
            1 => Some(crate::Bidirectional::Normal),
            2 => Some(crate::Bidirectional::Both),
            _ => None,
        }
    }

    pub(crate) fn set(&self, value: Option<crate::Bidirectional>) {
        let v = match value {
            None => 0,
            Some(crate::Bidirectional::Normal) => 1,
            Some(crate::Bidirectional::Both) => 2,
        };
        self.0.store(v, Ordering::Release);
    }
}
