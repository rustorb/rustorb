//! The server side: listening endpoints, server connections and the
//! dispatch of requests to POAs.
//!
//! The I/O tasks only read and write GIOP messages, parse object keys and
//! find the target POA; user code (servants, servant managers, adapter
//! activators) always runs on the upcall pool, or on the main thread for
//! MAIN_THREAD_MODEL. Replies are written in the order they complete,
//! which need not be the order of the requests (omniORB does the same):
//! by the thread that made them when the socket takes them at once,
//! otherwise by a writer task per connection ([`Outbox`]).
//!
//! A TLS endpoint (SSLIOP, docs/ssliop.md) runs the handshake before the
//! connection is served, and then reads and writes through [`Tls`].
//!
//! Calls from the ORB to its own objects do not go through the network:
//! only the arguments are marshalled and the servant runs on the calling
//! thread ([`Server::call_direct`]), or, when the request may have to wait
//! or server interceptors see it, it is dispatched with a request header
//! as for a connection ([`Server::call_local`]); docs/colocated-calls.md.

use std::borrow::Cow;
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::net::SocketAddr;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc as std_mpsc};
use std::time::{Duration, Instant, SystemTime};

use rustorb_cdr::ByteOrder;
use rustorb_giop::{
    AlternateIiopAddress, BiDirIiopServiceContext, Body, CodeSetComponent, CodeSetComponentInfo,
    CodeSetContext, IiopProfile, Ior, ListenPoint, LocateReplyHeader, LocateRequestHeader,
    LocateStatus, Message, MessageEncoder, OutMessage, ReplyStatus, RequestHeader, RequestView,
    ServiceContext, SslSecTrans, TaggedComponent, TargetAddress, TargetRef, UnixTrans, Version,
    association_options, component_tag,
};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;

use crate::ObjectRef;
use crate::codeset::{CONVERSION_CHAR, NATIVE_CHAR, NATIVE_WCHAR};
use crate::connection::{Closed, Connection, Slot, Transport, summary};
use crate::fasthash::{FastMap, FastSet};
use crate::idle::{self, Stamp};
use crate::orb::OrbInner;
use crate::pi::{self, Interceptors, ServerEnding, ServerException, ServerRequestInfo};
use crate::poa::{
    Activity, BOOT_ID_LEN, CurrentGuard, Dispatch, Disposition, Etherealization, ManagerInner,
    ParsedKey, PoaError, PoaInner, PoaManager, SerialEntry, UpcallGuard, etherealize_all,
    is_main_thread, no_such_object, parse_key,
};
use crate::pool::{Job, Pool};
use crate::servant::{OBJECT_ID, ServerReply, location_forward_reply, system_exception_reply};
use crate::sock::{Stream, WriteHalf};
use crate::stats::{self, Counter};
use crate::stream::InStream;
use crate::tls::{self, Tls};
use crate::trace;
use crate::wire::{FirstRead, Here, Inbound, Lag, PeerAddr, ReadError, Received};

thread_local! {
    /// Set while a connection's reader task routes a request it read.
    static ON_READER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
use crate::{
    Bidirectional, CodeSets, CompletionStatus, EndpointAddr, Lifespan, Orb, Poa, Servant,
    ServantManagerError, SystemException, SystemExceptionKind, ThreadPolicy,
};

/// The identity of the RootPOA's manager (CORBA 3.1, 15.3.2.7).
const ROOT_MANAGER_ID: &str = "RootPOAManager";

/// The start of the identities of the managers `create_POA` makes.
const IMPLICIT_MANAGER_PREFIX: &str = "POAManager";

/// The POA managers that exist in the ORB.
#[derive(Default)]
struct Factory {
    managers: Vec<PoaManager>,
    next_implicit: u64,
}

/// The server side of an ORB, started with the RootPOA.
pub(crate) struct Server {
    orb: Weak<OrbInner>,
    boot_id: [u8; BOOT_ID_LEN],
    /// Host and port of each endpoint as published in IORs.
    published: Vec<(String, u16)>,
    /// The ports of the endpoints that listen on a loopback address or on
    /// every interface.
    loopback_ports: Vec<u16>,
    /// The same for the TLS endpoints.
    published_tls: Vec<(String, u16)>,
    loopback_tls_ports: Vec<u16>,
    /// The paths of the `giop:unix` endpoints, as published in IORs.
    published_unix: Vec<String>,
    /// The host name published with them.
    unix_host: String,
    /// The socket files of the `giop:unix` endpoints, removed at shutdown.
    #[cfg(unix)]
    unix_files: Mutex<Vec<crate::unix::SocketFile>>,
    /// Whether TLS clients must send a certificate.
    client_auth_required: bool,
    fixed_port: bool,
    order: ByteOrder,
    max_message_size: usize,
    /// [`crate::OrbOptions::spin_wait`].
    spin_wait: Duration,
    fragment_size: usize,
    max_requests: usize,
    /// [`crate::OrbOptions::follow_linger`] and [`crate::OrbOptions::follow_limit`].
    follow_linger: Duration,
    follow_limit: usize,
    /// Gives the reading of a connection back to its I/O task when the
    /// thread that keeps it off the poller is busy longer than
    /// `follow_linger`.
    lag: Lag,
    /// [`crate::OrbOptions::server_idle_timeout`].
    idle_timeout: Option<Duration>,
    root: OnceLock<Arc<PoaInner>>,
    /// Simple object keys registered with `Orb::register_object_key`, and
    /// the POA keys they stand for.
    simple_keys: Mutex<FastMap<Vec<u8>, Vec<u8>>>,
    pool: Mutex<Option<Pool>>,
    managers: Mutex<Vec<Weak<ManagerInner>>>,
    /// The POA managers that exist, for the `POAManagerFactory`.
    factory: Mutex<Factory>,
    connections: Mutex<HashMap<u64, Arc<ServerConn>>>,
    next_connection: AtomicU64,
    listeners: Mutex<Vec<JoinHandle<()>>>,
    shutting_down: AtomicBool,
    in_flight: Activity,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("published", &self.published)
            .finish_non_exhaustive()
    }
}

/// The code sets rustorb publishes in its IORs: UTF-8 for `char`, which
/// it converts to ISO 8859-1, and UTF-16 for `wchar`.
fn code_set_info() -> CodeSetComponentInfo {
    CodeSetComponentInfo {
        for_char_data: CodeSetComponent {
            native_code_set: NATIVE_CHAR,
            conversion_code_sets: CONVERSION_CHAR.to_vec(),
        },
        for_wchar_data: CodeSetComponent {
            native_code_set: NATIVE_WCHAR,
            conversion_code_sets: Vec::new(),
        },
    }
}

/// A random id for this start of the ORB. `RandomState` is seeded from the
/// operating system's random source.
fn new_boot_id() -> [u8; BOOT_ID_LEN] {
    let mut h = RandomState::new().build_hasher();
    if let Ok(t) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        h.write_u128(t.as_nanos());
    }
    h.write_u32(std::process::id());
    h.finish().to_be_bytes()
}

/// The host name of the machine, published when an endpoint names no host.
fn host_name() -> String {
    let candidates = [
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok(),
        std::env::var("HOSTNAME").ok(),
    ];
    candidates
        .into_iter()
        .flatten()
        .map(|h| h.trim().to_owned())
        .find(|h| !h.is_empty())
        .or_else(|| {
            let out = std::process::Command::new("hostname").output().ok()?;
            let name = String::from_utf8(out.stdout).ok()?.trim().to_owned();
            (!name.is_empty()).then_some(name)
        })
        .unwrap_or_else(|| "localhost".into())
}

fn initialize() -> SystemException {
    SystemException::new(SystemExceptionKind::INITIALIZE, 0, CompletionStatus::No)
}

/// The servant side of a reference to an object of this process, for
/// [`ObjectRef::call_typed`](crate::ObjectRef::call_typed): found from the
/// object key once and kept by the reference (as [`WeakTypedTarget`]).
pub(crate) struct TypedTarget {
    pub(crate) server: Arc<Server>,
    pub(crate) poa: Arc<PoaInner>,
    pub(crate) id: Arc<[u8]>,
}

impl TypedTarget {
    pub(crate) fn downgrade(&self) -> WeakTypedTarget {
        WeakTypedTarget {
            server: Arc::downgrade(&self.server),
            poa: Arc::downgrade(&self.poa),
            id: Arc::clone(&self.id),
        }
    }
}

/// A [`TypedTarget`] that keeps neither the server nor the POA alive.
#[derive(Clone)]
pub(crate) struct WeakTypedTarget {
    server: Weak<Server>,
    poa: Weak<PoaInner>,
    id: Arc<[u8]>,
}

impl WeakTypedTarget {
    pub(crate) fn upgrade(&self) -> Option<TypedTarget> {
        Some(TypedTarget {
            server: self.server.upgrade()?,
            poa: self.poa.upgrade()?,
            id: Arc::clone(&self.id),
        })
    }
}

impl Server {
    /// Opens the endpoints of `orb` and creates the RootPOA.
    /// `root_components` are the IOR interceptors' components of the
    /// RootPOA.
    pub(crate) fn start(
        orb: &Orb,
        root_components: Vec<TaggedComponent>,
    ) -> Result<Arc<Server>, SystemException> {
        let options = &orb.inner.options;
        let endpoints = if options.endpoints.is_empty()
            && options.tls_endpoints.is_empty()
            && options.unix_endpoints.is_empty()
        {
            vec![EndpointAddr {
                host: String::new(),
                port: 0,
            }]
        } else {
            options.endpoints.clone()
        };
        let tls_config = if options.tls_endpoints.is_empty() {
            None
        } else {
            Some(tls::server_config(&options.tls).map_err(|_| initialize())?)
        };
        let mut listeners = Vec::new();
        let mut published = Vec::new();
        let mut loopback_ports = Vec::new();
        let mut published_tls = Vec::new();
        let mut loopback_tls_ports = Vec::new();
        let plain = endpoints
            .iter()
            .map(|ep| (ep, false, options.endpoint_publish.as_ref()));
        let secure = options
            .tls_endpoints
            .iter()
            .map(|ep| (ep, true, options.tls_endpoint_publish.as_ref()));
        let mut first = [true, true];
        for (ep, is_tls, publish) in plain.chain(secure) {
            let bind_host = if ep.host.is_empty() {
                "0.0.0.0"
            } else {
                &ep.host
            };
            let listener =
                std::net::TcpListener::bind((bind_host, ep.port)).map_err(|_| initialize())?;
            listener.set_nonblocking(true).map_err(|_| initialize())?;
            // Accepted connections take the listener's buffer sizes.
            let socket = socket2::SockRef::from(&listener);
            if let Some(size) = options.socket_send_buffer {
                socket
                    .set_send_buffer_size(size)
                    .map_err(|_| initialize())?;
            }
            if let Some(size) = options.socket_receive_buffer {
                socket
                    .set_recv_buffer_size(size)
                    .map_err(|_| initialize())?;
            }
            let port = listener.local_addr().map_err(|_| initialize())?.port();
            let (published, loopback_ports) = if is_tls {
                (&mut published_tls, &mut loopback_tls_ports)
            } else {
                (&mut published, &mut loopback_ports)
            };
            if ep.host.is_empty() || is_loopback(&ep.host) {
                loopback_ports.push(port);
            }
            // The publish address applies to the first endpoint of its kind.
            let publish = publish.filter(|_| std::mem::take(&mut first[usize::from(is_tls)]));
            let host = match publish {
                Some(p) if !p.host.is_empty() => p.host.clone(),
                _ if !ep.host.is_empty() => ep.host.clone(),
                _ => host_name(),
            };
            let port = match publish {
                Some(p) if p.port != 0 => p.port,
                _ => port,
            };
            trace::info!(
                "listening on {}{}, published as {host}:{port}",
                listener
                    .local_addr()
                    .map_or_else(|_| format!("{bind_host}:{}", ep.port), |a| a.to_string()),
                if is_tls { " (TLS)" } else { "" }
            );
            listeners.push((Bound::Tcp(listener), is_tls));
            published.push((host, port));
        }
        #[cfg(not(unix))]
        let published_unix = if options.unix_endpoints.is_empty() {
            Vec::new()
        } else {
            // `giop:unix` is for Linux and macOS.
            return Err(initialize());
        };
        #[cfg(unix)]
        let mut published_unix = Vec::new();
        #[cfg(unix)]
        let mut unix_files = Vec::new();
        #[cfg(unix)]
        for spec in &options.unix_endpoints {
            let path = crate::unix::socket_path(spec).map_err(|e| {
                trace::info!("cannot make a giop:unix endpoint for {spec:?}: {e}");
                initialize()
            })?;
            let text = path.to_str().ok_or_else(initialize)?.to_owned();
            if published_unix.contains(&text) {
                continue;
            }
            let (listener, file) = crate::unix::bind(&path).map_err(|e| {
                trace::info!("cannot listen on giop:unix:{text}: {e}");
                initialize()
            })?;
            listener.set_nonblocking(true).map_err(|_| initialize())?;
            trace::info!("listening on giop:unix:{text}");
            listeners.push((Bound::Unix(listener), false));
            unix_files.push(file);
            published_unix.push(text);
        }
        let server = Arc::new(Server {
            orb: Arc::downgrade(&orb.inner),
            boot_id: new_boot_id(),
            published,
            loopback_ports,
            published_unix,
            #[cfg(unix)]
            unix_host: crate::unix::host().to_owned(),
            #[cfg(not(unix))]
            unix_host: String::new(),
            #[cfg(unix)]
            unix_files: Mutex::new(unix_files),
            published_tls,
            loopback_tls_ports,
            client_auth_required: options.tls.client_auth == crate::ClientAuth::Required,
            fixed_port: endpoints
                .iter()
                .chain(&options.tls_endpoints)
                .any(|ep| ep.port != 0),
            order: options.byte_order,
            max_message_size: options.max_message_size,
            spin_wait: options.spin_wait,
            fragment_size: options.fragment_size,
            max_requests: options.max_requests_per_connection.max(1),
            follow_linger: options.follow_linger,
            follow_limit: if options.follow_linger.is_zero() {
                0
            } else {
                options.follow_limit
            },
            lag: Lag::new(options.follow_linger),
            idle_timeout: options.server_idle_timeout,
            root: OnceLock::new(),
            simple_keys: Mutex::new(FastMap::default()),
            pool: Mutex::new(Some(Pool::new(
                options.min_server_threads,
                options.max_server_threads,
                options.server_thread_idle_timeout,
            ))),
            managers: Mutex::new(Vec::new()),
            factory: Mutex::default(),
            connections: Mutex::new(HashMap::new()),
            next_connection: AtomicU64::new(0),
            listeners: Mutex::new(Vec::new()),
            shutting_down: AtomicBool::new(false),
            in_flight: Activity::default(),
        });
        let manager = server
            .create_manager(ROOT_MANAGER_ID)
            .expect("the first POA manager");
        let _ = server.root.set(
            PoaInner::new_root(manager, server.boot_id, root_components)
                .expect("a new POA manager takes POAs"),
        );

        let handle = orb.inner.handle.clone();
        let _entered = handle.enter();
        let mut tasks = Vec::new();
        let limit = (options.max_server_connections > 0)
            .then(|| Arc::new(Semaphore::new(options.max_server_connections)));
        for (listener, is_tls) in listeners {
            let listener = match listener {
                Bound::Tcp(l) => Listener::Tcp(TcpListener::from_std(l).map_err(|_| initialize())?),
                #[cfg(unix)]
                Bound::Unix(l) => {
                    Listener::Unix(tokio::net::UnixListener::from_std(l).map_err(|_| initialize())?)
                }
            };
            let tls = tls_config.clone().filter(|_| is_tls);
            tasks.push(handle.spawn(accept_loop(
                Arc::downgrade(&server),
                listener,
                tls,
                limit.clone(),
            )));
        }
        if let Some(timeout) = server.idle_timeout {
            tasks.push(handle.spawn(close_idle(Arc::downgrade(&server), timeout)));
        }
        *server.listeners.lock().unwrap() = tasks;
        Ok(server)
    }

    pub(crate) fn root(&self) -> &Arc<PoaInner> {
        self.root
            .get()
            .expect("the RootPOA is created with the server")
    }

    /// Makes requests with the object key `simple` go to the object with
    /// the POA key `target` (`None` removes the entry).
    pub(crate) fn set_simple_key(&self, simple: &[u8], target: Option<Vec<u8>>) {
        let mut keys = self.simple_keys.lock().unwrap();
        match target {
            Some(target) => keys.insert(simple.to_vec(), target),
            None => keys.remove(simple),
        };
    }

    /// Whether some endpoint listens on a port given in the options.
    pub(crate) fn has_fixed_port(&self) -> bool {
        self.fixed_port
    }

    /// Host and port of each endpoint, as published in IORs.
    pub(crate) fn published(&self) -> &[(String, u16)] {
        &self.published
    }

    /// Host and port of each TLS endpoint, as published in IORs.
    pub(crate) fn published_tls(&self) -> &[(String, u16)] {
        &self.published_tls
    }

    /// The path of each `giop:unix` endpoint, as published in IORs.
    pub(crate) fn published_unix(&self) -> &[String] {
        &self.published_unix
    }

    /// `create_POAManager`: a new manager with the identity `id`.
    pub(crate) fn create_manager(self: &Arc<Self>, id: &str) -> Result<PoaManager, PoaError> {
        let mut factory = self.factory.lock().unwrap();
        if factory.managers.iter().any(|m| m.inner.id() == id) {
            return Err(PoaError::ManagerAlreadyExists);
        }
        let manager = PoaManager::new(self, id.to_owned());
        factory.managers.push(manager.clone());
        trace::info!("created POA manager {id:?}");
        Ok(manager)
    }

    /// The manager `create_POA` makes when given none, with an identity
    /// not in use.
    pub(crate) fn create_implicit_manager(self: &Arc<Self>) -> PoaManager {
        let mut factory = self.factory.lock().unwrap();
        let id = loop {
            factory.next_implicit += 1;
            let id = format!("{IMPLICIT_MANAGER_PREFIX}{}", factory.next_implicit);
            if !factory.managers.iter().any(|m| m.inner.id() == id) {
                break id;
            }
        };
        let manager = PoaManager::new(self, id);
        factory.managers.push(manager.clone());
        manager
    }

    pub(crate) fn list_managers(&self) -> Vec<PoaManager> {
        self.factory.lock().unwrap().managers.clone()
    }

    pub(crate) fn find_manager(&self, id: &str) -> Option<PoaManager> {
        let factory = self.factory.lock().unwrap();
        factory
            .managers
            .iter()
            .find(|m| m.inner.id() == id)
            .cloned()
    }

    /// A manager was destroyed with the last of its POAs.
    pub(crate) fn factory_remove(&self, manager: &ManagerInner) {
        let mut factory = self.factory.lock().unwrap();
        factory
            .managers
            .retain(|m| !std::ptr::eq(Arc::as_ptr(&m.inner), manager));
    }

    pub(crate) fn register_manager(&self, manager: &Arc<ManagerInner>) {
        let mut managers = self.managers.lock().unwrap();
        managers.retain(|m| m.strong_count() > 0);
        managers.push(Arc::downgrade(manager));
    }

    /// Runs `job` on the upcall pool.
    pub(crate) fn submit(&self, job: Job) {
        if let Some(pool) = &*self.pool.lock().unwrap() {
            pool.submit(job);
        }
    }

    /// An IOR for `key` with one IIOP 1.2 profile: the first endpoint, the
    /// code sets, the first TLS endpoint (`TAG_SSL_SEC_TRANS`), the
    /// `giop:unix` endpoints (`TAG_OMNIORB_UNIX_TRANS`) and the other
    /// endpoints as alternate addresses. With `giop:unix` endpoints only,
    /// the profile has the host name and port 0. With TLS endpoints only,
    /// the profile has the host of the first one and port 0. A TLS
    /// endpoint the first profile cannot carry (another host, or not the
    /// first) gets a profile of its own.
    ///
    /// `extra` are the components of the IOR interceptors, added to every
    /// profile after those.
    pub(crate) fn ior(
        &self,
        type_id: &str,
        key: Vec<u8>,
        extra: &[TaggedComponent],
    ) -> Result<Ior, SystemException> {
        let marshal =
            |_| SystemException::new(SystemExceptionKind::MARSHAL, 0, CompletionStatus::No);
        let (host, port) = match (self.published.first(), self.published_tls.first()) {
            (Some((host, port)), _) => (host.clone(), *port),
            (None, Some((host, _))) => (host.clone(), 0),
            // `giop:unix` endpoints only, like omniORB.
            (None, None) => (self.unix_host.clone(), 0),
        };
        let mut components = vec![code_set_info().to_component(self.order).map_err(marshal)?];
        let mut tls = self.published_tls.iter();
        let mut rest_tls = Vec::new();
        if let Some((tls_host, tls_port)) = tls.next() {
            if tls_host.eq_ignore_ascii_case(&host) {
                components.push(self.ssl_component(*tls_port).map_err(marshal)?);
            } else {
                rest_tls.push((tls_host, *tls_port));
            }
        }
        rest_tls.extend(tls.map(|(h, p)| (h, *p)));
        for path in &self.published_unix {
            let unix = UnixTrans {
                host: self.unix_host.clone(),
                path: path.clone(),
            };
            components.push(unix.to_component(self.order).map_err(marshal)?);
        }
        for (host, port) in self.published.iter().skip(1) {
            let alternate = AlternateIiopAddress {
                host: host.clone(),
                port: *port,
            };
            components.push(alternate.to_component(self.order).map_err(marshal)?);
        }
        components.extend_from_slice(extra);
        let mut profiles = vec![
            IiopProfile {
                version: Version::V1_2,
                host,
                port,
                object_key: key.clone(),
                components,
            }
            .to_tagged_profile(self.order)
            .map_err(marshal)?,
        ];
        for (host, port) in rest_tls {
            let mut components = vec![
                code_set_info().to_component(self.order).map_err(marshal)?,
                self.ssl_component(port).map_err(marshal)?,
            ];
            components.extend_from_slice(extra);
            let profile = IiopProfile {
                version: Version::V1_2,
                host: host.clone(),
                port: 0,
                object_key: key.clone(),
                components,
            };
            profiles.push(profile.to_tagged_profile(self.order).map_err(marshal)?);
        }
        Ok(Ior {
            type_id: type_id.to_owned(),
            profiles,
        })
    }

    /// The `TAG_SSL_SEC_TRANS` component of the TLS endpoint at `port`:
    /// protection, and trust in the target and (optionally) the client,
    /// the same options omniORB publishes; unprotected IIOP is supported
    /// too when there are plain endpoints.
    fn ssl_component(&self, port: u16) -> rustorb_giop::Result<rustorb_giop::TaggedComponent> {
        use association_options::*;
        let mut requires = INTEGRITY | CONFIDENTIALITY | ESTABLISH_TRUST_IN_TARGET;
        let mut supports = requires | ESTABLISH_TRUST_IN_CLIENT;
        if !self.published.is_empty() {
            supports |= NO_PROTECTION;
        }
        if self.client_auth_required {
            requires |= ESTABLISH_TRUST_IN_CLIENT;
        }
        SslSecTrans {
            target_supports: supports,
            target_requires: requires,
            port,
        }
        .to_component(self.order)
    }

    fn orb(&self) -> Option<Orb> {
        self.orb.upgrade().map(|inner| Orb { inner })
    }

    fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Acquire)
    }

    /// The POA and ObjectId a key denotes. Without `orb`, a POA that only
    /// an adapter activator could create is [`Lookup::NeedsActivator`];
    /// with it, the activators are called (user code).
    fn find(&self, key: &[u8], orb: Option<&Orb>) -> Result<(Arc<PoaInner>, Vec<u8>), Lookup> {
        let alias;
        let key = match parse_key(key) {
            ParsedKey::Simple(simple) => {
                alias = self
                    .simple_keys
                    .lock()
                    .unwrap()
                    .get(simple)
                    .cloned()
                    .ok_or(Lookup::Missing)?;
                &alias[..]
            }
            _ => key,
        };
        let ParsedKey::Poa { path, boot_id, id } = parse_key(key) else {
            return Err(Lookup::Missing);
        };
        let mut poa = Arc::clone(self.root());
        for name in path {
            poa = match orb {
                Some(orb) => poa
                    .find_or_activate_child(orb, name)
                    .ok_or(Lookup::Missing)?,
                None => poa.child(name).map_err(|activator| {
                    if activator {
                        Lookup::NeedsActivator
                    } else {
                        Lookup::Missing
                    }
                })?,
            };
        }
        let lifespan_matches = match (poa.policies().lifespan, boot_id) {
            (Lifespan::Persistent, None) => true,
            (Lifespan::Transient, Some(boot_id)) => boot_id == self.boot_id,
            _ => false,
        };
        if !lifespan_matches || poa.is_destroyed() {
            return Err(Lookup::Missing);
        }
        Ok((poa, id.to_vec()))
    }

    fn ticket(self: &Arc<Self>, permit: Option<OwnedSemaphorePermit>) -> Ticket {
        self.in_flight.arrive();
        Ticket {
            server: Arc::clone(self),
            _permit: permit,
        }
    }

    async fn on_request(
        self: &Arc<Self>,
        conn: &Arc<ServerConn>,
        version: Version,
        header: ReqHead,
        body: Body,
    ) {
        if self.is_shutting_down() {
            // Not processed: the CloseConnection that follows tells the
            // client it may send the request again.
            return;
        }
        let Ok(permit) = Arc::clone(&conn.permits).acquire_owned().await else {
            return;
        };
        if let Some((key, request)) = self.prepare(conn, version, header, body, permit) {
            // Behind the requests a thread queued before it gave the
            // reading back, so as not to overtake them.
            let Some((key, request)) = queue_behind(conn, key, request) else {
                return;
            };
            // A request given to an upcall thread from here may leave
            // the reading to it (`schedule_upcall`).
            ON_READER.set(true);
            self.route(key, request);
            ON_READER.set(false);
        }
    }

    /// [`on_request`](Self::on_request) for a connection that carries
    /// requests both ways (bidirectional GIOP): the reader does not wait
    /// for a place under `max_requests_per_connection`, since the replies
    /// that would free one may come after this request on the same
    /// stream.
    pub(crate) fn on_request_detached(
        self: &Arc<Self>,
        conn: &Arc<ServerConn>,
        version: Version,
        header: ReqHead,
        body: Body,
    ) {
        if self.is_shutting_down() {
            return;
        }
        match Arc::clone(&conn.permits).try_acquire_owned() {
            Ok(permit) => {
                if let Some((key, request)) = self.prepare(conn, version, header, body, permit) {
                    self.route(key, request);
                }
            }
            Err(_) => {
                let server = Arc::clone(self);
                let conn = Arc::clone(conn);
                tokio::spawn(async move {
                    server.on_request(&conn, version, header, body).await;
                });
            }
        }
    }

    /// A `LocateRequest` that came over a connection this ORB opened and
    /// offered for bidirectional GIOP.
    pub(crate) fn on_locate_request(
        self: &Arc<Self>,
        conn: &Arc<ServerConn>,
        version: Version,
        header: &LocateRequestHeader,
    ) {
        self.on_locate(conn, version, header);
    }

    /// The server side of `client`, a connection this ORB opened, for
    /// requests from the server over it, and the `BI_DIR_IIOP` context
    /// that offers it: the host and port of each endpoint, as published.
    pub(crate) fn serve_connection(
        self: &Arc<Self>,
        client: &Arc<Connection>,
        inbound: Arc<Inbound>,
        handle: Handle,
    ) -> (Arc<ServerConn>, Option<ServiceContext>) {
        let listen_points: Vec<ListenPoint> = self
            .published
            .iter()
            .chain(&self.published_tls)
            .map(|(host, port)| ListenPoint {
                host: host.clone(),
                port: *port,
            })
            .collect();
        let context = BiDirIiopServiceContext { listen_points }
            .to_service_context(self.order)
            .ok();
        let conn = Arc::new(ServerConn {
            inbound,
            out: Out::Client(Arc::downgrade(client), handle),
            code_sets: OnceLock::new(),
            requests: Mutex::default(),
            cancelled: AtomicUsize::new(0),
            version: AtomicVersion::new(Version::V1_2),
            permits: Arc::new(Semaphore::new(self.max_requests)),
            writer: Mutex::new(None),
            max_message_size: self.max_message_size,
            fragment_size: self.fragment_size,
            last_used: Stamp::new(),
            bidir: OnceLock::new(),
            originated: true,
            queue: Mutex::default(),
        });
        (conn, context)
    }

    /// Takes the offer of bidirectional GIOP a client made on `conn` with
    /// `ctx`, if this ORB accepts such offers: calls to the objects at the
    /// client's listen points go over `conn` from now on. A listen point
    /// that this ORB has a usable connection to already keeps it (see
    /// docs/bidir-giop.md).
    fn take_bidir(&self, conn: &Arc<ServerConn>, ctx: &[ServiceContext]) {
        let Some(found) = BiDirIiopServiceContext::find(ctx) else {
            return;
        };
        let peer = conn.inbound.peer();
        let Some(orb) = self.orb() else { return };
        if !orb.accepts_bidir() {
            trace::debug!(
                "{peer} offered its connection for bidirectional GIOP: not accepted \
                 (-ORBacceptBiDirectionalGIOP 0)"
            );
            return;
        }
        let Out::Box(out) = &conn.out else { return };
        let listen_points = match found {
            Ok(ctx) => ctx.listen_points,
            Err(e) => {
                trace::info!("{peer} sent a BI_DIR_IIOP context that cannot be read: {e}");
                return;
            }
        };
        if listen_points.is_empty() {
            return;
        }
        let tls = out.tls.is_some();
        let transport = if tls { Transport::Tls } else { Transport::Tcp };
        let pool = Arc::downgrade(&orb.inner.connections);
        let client = conn.bidir.get_or_init(|| {
            let first = &listen_points[0];
            Connection::accepted(
                (first.host.clone(), first.port, transport),
                Arc::clone(&conn.inbound),
                Arc::clone(out),
                pool,
            )
        });
        if !client.is_usable() {
            return;
        }
        let mut conns = orb.inner.connections.lock().unwrap();
        for lp in &listen_points {
            // A TLS connection also serves the plain address.
            let keys = [
                (lp.host.clone(), lp.port, transport),
                (lp.host.clone(), lp.port, Transport::Tcp),
            ];
            for key in keys.into_iter().take(if tls { 2 } else { 1 }) {
                match conns.get(&key) {
                    Some(slot) if slot.has(client) => {}
                    Some(slot) if slot.usable().next().is_some() => {
                        trace::info!(
                            "{peer} offered {}:{} for bidirectional GIOP: not taken, a \
                             connection to it is open already",
                            lp.host,
                            lp.port
                        );
                    }
                    _ => {
                        trace::info!(
                            "calls to {}:{}{} go over the connection from {peer} \
                             (bidirectional GIOP)",
                            lp.host,
                            lp.port,
                            if key.2 == Transport::Tls {
                                " (TLS)"
                            } else {
                                ""
                            }
                        );
                        conns.insert(key, Slot::only(Arc::clone(client)));
                    }
                }
            }
        }
    }

    /// Makes a request read off `conn` ready to go to its POA. `None` when
    /// it has been answered already, or is dropped because the server is
    /// shutting down.
    fn prepare(
        self: &Arc<Self>,
        conn: &Arc<ServerConn>,
        version: Version,
        header: ReqHead,
        body: Body,
        permit: OwnedSemaphorePermit,
    ) -> Option<(ObjKey, Incoming)> {
        let code_sets = conn.code_sets_for(version, || header.contexts().get());
        conn.saw_version(version);
        if version >= Version::V1_2 && !conn.originated && header.may_offer_bidir() {
            self.take_bidir(conn, &header.contexts().get());
        }
        trace::debug!(
            "request {:?} (id {}{}) from {}, GIOP {}.{}",
            header.operation(),
            header.request_id(),
            if header.response_expected() {
                ""
            } else {
                ", oneway"
            },
            conn.inbound.peer(),
            version.major,
            version.minor
        );
        let ticket = self.ticket(Some(permit));
        if self.is_shutting_down() {
            // Checked again under the ticket: a shutdown that began after
            // the check in `on_request` may have destroyed the POAs, and
            // one that begins from here on waits for this request.
            return None;
        }
        if !conn.begin(header.request_id(), header.response_expected()) {
            trace::debug!(
                "request {:?} (id {}) not processed: CloseConnection sent",
                header.operation(),
                header.request_id()
            );
            return None;
        }
        let reply = ReplyTo::new(
            conn,
            version,
            self.order,
            header.request_id(),
            header.response_flags(),
        );
        let Some(key) = header.key() else {
            reply.system(&no_such_object());
            return None;
        };
        let (operation, contexts) = header.into_parts();
        let request = Incoming {
            operation,
            body,
            code_sets,
            contexts,
            reply,
            callback: conn.originated,
            _ticket: ticket,
        };
        Some((key, request))
    }

    /// Finds the POA of a request, on an I/O task, and hands the request
    /// to it.
    fn route(self: &Arc<Self>, key: ObjKey, request: Incoming) {
        match self.find(&key, None) {
            Ok((poa, id)) => self.admit(&poa, id, request),
            Err(Lookup::Missing) => self.refuse(request, no_such_object()),
            Err(Lookup::NeedsActivator) => {
                // Adapter activators are user code: find the POA on an
                // upcall thread.
                let server = Arc::clone(self);
                self.submit(Box::new(move || {
                    let found = server
                        .orb()
                        .and_then(|orb| server.find(&key, Some(&orb)).ok());
                    match found {
                        Some((poa, id)) => server.admit(&poa, id, request),
                        None => server.refuse(request, no_such_object()),
                    }
                }));
            }
        }
    }

    /// Hands a request to the manager of its POA, which runs, holds or
    /// refuses it.
    fn admit(self: &Arc<Self>, poa: &Arc<PoaInner>, id: Vec<u8>, request: Incoming) {
        if request.callback && !takes_callbacks(poa) {
            self.refuse(request, not_bidirectional());
            return;
        }
        let server = Arc::clone(self);
        let target = Arc::clone(poa);
        let dispatch: Dispatch = Box::new(move |disposition| match disposition {
            Disposition::Run => server.schedule_upcall(&target, id, request),
            Disposition::Reject(e) => server.refuse(request, e),
        });
        poa.manager.inner.dispatch(dispatch);
    }

    /// Runs a request on the thread the thread policy of `poa` asks for.
    /// An upcall thread that answered a request of a connection goes on to
    /// read the connection's next request ([`follow`](Self::follow)).
    fn schedule_upcall(self: &Arc<Self>, poa: &Arc<PoaInner>, id: Vec<u8>, request: Incoming) {
        if !matches!(poa.policies().thread, ThreadPolicy::OrbCtrl) {
            let job = self.upcall_job(poa, id, request);
            self.schedule(poa, job);
            return;
        }
        let server = Arc::clone(self);
        let poa = Arc::clone(poa);
        let conn = request.reply.conn();
        if let Some(conn) = &conn {
            // Given by the connection's reader task: the thread that runs
            // the request reads the next one, so the task stops reading
            // until then (the requests that follow need no hand-over).
            if ON_READER.get()
                && self.follow_limit > 0
                && !conn.originated
                && conn.bidir.get().is_none()
                && conn.inbound.pause()
            {
                self.lag.watch(&conn.inbound);
            }
        }
        self.submit(Box::new(move || {
            server.upcall(&poa, &id, request);
            if let Some(conn) = conn {
                server.follow(&conn);
            }
        }));
    }

    /// Leader / follower: an upcall thread that answered a request of
    /// `conn` reads the connection's next request itself and runs it, so
    /// that the request needs no hand-over from the I/O task to the pool.
    /// While it runs one, nobody reads the connection (it stays off the
    /// poller) unless the thread takes longer than the linger
    /// ([`Lag`]); with calls to the client over the connection
    /// (bidirectional GIOP), the I/O task reads meanwhile, since their
    /// replies come over it.
    /// The thread waits [`crate::OrbOptions::follow_linger`] at most for a
    /// request, and stops when the pool has queued work (which other
    /// connections wait for), after [`crate::OrbOptions::follow_limit`] requests,
    /// or when the I/O task reads the connection. See
    /// docs/read-ownership.md.
    fn follow(self: &Arc<Self>, conn: &Arc<ServerConn>) {
        if conn.originated {
            // The client connection's reader reads.
            return;
        }
        stats::count(Counter::follows);
        let off = conn.bidir.get().is_none();
        let busy = || {
            let keep = conn.inbound.busy(off);
            if keep && off {
                self.lag.watch(&conn.inbound);
            }
            keep
        };
        let mut limited = true;
        // The thread still holds the reading: it queued the last request
        // instead of handling it.
        let mut holding = false;
        for _ in 0..self.follow_limit {
            if self.is_shutting_down() {
                limited = false;
                break;
            }
            if self.pool_has_queued() {
                stats::count(Counter::follow_stops_queued);
                limited = false;
                break;
            }
            let Ok(permit) = Arc::clone(&conn.permits).try_acquire_owned() else {
                limited = false;
                break;
            };
            if !holding && !conn.inbound.claim() {
                return;
            }
            holding = false;
            let (version, message) = match conn.inbound.read_here(
                Some(Instant::now() + self.follow_linger),
                FirstRead::AsBefore,
            ) {
                Here::Message(version, message) => (version, message),
                Here::TimedOut | Here::HandedBack => return,
            };
            conn.last_used.touch();
            let keep = match message {
                Received::Request(view, body) => {
                    stats::count(Counter::follow_requests);
                    let head = ReqHead::View(view);
                    match self.prepare(conn, version, head, body, permit) {
                        Some((key, request)) => match self.queue(conn, key, request) {
                            None => {
                                holding = true;
                                continue;
                            }
                            Some((key, request)) => {
                                let keep = busy();
                                self.route_here(key, request);
                                keep
                            }
                        },
                        None => busy(),
                    }
                }
                Received::Message(Message::Request { header, body }) => {
                    stats::count(Counter::follow_requests);
                    let head = ReqHead::Owned(header);
                    match self.prepare(conn, version, head, body, permit) {
                        Some((key, request)) => match self.queue(conn, key, request) {
                            None => {
                                holding = true;
                                continue;
                            }
                            Some((key, request)) => {
                                let keep = busy();
                                self.route_here(key, request);
                                keep
                            }
                        },
                        None => busy(),
                    }
                }
                Received::Message(Message::LocateRequest(header)) => {
                    let keep = busy();
                    self.on_locate(conn, version, &header);
                    keep
                }
                Received::Message(Message::CancelRequest(header)) => {
                    let keep = busy();
                    conn.cancel_request(header.request_id);
                    keep
                }
                other => {
                    conn.inbound.give_back(version, other);
                    return;
                }
            };
            if !keep {
                return;
            }
        }
        if limited {
            stats::count(Counter::follow_stops_limit);
        }
        conn.inbound.release();
    }

    /// Puts `request`, which the thread holding `conn`'s reading read, in
    /// the connection's queue when requests are streaming in or the queue
    /// is being handled already (so that it does not overtake them), and
    /// returns `None`: the thread reads on. Otherwise hands it back for the
    /// thread to handle itself. See docs/oneway-pipeline.md.
    fn queue(
        self: &Arc<Self>,
        conn: &Arc<ServerConn>,
        key: ObjKey,
        request: Incoming,
    ) -> Option<(ObjKey, Incoming)> {
        if conn.bidir.get().is_some() {
            return Some((key, request));
        }
        let mut queue = conn.queue.lock().unwrap();
        if queue.running {
            // A long upcall holds the queue up: what waits behind it, and
            // this request, go to threads of their own, as the requests
            // behind a long one do on a connection the task reads
            // (wire::Lag).
            if queue
                .since
                .is_some_and(|t| t.elapsed() > self.follow_linger * 2)
            {
                let stuck: Vec<_> = queue.items.drain(..).collect();
                drop(queue);
                stats::count(Counter::queue_overdue);
                for (key, request) in stuck.into_iter().chain([(key, request)]) {
                    let server = Arc::clone(self);
                    self.submit(Box::new(move || server.route_here(key, request)));
                }
                return None;
            }
            queue.items.push_back((key, request));
            stats::count(Counter::queue_pushes);
            return None;
        }
        if !conn.inbound.streaming() {
            return Some((key, request));
        }
        queue.items.push_back((key, request));
        queue.running = true;
        drop(queue);
        stats::count(Counter::queue_pushes);
        stats::count(Counter::queue_runs);
        let server = Arc::clone(self);
        let conn = Arc::clone(conn);
        self.submit(Box::new(move || server.run_queue(&conn)));
        None
    }

    /// Handles the requests in `conn`'s queue in order until it is empty
    /// ([`queue`](Self::queue)), on a pool thread.
    fn run_queue(self: &Arc<Self>, conn: &Arc<ServerConn>) {
        loop {
            let (key, request) = {
                let mut queue = conn.queue.lock().unwrap();
                match queue.items.pop_front() {
                    Some(item) => {
                        queue.since = Some(Instant::now());
                        item
                    }
                    None => {
                        queue.running = false;
                        queue.since = None;
                        return;
                    }
                }
            };
            self.route_here(key, request);
        }
    }

    /// Like [`route`](Self::route), on an upcall thread: runs the request
    /// on this thread when its POA is ORB_CTRL_MODEL and its manager lets
    /// it run at once.
    fn route_here(self: &Arc<Self>, key: ObjKey, request: Incoming) {
        let found = match self.find(&key, None) {
            Err(Lookup::NeedsActivator) => match self.orb() {
                Some(orb) => self.find(&key, Some(&orb)),
                None => Err(Lookup::Missing),
            },
            found => found,
        };
        let Ok((poa, id)) = found else {
            self.refuse(request, no_such_object());
            return;
        };
        if request.callback && !takes_callbacks(&poa) {
            self.refuse(request, not_bidirectional());
            return;
        }
        if !matches!(poa.policies().thread, ThreadPolicy::OrbCtrl) {
            self.admit(&poa, id, request);
            return;
        }
        // An active manager runs it at once, as `dispatch` would, without
        // the closure and the slot below (a colocated call does the same).
        if poa.manager.inner.is_active() {
            self.upcall(&poa, &id, request);
            return;
        }
        // The verdict comes at once, or later from another thread (a
        // holding manager): then the request is scheduled as usual.
        let here = Arc::new(Mutex::new(RunHere {
            waiting: true,
            request: None,
        }));
        let slot = Arc::clone(&here);
        let server = Arc::clone(self);
        let target = Arc::clone(&poa);
        poa.manager
            .inner
            .dispatch(Box::new(move |disposition| match disposition {
                Disposition::Run => {
                    let mut slot = slot.lock().unwrap();
                    if slot.waiting {
                        slot.request = Some((id, request));
                    } else {
                        drop(slot);
                        server.schedule_upcall(&target, id, request);
                    }
                }
                Disposition::Reject(e) => server.refuse(request, e),
            }));
        let run = {
            let mut here = here.lock().unwrap();
            here.waiting = false;
            here.request.take()
        };
        if let Some((id, request)) = run {
            self.upcall(&poa, &id, request);
        }
    }

    fn pool_has_queued(&self) -> bool {
        self.pool
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(Pool::has_queued)
    }

    fn upcall_job(self: &Arc<Self>, poa: &Arc<PoaInner>, id: Vec<u8>, request: Incoming) -> Job {
        let server = Arc::clone(self);
        let poa = Arc::clone(poa);
        Box::new(move || server.upcall(&poa, &id, request))
    }

    /// Runs `job` on the thread the thread policy of `poa` asks for.
    fn schedule(self: &Arc<Self>, poa: &Arc<PoaInner>, job: Job) {
        match poa.policies().thread {
            ThreadPolicy::OrbCtrl => self.submit(job),
            ThreadPolicy::SingleThread => poa.run_serially(self, job),
            ThreadPolicy::MainThread => {
                if let Some(orb) = self.orb.upgrade() {
                    orb.push_main(job);
                }
            }
        }
    }

    /// Answers a request that does not reach a servant with `e`. With
    /// server interceptors, the request goes through them first, on an
    /// upcall thread.
    fn refuse(self: &Arc<Self>, request: Incoming, e: SystemException) {
        let pi = self
            .orb()
            .and_then(|orb| orb.interceptors())
            .filter(|pi| pi.has_server());
        let Some(pi) = pi else {
            request.reply.system(&e);
            return;
        };
        let server = Arc::clone(self);
        self.submit(Box::new(move || {
            let Some(orb) = server.orb() else { return };
            let Incoming {
                operation,
                contexts,
                reply,
                _ticket,
                ..
            } = request;
            let contexts = contexts.get();
            let info = ServerRequestInfo::new(
                &pi,
                pi::ServerRequest {
                    request_id: reply.request_id,
                    operation: &operation,
                    response_expected: reply.response,
                    sync_scope: reply.sync_scope,
                    orb: &orb,
                    target: None,
                    contexts: &contexts,
                },
            );
            let end = match pi::receive_request_service_contexts(&pi, &info) {
                Err(end) => end,
                Ok(()) => pi::send_reply(
                    &pi,
                    &info,
                    ServerEnding::Exception(ServerException::System(e)),
                ),
            };
            send_ending(reply, end, None, &info);
        }));
    }

    /// Finds the servant and calls it, on the thread the request runs on.
    fn upcall(self: &Arc<Self>, poa: &Arc<PoaInner>, id: &[u8], request: Incoming) {
        if request.reply.is_cancelled() {
            return;
        }
        let Some(orb) = self.orb() else { return };
        if let Some(pi) = orb.interceptors().filter(|pi| pi.has_server()) {
            self.upcall_pi(&pi, orb, poa, id, request);
            return;
        }
        let Incoming {
            operation,
            body,
            code_sets,
            mut reply,
            _ticket,
            ..
        } = request;
        let _poa_activity = poa.activity().enter();
        let _manager_activity = poa.manager.inner.activity().enter();
        let out = match ServerReply::new(reply.version, self.order, reply.request_id, code_sets) {
            Ok(out) => out,
            Err(e) => {
                reply.system(&e);
                return;
            }
        };
        let ended = self.run_servant(&orb, poa, id, &operation, &body, out, || reply.ack());
        match ended {
            // Oneway (or answered already, SYNC_WITH_SERVER): no reply to
            // make.
            Upcall::Reply(_) if !reply.response => {}
            Upcall::Reply(out) => match out.finish() {
                Ok(msg) => {
                    trace::debug!("request {operation:?} (id {}) done", reply.request_id);
                    reply.send(msg)
                }
                Err(e) => reply.system(&e),
            },
            Upcall::System(e) => reply.system(&e),
            Upcall::Forward(to) => reply.forward(to.ior()),
        }
    }

    /// The part of an upcall without server interceptors that does not
    /// depend on where the reply goes: finds the servant (`ack` runs once
    /// it is found), and runs the operation, writing the result to `out`.
    #[allow(clippy::too_many_arguments)]
    fn run_servant(
        self: &Arc<Self>,
        orb: &Orb,
        poa: &Arc<PoaInner>,
        id: &[u8],
        operation: &str,
        body: &Body,
        mut out: ServerReply,
        ack: impl FnOnce(),
    ) -> Upcall {
        let adapter = Poa {
            orb: orb.clone(),
            inner: Arc::clone(poa),
        };
        let resolved = match poa.resolve(&adapter, self, id, operation) {
            Ok(resolved) => resolved,
            Err(ServantManagerError::ForwardRequest(to)) => return Upcall::Forward(to),
            Err(ServantManagerError::System(e)) => return Upcall::System(e),
        };
        ack();
        let mut input = InStream {
            dec: body.decoder(),
            code_sets: out.code_sets(),
            orb: Some(orb),
            completed: CompletionStatus::No,
            wchar_needs_code_set: true,
            values: Vec::new(),
            typed_values: Vec::new(),
            custom_items: None,
            body: Some(body),
        };
        let result = {
            let _upcall = UpcallGuard::enter();
            let _current = CurrentGuard::enter(&adapter, resolved.object_id(id), &resolved.servant);
            panic::catch_unwind(AssertUnwindSafe(|| {
                invoke(&*resolved.servant, operation, &mut input, &mut out)
            }))
        };
        resolved.finish(&adapter, id, operation);
        match result {
            Ok(Ok(())) => Upcall::Reply(out),
            Ok(Err(e)) => Upcall::System(e),
            Err(_) => {
                trace::warning!("servant panicked in {operation:?}");
                Upcall::System(SystemException::new(
                    SystemExceptionKind::UNKNOWN,
                    0,
                    CompletionStatus::Maybe,
                ))
            }
        }
    }

    /// [`upcall`](Self::upcall) through the server interceptors
    /// (docs/portable-interceptors.md).
    fn upcall_pi(
        self: &Arc<Self>,
        pi: &Interceptors,
        orb: Orb,
        poa: &Arc<PoaInner>,
        id: &[u8],
        request: Incoming,
    ) {
        let Incoming {
            operation,
            body,
            code_sets,
            contexts,
            mut reply,
            _ticket,
            ..
        } = request;
        let contexts = contexts.get();
        let adapter = Poa {
            orb: orb.clone(),
            inner: Arc::clone(poa),
        };
        let _poa_activity = poa.activity().enter();
        let _manager_activity = poa.manager.inner.activity().enter();
        let target = pi::ServerTarget {
            poa: adapter.clone(),
            id: id.to_vec(),
        };
        let info = ServerRequestInfo::new(
            pi,
            pi::ServerRequest {
                request_id: reply.request_id,
                operation: &operation,
                response_expected: reply.response,
                sync_scope: reply.sync_scope,
                orb: &orb,
                target: Some(&target),
                contexts: &contexts,
            },
        );
        if let Err(end) = pi::receive_request_service_contexts(pi, &info) {
            send_ending(reply, end, None, &info);
            return;
        }
        let resolved = match poa.resolve(&adapter, self, id, &operation) {
            Ok(resolved) => resolved,
            Err(e) => {
                let ending = match e {
                    ServantManagerError::ForwardRequest(to) => ServerEnding::Forward(to),
                    ServantManagerError::System(e) => {
                        ServerEnding::Exception(ServerException::System(e))
                    }
                };
                let end = pi::send_reply(pi, &info, ending);
                send_ending(reply, end, None, &info);
                return;
            }
        };
        info.set_servant(&resolved.servant);
        reply.ack();
        // The servant sees the request's slots as its thread's.
        let _slots = info.enter_thread_scope(pi);
        if let Err(end) = pi::receive_request(pi, &info) {
            resolved.finish(&adapter, id, &operation);
            send_ending(reply, end, None, &info);
            return;
        }
        let mut out = match ServerReply::with_contexts(
            reply.version,
            self.order,
            reply.request_id,
            code_sets,
            info.reply_contexts(),
        ) {
            Ok(out) => out,
            Err(e) => {
                resolved.finish(&adapter, id, &operation);
                let end = pi::send_reply(
                    pi,
                    &info,
                    ServerEnding::Exception(ServerException::System(e)),
                );
                send_ending(reply, end, None, &info);
                return;
            }
        };
        let mut input = InStream {
            dec: body.decoder(),
            code_sets,
            orb: Some(&orb),
            completed: CompletionStatus::No,
            wchar_needs_code_set: true,
            values: Vec::new(),
            typed_values: Vec::new(),
            custom_items: None,
            body: Some(&body),
        };
        let result = {
            let dsi = pi::DsiGuard::enter();
            let _upcall = UpcallGuard::enter();
            let _current = CurrentGuard::enter(&adapter, resolved.object_id(id), &resolved.servant);
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                invoke(&*resolved.servant, &operation, &mut input, &mut out)
            }));
            info.set_dsi(dsi.take());
            result
        };
        resolved.finish(&adapter, id, &operation);
        let ending = match result {
            Ok(Ok(())) => match out.exception_id() {
                Some(id) => ServerEnding::Exception(ServerException::User(id.to_owned())),
                None => ServerEnding::Reply,
            },
            Ok(Err(e)) => ServerEnding::Exception(ServerException::System(e)),
            Err(_) => {
                trace::warning!("servant panicked in {operation:?}");
                ServerEnding::Exception(ServerException::System(SystemException::new(
                    SystemExceptionKind::UNKNOWN,
                    0,
                    CompletionStatus::Maybe,
                )))
            }
        };
        let end = pi::send_reply(pi, &info, ending);
        trace::debug!("request {operation:?} (id {}) done", reply.request_id);
        send_ending(reply, end, Some(out), &info);
    }

    fn on_locate(
        self: &Arc<Self>,
        conn: &Arc<ServerConn>,
        version: Version,
        header: &LocateRequestHeader,
    ) {
        if self.is_shutting_down() {
            return;
        }
        conn.saw_version(version);
        trace::debug!(
            "LocateRequest (id {}) from {}",
            header.request_id,
            conn.inbound.peer()
        );
        let order = self.order;
        let request_id = header.request_id;
        let conn = Arc::clone(conn);
        let answer = move |here: bool| {
            let status = if here {
                LocateStatus::ObjectHere
            } else {
                LocateStatus::UnknownObject
            };
            let reply = LocateReplyHeader {
                request_id,
                locate_status: status,
            };
            if let Ok(msg) = MessageEncoder::locate_reply(version, order, &reply)
                .and_then(MessageEncoder::finish)
            {
                conn.send(msg.into());
            }
        };
        let Some(key) = target_key(&header.target) else {
            answer(false);
            return;
        };
        match self.find(&key, None) {
            Ok((poa, id)) => answer(located(&poa, &id)),
            Err(Lookup::Missing) => answer(false),
            Err(Lookup::NeedsActivator) => {
                let server = Arc::clone(self);
                self.submit(Box::new(move || {
                    let found = server
                        .orb()
                        .and_then(|orb| server.find(&key, Some(&orb)).ok());
                    answer(found.is_some_and(|(poa, id)| located(&poa, &id)));
                }));
            }
        }
    }

    // --- calls from this ORB ---------------------------------------------------

    /// Whether `host:port` is an endpoint of this server (a TLS one if
    /// `tls`), so that a call to it can be made without the network.
    pub(crate) fn is_local(&self, host: &str, port: u16, transport: Transport) -> bool {
        if self.is_shutting_down() {
            return false;
        }
        if transport == Transport::Unix {
            return self.published_unix.iter().any(|p| p == host);
        }
        let (published, loopback_ports) = if transport == Transport::Tls {
            (&self.published_tls, &self.loopback_tls_ports)
        } else {
            (&self.published, &self.loopback_ports)
        };
        published
            .iter()
            .any(|(h, p)| *p == port && h.eq_ignore_ascii_case(host))
            || (is_loopback(host) && loopback_ports.contains(&port))
    }

    /// Whether `profile` names an endpoint of this server: its own address
    /// or its TLS endpoint.
    pub(crate) fn is_own_profile(&self, profile: &IiopProfile) -> bool {
        self.is_local(&profile.host, profile.port, Transport::Tcp)
            || profile
                .components
                .iter()
                .filter(|c| c.tag == component_tag::SSL_SEC_TRANS)
                .filter_map(|c| SslSecTrans::from_component(c).ok())
                .any(|ssl| self.is_local(&profile.host, ssl.port, Transport::Tls))
            || profile
                .components
                .iter()
                .filter(|c| c.tag == component_tag::OMNIORB_UNIX_TRANS)
                .filter_map(|c| UnixTrans::from_component(c).ok())
                .any(|u| {
                    u.host.eq_ignore_ascii_case(&self.unix_host)
                        && self.is_local(&u.path, 0, Transport::Unix)
                })
    }

    /// Runs a request of this ORB to one of its own objects, on the calling
    /// thread, and returns the whole reply message (`None` for a oneway
    /// request). The request goes through the POA manager like a remote
    /// one. It is queued and waited for only when the thread policy asks
    /// for another thread: MAIN_THREAD_MODEL called from a thread that is
    /// not running the main loop, or SINGLE_THREAD_MODEL while another
    /// thread runs a request of the POA.
    pub(crate) fn call_local(
        self: &Arc<Self>,
        version: Version,
        header: RequestHeader,
        body: Body,
        code_sets: CodeSets,
        timeout: Option<Duration>,
    ) -> Result<Option<Vec<u8>>, SystemException> {
        if self.is_shutting_down() {
            return Err(transient());
        }
        let Some(orb) = self.orb() else {
            return Err(transient());
        };
        let response = header.response_expected();
        let (tx, rx) = std_mpsc::channel();
        let reply = ReplyTo::local(
            tx,
            version,
            self.order,
            header.request_id,
            header.response_flags,
        );
        let request = Incoming {
            operation: OpName::Owned(header.operation),
            body,
            code_sets,
            contexts: Contexts::Owned(header.service_context),
            reply,
            callback: false,
            _ticket: self.ticket(None),
        };
        let found = target_key(&header.target).and_then(|key| self.find(&key, Some(&orb)).ok());
        match found {
            None => self.refuse(request, no_such_object()),
            Some((poa, id)) => {
                // The manager's verdict comes at once, or when a holding
                // manager changes its state.
                let (dtx, drx) = std_mpsc::channel();
                poa.manager.inner.dispatch(Box::new(move |disposition| {
                    let _ = dtx.send(disposition);
                }));
                match wait(&drx, timeout, CompletionStatus::No)? {
                    Disposition::Reject(e) => self.refuse(request, e),
                    Disposition::Run => self.run_local(&poa, id, request),
                }
            }
        }
        if !response {
            return Ok(None);
        }
        wait(&rx, timeout, CompletionStatus::Maybe).map(Some)
    }

    /// The byte order of the messages this server writes.
    pub(crate) fn byte_order(&self) -> ByteOrder {
        self.order
    }

    /// Runs a request of this ORB to one of its own objects without GIOP:
    /// the arguments come as a body only, the servant runs on the calling
    /// thread, and the reply goes back as its status and body
    /// (docs/colocated-calls.md).
    ///
    /// Only for a request that needs nothing else of the general path:
    /// `Err` gives `body` back when there are server interceptors, the POA
    /// is not ORB_CTRL_MODEL, or its manager is not active, and the caller
    /// takes [`call_local`](Self::call_local).
    pub(crate) fn call_direct(
        self: &Arc<Self>,
        key: &[u8],
        operation: &str,
        flags: u8,
        body: Body,
        code_sets: CodeSets,
    ) -> Result<Direct, Body> {
        if self.is_shutting_down() {
            return Ok(Direct::System(transient()));
        }
        let Some(orb) = self.orb() else {
            return Ok(Direct::System(transient()));
        };
        if orb.interceptors().is_some_and(|pi| pi.has_server()) {
            return Err(body);
        }
        let (poa, id) = match self.find(key, Some(&orb)) {
            Ok(found) => found,
            Err(_) => return Ok(Direct::System(no_such_object())),
        };
        if poa.policies().thread != ThreadPolicy::OrbCtrl || !poa.manager.inner.is_active() {
            return Err(body);
        }
        let _ticket = self.ticket(None);
        let _poa_activity = poa.activity().enter();
        let _manager_activity = poa.manager.inner.activity().enter();
        let out = ServerReply::body_only(self.order, code_sets);
        // As `ReplyTo`: a oneway request gets no answer, and one with
        // SYNC_WITH_SERVER only up to finding its servant.
        let mut response = flags & 0x01 != 0;
        let ack_first = flags & 0x03 == 0x01;
        let ended = self.run_servant(&orb, &poa, &id, operation, &body, out, || {
            if ack_first {
                response = false;
            }
        });
        if !response {
            return Ok(Direct::None);
        }
        Ok(match ended {
            Upcall::Reply(out) => match out.finish_body() {
                Ok((status, bytes)) => Direct::Reply(
                    status,
                    Body::from_vec(bytes, 0, self.order, Version::V1_2.cdr_version()),
                ),
                Err(e) => Direct::System(e),
            },
            Upcall::System(e) => Direct::System(e),
            Upcall::Forward(to) => Direct::Forward(to),
        })
    }

    /// Runs `operation` on the servant of `key` in this ORB with the
    /// arguments and results of the generated Rust types in `call`
    /// ([`Servant::call_typed`], docs/typed-local-calls.md). `Ok(false)`
    /// when the call is to go the usual way: not the #209 shortcut's
    /// conditions (no server interceptors, ORB_CTRL_MODEL, an active
    /// manager), the object not in its POA's active object map, or a
    /// servant that does not take the record.
    /// The POA and ObjectId of `key` for [`call_typed`](Self::call_typed),
    /// kept by the reference between calls; `None` when no POA of this
    /// server has the key (no adapter activator is called here: user code
    /// that the usual path runs).
    pub(crate) fn typed_target(self: &Arc<Self>, key: &[u8]) -> Option<TypedTarget> {
        let (poa, id) = self.find(key, None).ok()?;
        Some(TypedTarget {
            server: Arc::clone(self),
            poa,
            id: Arc::from(id),
        })
    }

    /// `orb` is the ORB of this server (the one that found it), its
    /// interceptors already checked.
    pub(crate) fn call_typed(
        self: &Arc<Self>,
        orb: &Orb,
        poa: &Arc<PoaInner>,
        id: &Arc<[u8]>,
        operation: &str,
        call: &mut dyn std::any::Any,
    ) -> Result<bool, SystemException> {
        if self.is_shutting_down() {
            return Ok(false);
        }
        if poa.policies().thread != ThreadPolicy::OrbCtrl || !poa.manager.inner.is_active() {
            return Ok(false);
        }
        let _ticket = self.ticket(None);
        let _poa_activity = poa.activity().enter();
        let _manager_activity = poa.manager.inner.activity().enter();
        let Some(resolved) = poa.resolve_active(self, id) else {
            return Ok(false);
        };
        let adapter = Poa {
            orb: orb.clone(),
            inner: Arc::clone(poa),
        };
        let result = {
            let _upcall = UpcallGuard::enter();
            let _current = CurrentGuard::enter(&adapter, Arc::clone(id), &resolved.servant);
            panic::catch_unwind(AssertUnwindSafe(|| {
                resolved.servant.call_typed(operation, call)
            }))
        };
        resolved.finish(&adapter, id, operation);
        match result {
            Ok(result) => result,
            Err(_) => {
                trace::warning!("servant panicked in {operation:?}");
                Err(SystemException::new(
                    SystemExceptionKind::UNKNOWN,
                    0,
                    CompletionStatus::Maybe,
                ))
            }
        }
    }

    fn run_local(self: &Arc<Self>, poa: &Arc<PoaInner>, id: Vec<u8>, request: Incoming) {
        match poa.policies().thread {
            ThreadPolicy::OrbCtrl => self.upcall(poa, &id, request),
            ThreadPolicy::SingleThread => match poa.enter_serially(self) {
                SerialEntry::Reentrant => self.upcall(poa, &id, request),
                SerialEntry::Acquired(_serial) => self.upcall(poa, &id, request),
                SerialEntry::Busy => {
                    let job = self.upcall_job(poa, id, request);
                    poa.run_serially(self, job);
                }
            },
            ThreadPolicy::MainThread if is_main_thread() => self.upcall(poa, &id, request),
            ThreadPolicy::MainThread => {
                let job = self.upcall_job(poa, id, request);
                self.schedule(poa, job);
            }
        }
    }

    /// Answers a `LocateRequest` of this ORB to one of its own objects.
    pub(crate) fn locate_local(&self, target: &TargetAddress) -> Result<bool, SystemException> {
        if self.is_shutting_down() {
            return Err(transient());
        }
        let Some(orb) = self.orb() else {
            return Err(transient());
        };
        Ok(target_key(target)
            .and_then(|key| self.find(&key, Some(&orb)).ok())
            .is_some_and(|(poa, id)| located(&poa, &id)))
    }

    // --- etherealization -------------------------------------------------------

    /// Etherealizes `work` once the requests running in its POAs have
    /// finished: before returning with `wait`, else on an upcall thread.
    pub(crate) fn etherealize(&self, work: Vec<Etherealization>, wait: bool) {
        if work.is_empty() {
            return;
        }
        let Some(orb) = self.orb() else { return };
        let run = move || {
            let mut waited: Vec<&Arc<PoaInner>> = Vec::new();
            for e in &work {
                if !waited.iter().any(|p| Arc::ptr_eq(p, e.poa())) {
                    e.poa().activity().wait_idle();
                    waited.push(e.poa());
                }
            }
            etherealize_all(&orb, work);
        };
        if wait {
            run();
        } else {
            self.submit(Box::new(run));
        }
    }

    /// Etherealizes one deactivated object on an upcall thread.
    pub(crate) fn etherealize_later(&self, work: Etherealization) {
        let Some(orb) = self.orb() else { return };
        self.submit(Box::new(move || work.run(&orb, None)));
    }

    fn add_connection(&self, conn: &Arc<ServerConn>) -> u64 {
        let id = self.next_connection.fetch_add(1, Ordering::Relaxed);
        self.connections
            .lock()
            .unwrap()
            .insert(id, Arc::clone(conn));
        id
    }

    fn remove_connection(&self, id: u64) {
        self.connections.lock().unwrap().remove(&id);
    }

    /// Sends `CloseConnection` on `conn`, chosen to close by
    /// [`ServerConn::choose_idle`], and stops reading it if the client
    /// has not closed its side after [`idle::CLOSE_LINGER`]. Requests the
    /// client sent meanwhile are not processed (oneways are: the client
    /// does not send them again), so the client sends them again on a new
    /// connection.
    fn close_conn(&self, conn: &Arc<ServerConn>) {
        if let Some(client) = conn.bidir.get() {
            client.leave_pool();
        }
        let version = conn.version.get();
        if let Ok(msg) = MessageEncoder::close_connection(version, self.order) {
            conn.close(msg);
        }
        let conn = Arc::downgrade(conn);
        tokio::spawn(async move {
            tokio::time::sleep(idle::CLOSE_LINGER).await;
            if let Some(conn) = conn.upgrade() {
                conn.inbound.shutdown();
            }
        });
    }

    /// Closes the connections idle for `timeout`.
    fn close_idle_connections(&self, timeout: Duration) {
        let idle: Vec<_> = self
            .connections
            .lock()
            .unwrap()
            .values()
            .filter(|c| c.choose_idle(Some(timeout)))
            .cloned()
            .collect();
        for conn in idle {
            trace::info!(
                "closing the connection from {}: idle for {timeout:?}",
                conn.inbound.peer()
            );
            self.close_conn(&conn);
        }
    }

    /// Closes the connection used least recently of those with no request
    /// running, to make room for a new one. Returns whether there was one.
    fn close_least_used(&self) -> bool {
        let candidate = self
            .connections
            .lock()
            .unwrap()
            .values()
            .filter(|c| c.may_close())
            .max_by_key(|c| c.idle_for())
            .cloned();
        match candidate {
            Some(conn) if conn.choose_idle(None) => {
                trace::info!(
                    "closing the connection from {}: at -ORBmaxServerConnections",
                    conn.inbound.peer()
                );
                self.close_conn(&conn);
                true
            }
            _ => false,
        }
    }

    /// Stops the server: no new connections or requests, held requests
    /// dropped, the running ones finished and answered, every POA
    /// destroyed, and then `CloseConnection` on every connection.
    ///
    /// Blocks; must not run on a runtime thread or in a servant.
    pub(crate) fn shutdown(&self, handle: &Handle) {
        if self.shutting_down.swap(true, Ordering::AcqRel) {
            return;
        }
        for task in self.listeners.lock().unwrap().drain(..) {
            task.abort();
        }
        #[cfg(unix)]
        self.unix_files.lock().unwrap().clear();
        let managers: Vec<_> = self
            .managers
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for manager in managers {
            manager.shut_down();
        }
        // MAIN_THREAD_MODEL requests not yet started are dropped like held
        // ones: nobody may be running the main loop to start them.
        if let Some(orb) = self.orb.upgrade() {
            orb.close_main();
        }
        self.in_flight.wait_idle();
        let work = self.root().destroy_tree(true);
        if let Some(orb) = self.orb() {
            etherealize_all(&orb, work);
        }

        let conns: Vec<_> = self
            .connections
            .lock()
            .unwrap()
            .drain()
            .map(|(_, c)| c)
            .collect();
        let mut writers = Vec::new();
        for conn in conns {
            let version = conn.version.get();
            if let Ok(msg) = MessageEncoder::close_connection(version, self.order) {
                conn.close(msg);
            }
            writers.extend(conn.writer.lock().unwrap().take());
        }
        handle.block_on(async move {
            for writer in writers {
                let _ = tokio::time::timeout(Duration::from_secs(5), writer).await;
            }
        });
    }

    /// Ends the upcall threads once they finish their current job.
    pub(crate) fn stop_pool(&self) {
        let pool = self.pool.lock().unwrap().take();
        drop(pool);
    }
}

/// At most this many pieces go into one vectored write (the usual
/// `IOV_MAX` is 1024).
const MAX_SLICES: usize = 64;

/// A request that [`Server::route_here`] runs on its own thread if the
/// manager lets it run before `dispatch` returns.
struct RunHere {
    waiting: bool,
    request: Option<(Vec<u8>, Incoming)>,
}

/// Why a key names no POA.
enum Lookup {
    /// There is no such POA, or the key is not one of this server's.
    Missing,
    /// A POA on the path is missing, but its parent has an adapter
    /// activator that may create it.
    NeedsActivator,
}

/// How the servant part of an upcall ended ([`Server::run_servant`]).
enum Upcall {
    /// The operation ran; the reply holds its result or user exception.
    Reply(ServerReply),
    System(SystemException),
    /// A servant manager raised `ForwardRequest`.
    Forward(ObjectRef),
}

/// The answer to a colocated call without GIOP ([`Server::call_direct`]).
pub(crate) enum Direct {
    /// A oneway request ran.
    None,
    /// `NO_EXCEPTION` or `USER_EXCEPTION`, and the body.
    Reply(ReplyStatus, Body),
    System(SystemException),
    /// `LOCATION_FORWARD`.
    Forward(ObjectRef),
}

/// A request on its way to the servant.
struct Incoming {
    operation: OpName,
    body: Body,
    code_sets: CodeSets,
    /// The service contexts of the request, for server interceptors.
    contexts: Contexts,
    reply: ReplyTo,
    /// The request came over a connection this ORB opened (bidirectional
    /// GIOP): only POAs with the `BidirectionalPolicy` `BOTH` take it.
    callback: bool,
    _ticket: Ticket,
}

/// Whether the objects of `poa` take requests that come over connections
/// this ORB opened.
fn takes_callbacks(poa: &PoaInner) -> bool {
    poa.policies().bidirectional == Bidirectional::Both
}

/// The answer to a request over a connection this ORB opened, for an
/// object whose POA does not have the `BidirectionalPolicy` `BOTH`.
fn not_bidirectional() -> SystemException {
    SystemException::new(SystemExceptionKind::NO_PERMISSION, 0, CompletionStatus::No)
}

/// Whether a `LocateRequest` gets `OBJECT_HERE`. The servant manager is not
/// asked, and a holding or discarding manager does not matter (omniORB
/// answers the same).
fn located(poa: &PoaInner, id: &[u8]) -> bool {
    !poa.manager.inner.is_inactive() && poa.has_object(id)
}

fn transient() -> SystemException {
    SystemException::new(SystemExceptionKind::TRANSIENT, 0, CompletionStatus::No)
}

fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|a| a.is_loopback())
}

/// Waits for a colocated call: `TIMEOUT` after `timeout`, and `TRANSIENT`
/// if the request was dropped (at shutdown).
fn wait<T>(
    rx: &std_mpsc::Receiver<T>,
    timeout: Option<Duration>,
    completed: CompletionStatus,
) -> Result<T, SystemException> {
    match timeout {
        Some(limit) => rx.recv_timeout(limit).map_err(|e| match e {
            std_mpsc::RecvTimeoutError::Timeout => {
                SystemException::new(SystemExceptionKind::TIMEOUT, 0, completed)
            }
            std_mpsc::RecvTimeoutError::Disconnected => transient(),
        }),
        None => rx.recv().map_err(|_| transient()),
    }
}

/// Sends the reply a request ended with in the server interceptors: what
/// the servant wrote (`out`), or the exception or forward that replaced
/// it, with the reply service contexts.
fn send_ending(
    reply: ReplyTo,
    end: ServerEnding,
    out: Option<ServerReply>,
    info: &ServerRequestInfo<'_>,
) {
    let contexts = info.reply_contexts();
    match (end, out) {
        (ServerEnding::Reply | ServerEnding::Exception(ServerException::User(_)), Some(out)) => {
            match out.finish_with(contexts.clone()) {
                Ok(msg) => reply.send(msg),
                Err(e) => reply.system_with(&e, &contexts),
            }
        }
        (ServerEnding::Exception(ServerException::System(e)), _) => {
            reply.system_with(&e, &contexts)
        }
        (ServerEnding::Forward(to), _) => reply.forward_with(to.ior(), &contexts),
        // A reply without a body to send: cannot happen.
        (ServerEnding::Reply | ServerEnding::Exception(ServerException::User(_)), None) => reply
            .system_with(
                &SystemException::new(SystemExceptionKind::INTERNAL, 0, CompletionStatus::Maybe),
                &contexts,
            ),
    }
}

/// Runs the ORB's part of a request: the operations every object has, and
/// the servant for the rest.
fn invoke(
    servant: &dyn Servant,
    operation: &str,
    input: &mut InStream<'_>,
    reply: &mut ServerReply,
) -> Result<(), SystemException> {
    match operation {
        "_is_a" => {
            let id = input.read_string()?;
            let is_a = id == OBJECT_ID || servant.is_a(&id);
            reply.output().write_bool(is_a);
            Ok(())
        }
        "_non_existent" => {
            reply.output().write_bool(false);
            Ok(())
        }
        "_interface" => Err(SystemException::new(
            SystemExceptionKind::INTF_REPOS,
            0,
            CompletionStatus::No,
        )),
        "_repository_id" => reply.output().write_string(servant.repository_id()),
        _ => servant.dispatch(operation, input, reply),
    }
}

/// The object key of a request's target, which it takes.
/// The header of a request: read in place (a whole GIOP 1.2 request,
/// docs/message-buffers.md) or decoded.
#[derive(Debug)]
pub(crate) enum ReqHead {
    Owned(RequestHeader),
    View(Arc<RequestView>),
}

impl ReqHead {
    fn request_id(&self) -> u32 {
        match self {
            ReqHead::Owned(h) => h.request_id,
            ReqHead::View(v) => v.request_id(),
        }
    }

    fn response_flags(&self) -> u8 {
        match self {
            ReqHead::Owned(h) => h.response_flags,
            ReqHead::View(v) => v.response_flags(),
        }
    }

    fn response_expected(&self) -> bool {
        self.response_flags() & 0x01 != 0
    }

    fn operation(&self) -> &str {
        match self {
            ReqHead::Owned(h) => &h.operation,
            ReqHead::View(v) => v.operation(),
        }
    }

    /// The service contexts.
    fn contexts(&self) -> ContextsRef<'_> {
        match self {
            ReqHead::Owned(h) => ContextsRef::Slice(&h.service_context),
            ReqHead::View(v) => ContextsRef::View(v),
        }
    }

    /// Whether a `BI_DIR_IIOP` context may have come (without decoding
    /// the contexts of a request read in place).
    fn may_offer_bidir(&self) -> bool {
        match self {
            ReqHead::Owned(_) => true,
            ReqHead::View(v) => v.has_context(rustorb_giop::service_id::BI_DIR_IIOP),
        }
    }

    /// The object key of the target.
    fn key(&self) -> Option<ObjKey> {
        match self {
            ReqHead::View(v) => match v.target() {
                TargetRef::Key(_) => Some(ObjKey::View(Arc::clone(v))),
                _ => target_key(&v.to_header().target).map(ObjKey::Owned),
            },
            ReqHead::Owned(h) => target_key(&h.target).map(ObjKey::Owned),
        }
    }

    fn into_parts(self) -> (OpName, Contexts) {
        match self {
            ReqHead::Owned(h) => (
                OpName::Owned(h.operation),
                Contexts::Owned(h.service_context),
            ),
            ReqHead::View(v) => (OpName::View(Arc::clone(&v)), Contexts::View(v)),
        }
    }
}

/// The service contexts of a request, borrowed.
enum ContextsRef<'a> {
    Slice(&'a [ServiceContext]),
    View(&'a Arc<RequestView>),
}

impl<'a> ContextsRef<'a> {
    fn get(self) -> Cow<'a, [ServiceContext]> {
        match self {
            ContextsRef::Slice(s) => Cow::Borrowed(s),
            ContextsRef::View(v) => Cow::Owned(v.service_contexts()),
        }
    }
}

/// The service contexts of a request, decoded only when an interceptor
/// asks for them.
#[derive(Debug)]
enum Contexts {
    Owned(Vec<ServiceContext>),
    View(Arc<RequestView>),
}

impl Contexts {
    fn get(&self) -> Cow<'_, [ServiceContext]> {
        match self {
            Contexts::Owned(c) => Cow::Borrowed(c),
            Contexts::View(v) => Cow::Owned(v.service_contexts()),
        }
    }
}

/// The operation name of a request, kept where it was read if it was.
#[derive(Clone)]
enum OpName {
    Owned(String),
    View(Arc<RequestView>),
}

impl std::ops::Deref for OpName {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            OpName::Owned(s) => s,
            OpName::View(v) => v.operation(),
        }
    }
}

impl std::fmt::Debug for OpName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&**self, f)
    }
}

/// The object key of a request's target, kept where it was read if it
/// was.
#[derive(Clone)]
pub(crate) enum ObjKey {
    Owned(Vec<u8>),
    View(Arc<RequestView>),
}

impl std::ops::Deref for ObjKey {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            ObjKey::Owned(k) => k,
            ObjKey::View(v) => match v.target() {
                TargetRef::Key(key) => key,
                _ => &[],
            },
        }
    }
}

/// The object key of a request's target.
fn target_key(target: &TargetAddress) -> Option<Vec<u8>> {
    match target {
        TargetAddress::Key(key) => Some(key.clone()),
        TargetAddress::Profile(profile) => profile.iiop().ok().map(|p| p.object_key),
        TargetAddress::Reference {
            selected_profile_index,
            ior,
        } => ior
            .profiles
            .get(usize::try_from(*selected_profile_index).ok()?)?
            .iiop()
            .ok()
            .map(|p| p.object_key),
    }
}

/// Counts a request from when it is read until its reply is queued, and
/// holds its place among the connection's requests.
struct Ticket {
    server: Arc<Server>,
    /// The connection's permit; none for a colocated call.
    _permit: Option<OwnedSemaphorePermit>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.server.in_flight.leave();
    }
}

/// The write side of a server connection.
///
/// A reply is written by the thread that made it, straight to the socket,
/// while nothing is queued before it and the socket takes all of it, so
/// that a reply needs no hand-over to the runtime. What the socket does not
/// take is queued for the writer task, and so is everything after it until
/// the queue is empty again. Writes happen under the lock or by the writer
/// task while it holds the stream, so messages never interleave.
pub(crate) struct Outbox {
    state: Mutex<OutState>,
    /// TLS on the stream: messages are encrypted, and the records go out
    /// in the order rustls made them.
    pub(crate) tls: Option<Arc<Tls>>,
    /// Wakes the writer task when something is queued or the connection
    /// closes.
    ready: Notify,
    /// The address of the client, for trace lines.
    peer: Option<SocketAddr>,
}

struct OutState {
    /// The stream; `None` while the writer task writes, and once closed.
    stream: Option<WriteHalf>,
    /// Messages for the writer task, each with how much of it was
    /// written already.
    queue: VecDeque<(OutMessage, usize)>,
    /// No more messages are taken: the writer task writes the queue,
    /// shuts the stream down and ends.
    closing: bool,
    /// Writing failed: everything is dropped.
    failed: bool,
    /// TLS records wait for the writer task (the socket did not take them).
    flush: bool,
}

impl Outbox {
    fn new(stream: WriteHalf, tls: Option<Arc<Tls>>, peer: Option<SocketAddr>) -> Outbox {
        Outbox {
            tls,
            peer,
            state: Mutex::new(OutState {
                stream: Some(stream),
                queue: VecDeque::new(),
                closing: false,
                failed: false,
                flush: false,
            }),
            ready: Notify::new(),
        }
    }

    /// Writes `msg`, or queues what the socket does not take now. `false`
    /// when the outbox is closed (the message is dropped).
    pub(crate) fn send(&self, msg: OutMessage) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.closing || state.failed {
            return false;
        }
        trace::trace!("sent {} to {}", summary(&msg), PeerAddr(self.peer));
        if let Some(tls) = &self.tls {
            if let (true, Some(stream)) = (state.queue.is_empty(), &state.stream) {
                tls.encrypt(&msg, 0);
                if let Ok(true) = tls.flush(|bytes| stream.try_write(bytes)) {
                    stats::count(Counter::outbox_direct);
                    return true;
                }
                // Not writable now, or failed: the writer task waits for
                // the socket, or finds the error again.
                state.flush = true;
            } else {
                state.queue.push_back((msg, 0));
            }
            stats::count(Counter::outbox_queued);
            drop(state);
            self.ready.notify_one();
            return true;
        }
        let mut written = 0;
        if let (true, Some(stream)) = (state.queue.is_empty(), &state.stream) {
            while written < msg.len() {
                let result = match msg.as_single() {
                    Some(bytes) => stream.try_write(&bytes[written..]),
                    None => stream.try_write_vectored(&msg.slices_from(written, MAX_SLICES)),
                };
                match result {
                    Ok(0) => break,
                    Ok(n) => written += n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    // Not writable now, or failed: the writer task waits
                    // for the socket, or finds the error again.
                    Err(_) => break,
                }
            }
            if written == msg.len() {
                stats::count(Counter::outbox_direct);
                drop(state);
                // Written: its buffer goes to the next message on this
                // thread.
                msg.recycle();
                return true;
            }
        }
        stats::count(Counter::outbox_queued);
        state.queue.push_back((msg, written));
        drop(state);
        self.ready.notify_one();
        true
    }

    /// Queues a last message (none if empty) and has the writer task shut
    /// the stream down after it. Later messages are dropped.
    fn close(&self, last: Vec<u8>) {
        let mut state = self.state.lock().unwrap();
        if state.closing || state.failed {
            return;
        }
        if !last.is_empty() {
            state.queue.push_back((last.into(), 0));
        }
        state.closing = true;
        drop(state);
        self.ready.notify_one();
    }
}

/// Where a server connection writes.
enum Out {
    /// An outbox of its own: a connection the server accepted.
    Box(Arc<Outbox>),
    /// The client connection it shares the stream with: a connection this
    /// ORB opened and offered for bidirectional GIOP. Each message is
    /// written by a task on the runtime.
    Client(Weak<Connection>, Handle),
}

/// The server side of one connection: one the server accepted, or one
/// this ORB opened and offered for bidirectional GIOP.
pub(crate) struct ServerConn {
    inbound: Arc<Inbound>,
    out: Out,
    /// The code sets of the first request with a code set context.
    code_sets: OnceLock<CodeSets>,
    requests: Mutex<Requests>,
    /// The size of `requests.cancelled`, so that a request needs no lock
    /// to find it was not cancelled (almost none is).
    cancelled: AtomicUsize,
    /// The GIOP version of the last message received, used for
    /// `CloseConnection`.
    version: AtomicVersion,
    permits: Arc<Semaphore>,
    writer: Mutex<Option<JoinHandle<()>>>,
    /// Largest reply sent (`OrbOptions::max_message_size`).
    max_message_size: usize,
    /// `OrbOptions::fragment_size`.
    fragment_size: usize,
    /// When a message last came in or a request ended.
    last_used: Stamp,
    /// The client connection for calls to the client's objects, when the
    /// client offered the connection for bidirectional GIOP.
    bidir: OnceLock<Arc<Connection>>,
    /// The connection is one this ORB opened.
    originated: bool,
    /// Requests that streamed in, for one pool thread to handle in order
    /// while the reading thread reads on (docs/oneway-pipeline.md).
    queue: Mutex<Queue>,
}

/// Puts `request` in `conn`'s queue if a pool thread is handling it, and
/// returns `None`; otherwise hands the request back.
fn queue_behind(conn: &ServerConn, key: ObjKey, request: Incoming) -> Option<(ObjKey, Incoming)> {
    let mut queue = conn.queue.lock().unwrap();
    if queue.running {
        queue.items.push_back((key, request));
        stats::count(Counter::queue_pushes);
        return None;
    }
    Some((key, request))
}

/// [`ServerConn::queue`].
#[derive(Default)]
struct Queue {
    items: VecDeque<(ObjKey, Incoming)>,
    /// A pool thread handles the items ([`Server::run_queue`]).
    running: bool,
    /// When it began the request it handles.
    since: Option<Instant>,
}

impl Drop for ServerConn {
    /// The requests still running hold the connection: once the last one
    /// replied, the stream is shut down.
    fn drop(&mut self) {
        if let Out::Box(out) = &self.out {
            out.close(Vec::new());
        }
    }
}

#[derive(Default)]
struct Requests {
    // At most `max_requests_per_connection` ids of the client's: hashed
    // cheaply ([`FastSet`]).
    pending: FastSet<u32>,
    cancelled: FastSet<u32>,
    /// `CloseConnection` is sent or about to be: no more requests that
    /// expect a reply are processed.
    closing: bool,
}

impl ServerConn {
    fn send(&self, msg: OutMessage) {
        match &self.out {
            Out::Box(out) => {
                out.send(msg);
            }
            Out::Client(client, handle) => {
                let Some(client) = client.upgrade() else {
                    return;
                };
                handle.spawn(async move {
                    let _ = client.send(&msg, None).await;
                });
            }
        }
    }

    /// Sends `last` (if not empty) after what is queued, then shuts the
    /// stream down. The client connection closes a connection this ORB
    /// opened.
    fn close(&self, last: Vec<u8>) {
        if let Out::Box(out) = &self.out {
            out.close(last);
        }
    }

    fn saw_version(&self, version: Version) {
        self.version.set(version);
    }

    /// The code sets for a request: fixed by the first code set context of
    /// the connection (GIOP 1.1 and later), the defaults before that.
    fn code_sets_for<'a>(
        &self,
        version: Version,
        contexts: impl FnOnce() -> Cow<'a, [ServiceContext]>,
    ) -> CodeSets {
        if version < Version::V1_1 {
            return CodeSets::DEFAULT;
        }
        if let Some(fixed) = self.code_sets.get() {
            return *fixed;
        }
        match CodeSetContext::find(&contexts()) {
            Some(Ok(cs)) => *self.code_sets.get_or_init(|| CodeSets {
                char_data: cs.char_data,
                wchar_data: (cs.wchar_data != 0).then_some(cs.wchar_data),
            }),
            _ => CodeSets::DEFAULT,
        }
    }

    /// Admits a request, unless the connection is closing and the client
    /// waits for a reply (it sends the request again after
    /// `CloseConnection`). Returns whether it was admitted.
    fn begin(&self, request_id: u32, response: bool) -> bool {
        let mut requests = self.requests.lock().unwrap();
        if requests.closing && response {
            return false;
        }
        requests.pending.insert(request_id);
        true
    }

    /// Whether the connection could be closed now: no request running,
    /// none being read, and not closing already.
    fn may_close(&self) -> bool {
        let requests = self.requests.lock().unwrap();
        !requests.closing
            && requests.pending.is_empty()
            && !self.inbound.mid_message()
            && self.bidir.get().is_none_or(|c| c.awaits_nothing())
    }

    /// How long the connection has not been used, either way.
    fn idle_for(&self) -> Duration {
        let idle = self.last_used.idle_for();
        match self.bidir.get() {
            Some(client) => idle.min(client.idle_for()),
            None => idle,
        }
    }

    /// Chooses the connection to close if [`may_close`](Self::may_close)
    /// holds and it was not used for `timeout` (any time with `None`).
    /// From then on requests that expect a reply are not processed; the
    /// caller sends `CloseConnection`.
    ///
    /// With calls to the client over the connection (bidirectional GIOP),
    /// none may await its reply, and none went out for `timeout`; from
    /// then on new calls to the client go elsewhere.
    pub(crate) fn choose_idle(&self, timeout: Option<Duration>) -> bool {
        let mut requests = self.requests.lock().unwrap();
        if requests.closing
            || !requests.pending.is_empty()
            || timeout.is_some_and(|t| self.last_used.idle_for() < t)
            || self.inbound.mid_message()
        {
            return false;
        }
        if let Some(client) = self.bidir.get() {
            if !client.choose_close(timeout) {
                return false;
            }
        }
        requests.closing = true;
        true
    }

    /// `CancelRequest`: drops the fragments of the request, and its reply.
    pub(crate) fn cancel_request(&self, request_id: u32) {
        self.inbound.side().assembler.cancel(request_id);
        self.cancel(request_id);
    }

    fn cancel(&self, request_id: u32) {
        let mut requests = self.requests.lock().unwrap();
        if requests.pending.contains(&request_id) && requests.cancelled.insert(request_id) {
            self.cancelled.fetch_add(1, Ordering::Release);
        }
    }

    fn is_cancelled(&self, request_id: u32) -> bool {
        if self.cancelled.load(Ordering::Acquire) == 0 {
            return false;
        }
        self.requests
            .lock()
            .unwrap()
            .cancelled
            .contains(&request_id)
    }

    /// Forgets the request; returns whether it was cancelled.
    fn end(&self, request_id: u32) -> bool {
        self.last_used.touch();
        let mut requests = self.requests.lock().unwrap();
        requests.pending.remove(&request_id);
        let cancelled = requests.cancelled.remove(&request_id);
        if cancelled {
            self.cancelled.fetch_sub(1, Ordering::Release);
        }
        cancelled
    }
}

/// Where the reply to one request goes. Dropping it without a reply
/// forgets the request.
struct ReplyTo {
    sink: Option<Sink>,
    version: Version,
    order: ByteOrder,
    request_id: u32,
    response: bool,
    /// A oneway request sent with `SYNC_WITH_SERVER`: answered with an
    /// empty reply before the servant runs ([`ReplyTo::ack`]).
    ack_first: bool,
    /// The `Messaging::SyncScope` the `response_flags` say.
    sync_scope: i16,
}

enum Sink {
    /// A server connection.
    Conn(Arc<ServerConn>),
    /// The thread waiting for a colocated call.
    Local(std_mpsc::Sender<Vec<u8>>),
}

impl ReplyTo {
    fn new(
        conn: &Arc<ServerConn>,
        version: Version,
        order: ByteOrder,
        request_id: u32,
        flags: u8,
    ) -> ReplyTo {
        ReplyTo::with_sink(
            Sink::Conn(Arc::clone(conn)),
            version,
            order,
            request_id,
            flags,
        )
    }

    fn with_sink(
        sink: Sink,
        version: Version,
        order: ByteOrder,
        request_id: u32,
        flags: u8,
    ) -> ReplyTo {
        // GIOP 1.2 RequestHeader: 0x00 for SYNC_NONE and SYNC_WITH_TRANSPORT,
        // 0x01 for SYNC_WITH_SERVER, 0x03 for SYNC_WITH_TARGET (and a
        // two-way request). GIOP 1.0 and 1.1 have only the low bit.
        let sync_scope = match flags & 0x03 {
            0x00 => pi::sync_scope::SYNC_NONE,
            0x01 => pi::sync_scope::SYNC_WITH_SERVER,
            _ => pi::sync_scope::SYNC_WITH_TARGET,
        };
        ReplyTo {
            sink: Some(sink),
            version,
            order,
            request_id,
            response: flags & 0x01 != 0,
            ack_first: flags & 0x03 == 0x01,
            sync_scope,
        }
    }

    fn local(
        tx: std_mpsc::Sender<Vec<u8>>,
        version: Version,
        order: ByteOrder,
        request_id: u32,
        flags: u8,
    ) -> ReplyTo {
        ReplyTo::with_sink(Sink::Local(tx), version, order, request_id, flags)
    }

    /// `SYNC_WITH_SERVER`: the server has the request and its target, so
    /// the client gets an empty `NO_EXCEPTION` reply now, before the
    /// servant runs; what the servant does is not sent.
    fn ack(&mut self) {
        if !self.ack_first || !self.response {
            return;
        }
        self.response = false;
        let msg =
            match ServerReply::new(self.version, self.order, self.request_id, CodeSets::DEFAULT)
                .and_then(ServerReply::finish)
            {
                Ok(msg) => msg,
                Err(_) => return,
            };
        trace::debug!(
            "request id {}: SYNC_WITH_SERVER, answered before the upcall",
            self.request_id
        );
        match &self.sink {
            Some(Sink::Conn(conn)) => {
                if !conn.is_cancelled(self.request_id) {
                    conn.send(msg);
                }
            }
            Some(Sink::Local(tx)) => {
                let _ = tx.send(msg.into_vec());
            }
            None => {}
        }
    }

    /// The connection the request came from.
    fn conn(&self) -> Option<Arc<ServerConn>> {
        match &self.sink {
            Some(Sink::Conn(c)) => Some(Arc::clone(c)),
            _ => None,
        }
    }

    fn is_cancelled(&self) -> bool {
        match &self.sink {
            Some(Sink::Conn(c)) => c.is_cancelled(self.request_id),
            _ => false,
        }
    }

    /// Queues the reply, unless the request was oneway or cancelled. A
    /// reply over the largest message is replaced by `MARSHAL`, completed
    /// yes.
    fn send(mut self, msg: OutMessage) {
        match self.sink.take() {
            Some(Sink::Conn(conn)) => {
                let cancelled = conn.end(self.request_id);
                if !self.response || cancelled {
                    return;
                }
                if msg.len() <= conn.max_message_size {
                    if conn.fragment_size > 0 {
                        conn.send(msg.fragment(conn.fragment_size));
                    } else {
                        conn.send(msg);
                    }
                    return;
                }
                trace::warning!(
                    "reply to request id {} of {} bytes is over the largest GIOP message \
                     ({} bytes, -ORBgiopMaxMsgSize): replying MARSHAL",
                    self.request_id,
                    msg.len(),
                    conn.max_message_size
                );
                let e =
                    SystemException::new(SystemExceptionKind::MARSHAL, 0, CompletionStatus::Yes);
                if let Some(msg) =
                    system_exception_reply(self.version, self.order, self.request_id, &e, &[])
                {
                    conn.send(msg.into());
                }
            }
            Some(Sink::Local(tx)) if self.response => {
                let _ = tx.send(msg.into_vec());
            }
            Some(Sink::Local(_)) | None => {}
        }
    }

    /// Sends the client to `ior` with `LOCATION_FORWARD`.
    fn forward(self, ior: &Ior) {
        self.forward_with(ior, &[]);
    }

    fn forward_with(self, ior: &Ior, contexts: &[ServiceContext]) {
        trace::debug!(
            "request id {}: replying LOCATION_FORWARD to {}",
            self.request_id,
            crate::trace::IorSummary(ior)
        );
        if !self.response {
            return;
        }
        match location_forward_reply(self.version, self.order, self.request_id, ior, contexts) {
            Some(msg) => self.send(msg.into()),
            None => drop(self),
        }
    }

    fn system(self, e: &SystemException) {
        self.system_with(e, &[]);
    }

    fn system_with(self, e: &SystemException, contexts: &[ServiceContext]) {
        trace::debug!("request id {}: replying {e}", self.request_id);
        if !self.response {
            return;
        }
        match system_exception_reply(self.version, self.order, self.request_id, e, contexts) {
            Some(msg) => self.send(msg.into()),
            None => drop(self),
        }
    }
}

impl Drop for ReplyTo {
    fn drop(&mut self) {
        if let Some(Sink::Conn(conn)) = self.sink.take() {
            conn.end(self.request_id);
        }
    }
}

/// How long a client has for the TLS handshake.
const HANDSHAKE_TIME: Duration = Duration::from_secs(30);

/// A socket bound before the runtime takes it.
enum Bound {
    Tcp(std::net::TcpListener),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixListener),
}

/// A socket the server listens on.
enum Listener {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(tokio::net::UnixListener),
}

impl Listener {
    async fn accept(&self) -> io::Result<Stream> {
        match self {
            Listener::Tcp(l) => {
                let (stream, _) = l.accept().await?;
                let _ = stream.set_nodelay(true);
                Ok(Stream::Tcp(stream))
            }
            #[cfg(unix)]
            Listener::Unix(l) => Ok(Stream::Unix(l.accept().await?.0)),
        }
    }
}

async fn accept_loop(
    server: Weak<Server>,
    listener: Listener,
    tls: Option<Arc<rustls::ServerConfig>>,
    limit: Option<Arc<Semaphore>>,
) {
    loop {
        // At the connection limit, new connections wait in the backlog.
        let permit = match &limit {
            Some(limit) => Some(connection_permit(&server, limit).await),
            None => None,
        };
        let Ok(stream) = listener.accept().await else {
            // Out of file descriptors and the like: try again shortly.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Some(server) = server.upgrade() else {
            return;
        };
        if server.is_shutting_down() {
            return;
        }
        tokio::spawn(serve(server, stream, tls.clone(), permit));
    }
}

/// A place for one more connection under `-ORBmaxServerConnections`. When
/// all are taken, the connection used least recently with no request
/// running is closed, and so on each second until a place is free.
async fn connection_permit(server: &Weak<Server>, limit: &Arc<Semaphore>) -> OwnedSemaphorePermit {
    loop {
        if let Ok(permit) = Arc::clone(limit).try_acquire_owned() {
            return permit;
        }
        if let Some(server) = server.upgrade() {
            server.close_least_used();
        }
        let wait = Arc::clone(limit).acquire_owned();
        if let Ok(Ok(permit)) = tokio::time::timeout(Duration::from_secs(1), wait).await {
            return permit;
        }
    }
}

/// Closes the server connections idle for `timeout`, until the server is
/// gone or shut down (which aborts the task).
async fn close_idle(server: Weak<Server>, timeout: Duration) {
    let period = idle::scan_period(timeout);
    loop {
        tokio::time::sleep(period).await;
        let Some(server) = server.upgrade() else {
            return;
        };
        if server.is_shutting_down() {
            return;
        }
        server.close_idle_connections(timeout);
    }
}

/// Serves one connection. `_permit` is its place under
/// `-ORBmaxServerConnections`, given back when the client has closed.
async fn serve(
    server: Arc<Server>,
    stream: Stream,
    tls: Option<Arc<rustls::ServerConfig>>,
    _permit: Option<OwnedSemaphorePermit>,
) {
    let peer = PeerAddr(stream.peer_addr());
    let session = match (tls, stream.tcp()) {
        (Some(config), Some(tcp)) => {
            match tokio::time::timeout(HANDSHAKE_TIME, tls::accept(tcp, config)).await {
                Ok(Ok(session)) => Some(session),
                // A failed handshake (a certificate refused, say), or none.
                Ok(Err(e)) => {
                    trace::info!("TLS handshake with {peer} failed: {e}");
                    return;
                }
                Err(_) => {
                    trace::info!("TLS handshake with {peer} timed out");
                    return;
                }
            }
        }
        _ => None,
    };
    trace::info!(
        "accepted a connection from {peer}{}",
        if session.is_some() { " with TLS" } else { "" }
    );
    let (reader, writer) = match stream.into_split() {
        Ok(halves) => halves,
        Err(e) => {
            trace::info!("connection from {peer} dropped: {e}");
            return;
        }
    };
    let out = Arc::new(Outbox::new(writer, session.clone(), peer.0));
    let conn = Arc::new(ServerConn {
        inbound: Arc::new(Inbound::new(
            reader,
            session,
            server.max_message_size,
            server.spin_wait,
        )),
        out: Out::Box(Arc::clone(&out)),
        code_sets: OnceLock::new(),
        requests: Mutex::default(),
        cancelled: AtomicUsize::new(0),
        version: AtomicVersion::new(Version::V1_0),
        permits: Arc::new(Semaphore::new(server.max_requests)),
        writer: Mutex::new(None),
        max_message_size: server.max_message_size,
        fragment_size: server.fragment_size,
        last_used: Stamp::new(),
        bidir: OnceLock::new(),
        originated: false,
        queue: Mutex::default(),
    });
    *conn.writer.lock().unwrap() = Some(tokio::spawn(write_loop(out)));
    let id = server.add_connection(&conn);
    let ended = read_loop(&server, &conn).await;
    server.remove_connection(id);
    if let Some(client) = conn.bidir.get() {
        // Calls to the client still waiting: after CloseConnection they
        // were not processed and may be sent again.
        client.fail(match ended {
            Ok(Ended::CloseConnection) => Closed::Orderly,
            Ok(Ended::Peer) => Closed::Failed("connection closed by the client".into()),
            Err(_) => Closed::Failed("malformed message".into()),
        });
        client.leave_pool();
    }
    match ended {
        Ok(Ended::Peer) => trace::info!("connection from {peer} closed by the client"),
        Ok(Ended::CloseConnection) => {
            trace::info!("connection from {peer} closed (CloseConnection or MessageError)");
            conn.close(Vec::new());
        }
        Err(version) => {
            trace::info!("malformed message from {peer}: sending MessageError and closing");
            if let Ok(msg) = MessageEncoder::message_error(version, server.order) {
                conn.close(msg);
            }
        }
    }
    // The writer ends once the requests still running have queued their
    // replies and dropped the connection.
}

/// Writes what [`Outbox::send`] queued, and shuts the stream down once the
/// outbox is closed (by `close`, or when the connection is dropped).
async fn write_loop(out: Arc<Outbox>) {
    enum Step {
        Write(WriteHalf, VecDeque<(OutMessage, usize)>),
        Wait,
        Shutdown(Option<WriteHalf>),
        End,
    }
    loop {
        let step = {
            let mut state = out.state.lock().unwrap();
            if state.failed {
                Step::End
            } else if !state.queue.is_empty() || state.flush {
                state.flush = false;
                match state.stream.take() {
                    Some(stream) => Step::Write(stream, std::mem::take(&mut state.queue)),
                    None => Step::End,
                }
            } else if state.closing {
                Step::Shutdown(state.stream.take())
            } else {
                Step::Wait
            }
        };
        match step {
            Step::Write(stream, batch) if out.tls.is_some() => {
                let tls = out.tls.as_deref().unwrap();
                for (msg, written) in &batch {
                    tls.encrypt(msg, *written);
                }
                if flush_tls(tls, &stream).await.is_err() {
                    let mut state = out.state.lock().unwrap();
                    state.failed = true;
                    state.queue.clear();
                    return;
                }
                out.state.lock().unwrap().stream = Some(stream);
            }
            Step::Write(mut stream, mut batch) => {
                // Everything queued, in as few writes as the socket takes.
                while !batch.is_empty() {
                    let result = {
                        let mut slices = Vec::new();
                        for (msg, written) in &batch {
                            if slices.len() == MAX_SLICES {
                                break;
                            }
                            slices.extend(msg.slices_from(*written, MAX_SLICES - slices.len()));
                        }
                        stream.write_vectored(&slices).await
                    };
                    match result {
                        Ok(n) if n > 0 => advance(&mut batch, n),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        _ => {
                            let mut state = out.state.lock().unwrap();
                            state.failed = true;
                            state.queue.clear();
                            return;
                        }
                    }
                }
                out.state.lock().unwrap().stream = Some(stream);
            }
            Step::Wait => out.ready.notified().await,
            Step::Shutdown(stream) => {
                if let Some(mut stream) = stream {
                    if let Some(tls) = &out.tls {
                        tls.close_notify();
                        let _ = flush_tls(tls, &stream).await;
                    }
                    let _ = stream.shutdown().await;
                }
                return;
            }
            Step::End => return,
        }
    }
}

/// Writes the TLS records waiting, waiting for the socket as needed.
async fn flush_tls(tls: &Tls, stream: &WriteHalf) -> io::Result<()> {
    while !tls.flush(|bytes| stream.try_write(bytes))? {
        stream.writable().await?;
    }
    Ok(())
}

/// Drops the first `n` bytes of the queued messages.
fn advance(batch: &mut VecDeque<(OutMessage, usize)>, mut n: usize) {
    while n > 0 {
        let Some((msg, written)) = batch.front_mut() else {
            return;
        };
        let left = msg.len() - *written;
        if n < left {
            *written += n;
            return;
        }
        n -= left;
        batch.pop_front();
    }
}

/// How a connection's read loop ended normally.
enum Ended {
    /// The client closed the stream.
    Peer,
    /// The client sent `CloseConnection` or `MessageError`.
    CloseConnection,
}

/// Reads requests until the connection ends. `Err` carries the GIOP
/// version for the `MessageError` sent back for a malformed message.
async fn read_loop(server: &Arc<Server>, conn: &Arc<ServerConn>) -> Result<Ended, Version> {
    loop {
        let (version, message) = match conn.inbound.next().await {
            Ok(read) => read,
            Err(ReadError::Closed(_) | ReadError::Truncated(_)) => return Ok(Ended::Peer),
            Err(ReadError::BadHeader(_)) => return Err(Version::V1_0),
            Err(ReadError::TooLarge(_, version) | ReadError::Malformed(version, _)) => {
                return Err(version);
            }
        };
        conn.last_used.touch();
        let message = match message {
            Received::Request(view, body) if conn.bidir.get().is_some() => {
                server.on_request_detached(conn, version, ReqHead::View(view), body);
                continue;
            }
            Received::Request(view, body) => {
                server
                    .on_request(conn, version, ReqHead::View(view), body)
                    .await;
                continue;
            }
            Received::Message(message) => message,
        };
        match message {
            Message::Request { header, body } if conn.bidir.get().is_some() => {
                server.on_request_detached(conn, version, ReqHead::Owned(header), body);
            }
            Message::Request { header, body } => {
                server
                    .on_request(conn, version, ReqHead::Owned(header), body)
                    .await;
            }
            Message::LocateRequest(header) => server.on_locate(conn, version, &header),
            Message::CancelRequest(header) => conn.cancel_request(header.request_id),
            Message::CloseConnection | Message::MessageError => {
                return Ok(Ended::CloseConnection);
            }
            // Replies to calls over a connection the client offered for
            // bidirectional GIOP.
            Message::Reply { ref header, .. } if conn.bidir.get().is_some() => {
                let id = header.request_id;
                conn.bidir.get().unwrap().deliver(id, message);
            }
            Message::LocateReply { ref header, .. } if conn.bidir.get().is_some() => {
                let id = header.request_id;
                conn.bidir.get().unwrap().deliver(id, message);
            }
            // Not bidirectional: replies have no request to answer.
            Message::Reply { .. } | Message::LocateReply { .. } | Message::Fragment { .. } => {
                return Err(version);
            }
        }
    }
}

/// The GIOP version of the last message of a connection, read and written
/// without a lock (one write per message).
#[derive(Debug)]
struct AtomicVersion(std::sync::atomic::AtomicU16);

impl AtomicVersion {
    fn new(version: Version) -> AtomicVersion {
        AtomicVersion(std::sync::atomic::AtomicU16::new(Self::pack(version)))
    }

    fn pack(version: Version) -> u16 {
        u16::from(version.major) << 8 | u16::from(version.minor)
    }

    fn get(&self) -> Version {
        let v = self.0.load(Ordering::Relaxed);
        Version {
            major: (v >> 8) as u8,
            minor: v as u8,
        }
    }

    fn set(&self, version: Version) {
        self.0.store(Self::pack(version), Ordering::Relaxed);
    }
}
