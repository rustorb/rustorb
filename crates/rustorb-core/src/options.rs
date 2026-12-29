//! The settings of an ORB and the `-ORB` command line options.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rustorb_cdr::ByteOrder;
use rustorb_giop::Version;

#[cfg(doc)]
use crate::Orb;
use crate::{CompletionStatus, SystemException, SystemExceptionKind};

/// Settings of an [`Orb`].
#[derive(Debug, Clone)]
pub struct OrbOptions {
    /// The highest GIOP version used for requests. A request uses the
    /// lower of this and the version of the target's IIOP profile.
    pub max_giop_version: Version,
    /// Byte order of the messages rustorb sends.
    pub byte_order: ByteOrder,
    /// How long to wait for a TCP connection; `None` waits until the call
    /// timeout expires, or as long as the operating system does. Expiry
    /// raises `TIMEOUT`, completed no. The initial value of
    /// [`Orb::set_connect_timeout`].
    pub connect_timeout: Option<Duration>,
    /// How long to wait for a reply; `None` waits forever. Expiry raises
    /// `TIMEOUT`, completed maybe. The initial value of
    /// [`Orb::set_call_timeout`]; see there for the timeouts that override
    /// it.
    pub request_timeout: Option<Duration>,
    /// Largest GIOP message, header included and fragments joined, that
    /// the ORB sends or accepts (`-ORBgiopMaxMsgSize N`; default 64 MiB).
    /// A request over it is not sent (`MARSHAL`, completed no), a reply
    /// over it is replaced by `MARSHAL`, completed yes; a message
    /// received over it closes the connection.
    pub max_message_size: usize,
    /// Splits GIOP 1.2 requests and replies longer than this many bytes
    /// into `Fragment` messages of at most this length
    /// (`-ORBgiopFragmentSize N`; at least 1024, rounded down to a
    /// multiple of 8). 0, the default, sends every message whole. GIOP 1.1
    /// messages are never split. See docs/message-size.md.
    pub fragment_size: usize,
    /// How many `LOCATION_FORWARD` replies one invocation follows before
    /// it gives up with `TRANSIENT`.
    pub max_forwards: u32,
    /// Initial references by name (`-ORBInitRef Name=URL`).
    pub init_refs: HashMap<String, String>,
    /// Base URL for initial references not in `init_refs`
    /// (`-ORBDefaultInitRef URL`); the name is appended after a `/`.
    pub default_init_ref: Option<String>,
    /// Number of tokio worker threads for network I/O.
    pub io_threads: usize,
    /// Addresses to listen on for requests (`-ORBendPoint giop:tcp:HOST:PORT`).
    /// Empty means one endpoint on every interface with a port the
    /// operating system chooses. The server side starts listening when the
    /// RootPOA is first used.
    pub endpoints: Vec<EndpointAddr>,
    /// Address published in IORs instead of the listening one
    /// (`-ORBendPointPublish giop:tcp:HOST:PORT`); a port of 0 keeps the
    /// listening port.
    pub endpoint_publish: Option<EndpointAddr>,
    /// Upcall threads kept running even when idle.
    pub min_server_threads: usize,
    /// Most upcall threads running at once (`-ORBmaxServerThreadPoolSize`).
    /// Requests beyond that wait in a queue.
    pub max_server_threads: usize,
    /// How long an upcall thread beyond `min_server_threads` waits for work
    /// before it ends.
    pub server_thread_idle_timeout: Duration,
    /// How long an upcall thread that answered a request waits for the
    /// next request of the same connection, to read and run it itself
    /// (`-ORBfollowLinger US`, in microseconds; docs/read-ownership.md).
    /// While such a thread runs a request, nobody else reads the
    /// connection, until the request has run this long: then the I/O task
    /// reads the requests behind it, so they wait at most about twice
    /// this. Zero turns this off: the I/O task reads every request.
    ///
    /// On the client, a blocking caller that read its own reply keeps
    /// reading the connection for its next call; the I/O task gets the
    /// reading back once no call has come for this long (and at once
    /// when another caller waits for it). Zero turns that off too.
    pub follow_linger: Duration,
    /// How many requests of one connection an upcall thread reads in a
    /// row before it lets the I/O task read again (`-ORBfollowLimit N`).
    /// Zero turns this off. No limit by default (`usize::MAX`): the thread
    /// stops anyway when the pool has other work queued, and each stop
    /// costs the next request a hand-over through the I/O task.
    pub follow_limit: usize,
    /// How long a thread waiting on a socket for a reply or the next
    /// request (one that reads it itself, docs/read-ownership.md) checks
    /// it in a loop before it sleeps (`-ORBspinWait US`). A message that
    /// arrives meanwhile is read without the thread being woken, which
    /// cuts a round trip by about the cost of a wake-up, at the price of a
    /// busy CPU while waiting. Zero (the default) sleeps at once.
    pub spin_wait: Duration,
    /// Requests of one connection that may wait or run at once. Beyond
    /// that the connection is not read until one completes.
    pub max_requests_per_connection: usize,
    /// Closes a client connection nothing was sent or received on for
    /// this long, with no reply awaited (`-ORBoutConScanPeriod S`, in
    /// seconds, 0 for never; default 120 s). The next call opens a new
    /// one. See docs/connections.md.
    pub client_idle_timeout: Option<Duration>,
    /// Closes a server connection with `CloseConnection` when no request
    /// came in for this long and none is running
    /// (`-ORBinConScanPeriod S`, in seconds, 0 for never; default 180 s).
    pub server_idle_timeout: Option<Duration>,
    /// Most connections the server side keeps open at once
    /// (`-ORBmaxServerConnections N`; 0, the default, for no limit). At
    /// the limit the connection used least recently, of those with no
    /// request running, is closed with `CloseConnection`, and new
    /// connections wait in the listen backlog until one ends.
    pub max_server_connections: usize,
    /// Most connections the client side opens to one server endpoint
    /// (`-ORBmaxConnectionsPerServer N`; default 4). Connections are
    /// opened as calls run at the same time: a call takes a connection no
    /// other call is on, opens another while under the limit, and at the
    /// limit shares the one with the fewest calls. 1 puts every call to
    /// a server on one connection, as before 0.8. An ORB that offers
    /// bidirectional GIOP opens one. See docs/connections.md.
    pub max_connections_per_server: usize,
    /// Offers the connections this ORB opens for requests from the server
    /// (bidirectional GIOP, `-ORBofferBiDirectionalGIOP 0|1`; default
    /// off): GIOP 1.2 requests carry the addresses of this ORB's endpoints
    /// in a `BI_DIR_IIOP` service context, and requests that come back
    /// over the connection reach the POAs with the `BidirectionalPolicy`
    /// `BOTH`. See docs/bidir-giop.md.
    pub offer_bidir: bool,
    /// Uses a connection a client offered for bidirectional GIOP to call
    /// the objects at the addresses it gave
    /// (`-ORBacceptBiDirectionalGIOP 0|1`; default off). See
    /// docs/bidir-giop.md for when the addresses are believed.
    pub accept_bidir: bool,
    /// The socket send buffer of each connection (`SO_SNDBUF`), client and
    /// server; `None` leaves the operating system's default (which on
    /// Linux grows as needed).
    pub socket_send_buffer: Option<usize>,
    /// The socket receive buffer of each connection (`SO_RCVBUF`); `None`
    /// leaves the operating system's default.
    pub socket_receive_buffer: Option<usize>,
    /// Addresses to listen on for requests over TLS (SSLIOP,
    /// `-ORBendPoint giop:ssl:HOST:PORT`). Published in the
    /// `TAG_SSL_SEC_TRANS` component of IORs; with TLS endpoints and none
    /// in [`endpoints`](OrbOptions::endpoints), the ORB has no unprotected
    /// endpoint. Needs [`tls`](OrbOptions::tls) with a key file.
    pub tls_endpoints: Vec<EndpointAddr>,
    /// Address published for the first TLS endpoint instead of the
    /// listening one (`-ORBendPointPublish giop:ssl:HOST:PORT`).
    pub tls_endpoint_publish: Option<EndpointAddr>,
    /// Unix domain sockets to listen on (omniORB's
    /// `-ORBendPoint giop:unix:PATH`, Linux and macOS only): each entry is
    /// the path of the socket. An empty path is a new socket in
    /// `/tmp/omni-USER/`, and a path ending in `/` a new socket in that
    /// directory. Published in the `TAG_OMNIORB_UNIX_TRANS` components of
    /// IORs, which clients on the same host use before TCP. See
    /// docs/unix-transport.md.
    pub unix_endpoints: Vec<String>,
    /// Certificates, key and checks of TLS connections, client and server.
    pub tls: TlsOptions,
    /// The trace level of the process (`-ORBtraceLevel N`), set when the
    /// ORB is created; `None` leaves it as it is (1 at first). See
    /// [`trace`](crate::trace) and docs/tracing.md.
    pub trace_level: Option<u32>,
    /// Whether trace lines on standard error start with the time
    /// (`-ORBtraceTime 0|1`), set when the ORB is created; `None` leaves
    /// it as it is (off at first).
    pub trace_time: Option<bool>,
    /// Whether the ORB's internal counters count
    /// (`-ORBstatistics 0|1`), set when the ORB is created; `None` leaves
    /// it as it is (off at first). See [`stats`](crate::stats).
    pub statistics: Option<bool>,
    /// The arguments the ORB was created with, for
    /// [`OrbInitInfo::arguments`](crate::pi::OrbInitInfo::arguments).
    /// [`Orb::init`] sets them to its arguments, ORB options included.
    pub arguments: Vec<String>,
    /// The ORB id (`-ORBid`), for the Portable Interceptors.
    pub orb_id: String,
    /// The server id (`-ORBServerId`), for the Portable Interceptors.
    pub server_id: String,
    /// The [`OrbInitializer`](crate::pi::OrbInitializer)s of this ORB,
    /// run after those of
    /// [`register_orb_initializer`](crate::pi::register_orb_initializer)
    /// (docs/portable-interceptors.md).
    pub initializers: Vec<Arc<dyn crate::pi::OrbInitializer>>,
}

/// The TLS settings of an ORB (docs/ssliop.md). Files are PEM.
///
/// A client connects with TLS to the objects whose IORs offer it when
/// [`ca_file`](TlsOptions::ca_file) is set; a server listens on the
/// [TLS endpoints](OrbOptions::tls_endpoints).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsOptions {
    /// The CA certificates trusted for the peer's certificate
    /// (`-ORBsslCAFile`). A client needs it to use TLS, a server to check
    /// client certificates.
    pub ca_file: Option<PathBuf>,
    /// This ORB's certificate, followed by its intermediate CAs
    /// (`-ORBsslCertFile`). Without it the certificates are read from
    /// [`key_file`](TlsOptions::key_file), which may hold both.
    pub cert_file: Option<PathBuf>,
    /// This ORB's private key, unencrypted (`-ORBsslKeyFile`). A server
    /// needs it; a client sends its certificate when it has one.
    pub key_file: Option<PathBuf>,
    /// Whether a server asks clients for a certificate
    /// (`-ORBsslVerifyClient none|optional|required`).
    pub client_auth: ClientAuth,
    /// Whether a client checks that the server's certificate is for the
    /// host it connects to, as named in the IOR (`-ORBsslVerifyHost 0|1`).
    /// The chain is checked either way.
    pub verify_host: bool,
}

impl Default for TlsOptions {
    fn default() -> TlsOptions {
        TlsOptions {
            ca_file: None,
            cert_file: None,
            key_file: None,
            client_auth: ClientAuth::None,
            verify_host: true,
        }
    }
}

/// Whether a TLS server asks clients for a certificate. A certificate a
/// client sends is checked against [`TlsOptions::ca_file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClientAuth {
    /// Clients are not asked.
    #[default]
    None,
    /// Clients are asked; one without a certificate is accepted.
    Optional,
    /// Clients without a valid certificate are refused.
    Required,
}

/// A TCP address of an endpoint, as in `giop:tcp:HOST:PORT` (or
/// `giop:ssl:HOST:PORT` for a TLS endpoint).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointAddr {
    /// Host name or address. Empty means every interface when listening,
    /// and the host name of the machine when published.
    pub host: String,
    /// TCP port; 0 lets the operating system choose.
    pub port: u16,
}

impl EndpointAddr {
    /// Parses `giop:tcp:HOST:PORT`; the host and the port may be empty, and
    /// an IPv6 address is written in brackets.
    pub fn parse(s: &str) -> Option<EndpointAddr> {
        EndpointAddr::parse_after(s.strip_prefix("giop:tcp:")?)
    }

    /// Parses `giop:ssl:HOST:PORT`, a TLS endpoint, like
    /// [`parse`](EndpointAddr::parse).
    pub fn parse_tls(s: &str) -> Option<EndpointAddr> {
        EndpointAddr::parse_after(s.strip_prefix("giop:ssl:")?)
    }

    fn parse_after(rest: &str) -> Option<EndpointAddr> {
        let (host, port) = rest.rsplit_once(':')?;
        let port = if port.is_empty() {
            0
        } else {
            port.parse().ok()?
        };
        let host = match host.strip_prefix('[') {
            Some(h) => h.strip_suffix(']')?,
            None if host.contains(':') => return None,
            None => host,
        };
        Some(EndpointAddr {
            host: host.to_owned(),
            port,
        })
    }
}

impl Default for OrbOptions {
    fn default() -> OrbOptions {
        OrbOptions {
            max_giop_version: Version::V1_2,
            byte_order: ByteOrder::NATIVE,
            connect_timeout: None,
            request_timeout: None,
            max_message_size: 64 * 1024 * 1024,
            fragment_size: 0,
            max_forwards: 16,
            init_refs: HashMap::new(),
            default_init_ref: None,
            io_threads: 2,
            endpoints: Vec::new(),
            endpoint_publish: None,
            min_server_threads: 4,
            max_server_threads: 100,
            server_thread_idle_timeout: Duration::from_secs(60),
            follow_linger: Duration::from_millis(1),
            follow_limit: usize::MAX,
            spin_wait: Duration::ZERO,
            max_requests_per_connection: 256,
            client_idle_timeout: Some(Duration::from_secs(120)),
            server_idle_timeout: Some(Duration::from_secs(180)),
            max_server_connections: 0,
            max_connections_per_server: 4,
            offer_bidir: false,
            accept_bidir: false,
            socket_send_buffer: None,
            socket_receive_buffer: None,
            tls_endpoints: Vec::new(),
            unix_endpoints: Vec::new(),
            tls_endpoint_publish: None,
            tls: TlsOptions::default(),
            trace_level: None,
            trace_time: None,
            statistics: None,
            arguments: Vec::new(),
            orb_id: String::new(),
            server_id: String::new(),
            initializers: Vec::new(),
        }
    }
}

impl OrbOptions {
    /// Reads ORB options from command line arguments and removes them,
    /// like `CORBA::ORB_init`. Other arguments are left in place.
    ///
    /// | Option | Setting |
    /// | --- | --- |
    /// | `-ORBInitRef Name=URL` | [`init_refs`](OrbOptions::init_refs) |
    /// | `-ORBid ID` | [`orb_id`](OrbOptions::orb_id) |
    /// | `-ORBServerId ID` | [`server_id`](OrbOptions::server_id) |
    /// | `-ORBDefaultInitRef URL` | [`default_init_ref`](OrbOptions::default_init_ref) |
    /// | `-ORBmaxGIOPVersion 1.1` | [`max_giop_version`](OrbOptions::max_giop_version) |
    /// | `-ORBgiopMaxMsgSize N` | [`max_message_size`](OrbOptions::max_message_size), in bytes (at least 1024) |
    /// | `-ORBgiopFragmentSize N` | [`fragment_size`](OrbOptions::fragment_size), in bytes (0, or at least 1024) |
    /// | `-ORBclientConnectTimeOutPeriod MS` | [`connect_timeout`](OrbOptions::connect_timeout) (0 for none) |
    /// | `-ORBclientCallTimeOutPeriod MS` | [`request_timeout`](OrbOptions::request_timeout) (0 for none) |
    /// | `-ORBsupportPerThreadTimeOut 0\|1` | accepted and ignored: per-thread timeouts always work |
    /// | `-ORBendPoint giop:tcp:HOST:PORT` | [`endpoints`](OrbOptions::endpoints) (repeatable) |
    /// | `-ORBendPointPublish giop:tcp:HOST:PORT` | [`endpoint_publish`](OrbOptions::endpoint_publish) (`all(addr)` for the default) |
    /// | `-ORBmaxServerThreadPoolSize N` | [`max_server_threads`](OrbOptions::max_server_threads) |
    /// | `-ORBfollowLinger US` | [`follow_linger`](OrbOptions::follow_linger), in microseconds |
    /// | `-ORBfollowLimit N` | [`follow_limit`](OrbOptions::follow_limit) |
    /// | `-ORBspinWait US` | [`spin_wait`](OrbOptions::spin_wait), in microseconds |
    /// | `-ORBoutConScanPeriod S` | [`client_idle_timeout`](OrbOptions::client_idle_timeout), in seconds (0 for never) |
    /// | `-ORBinConScanPeriod S` | [`server_idle_timeout`](OrbOptions::server_idle_timeout), in seconds (0 for never) |
    /// | `-ORBmaxServerConnections N` | [`max_server_connections`](OrbOptions::max_server_connections) (0 for no limit) |
    /// | `-ORBmaxConnectionsPerServer N` | [`max_connections_per_server`](OrbOptions::max_connections_per_server) (at least 1; also `-ORBmaxGIOPConnectionPerServer`) |
    /// | `-ORBofferBiDirectionalGIOP 0\|1` | [`offer_bidir`](OrbOptions::offer_bidir) |
    /// | `-ORBacceptBiDirectionalGIOP 0\|1` | [`accept_bidir`](OrbOptions::accept_bidir) |
    /// | `-ORBendPoint giop:ssl:HOST:PORT` | [`tls_endpoints`](OrbOptions::tls_endpoints) (repeatable) |
    /// | `-ORBendPointPublish giop:ssl:HOST:PORT` | [`tls_endpoint_publish`](OrbOptions::tls_endpoint_publish) |
    /// | `-ORBendPoint giop:unix:PATH` | [`unix_endpoints`](OrbOptions::unix_endpoints) (repeatable; Unix only) |
    /// | `-ORBsslCAFile PATH` | [`TlsOptions::ca_file`] |
    /// | `-ORBsslCertFile PATH` | [`TlsOptions::cert_file`] |
    /// | `-ORBsslKeyFile PATH` | [`TlsOptions::key_file`] |
    /// | `-ORBsslVerifyClient none\|optional\|required` | [`TlsOptions::client_auth`] |
    /// | `-ORBsslVerifyHost 0\|1` | [`TlsOptions::verify_host`] |
    /// | `-ORBtraceLevel N` | [`trace_level`](OrbOptions::trace_level) |
    /// | `-ORBtraceTime 0\|1` | [`trace_time`](OrbOptions::trace_time) |
    /// | `-ORBstatistics 0\|1` | [`statistics`](OrbOptions::statistics) |
    ///
    /// The value may also follow the option name after `=`, as in
    /// `-ORBmaxGIOPVersion=1.1`.
    pub fn parse_args(&mut self, args: &mut Vec<String>) -> Result<(), SystemException> {
        let mut rest = Vec::with_capacity(args.len());
        let mut iter = std::mem::take(args).into_iter();
        while let Some(arg) = iter.next() {
            let Some(option) = arg.strip_prefix("-ORB") else {
                rest.push(arg);
                continue;
            };
            let (name, inline) = match option.split_once('=') {
                Some((name, value))
                    if matches!(
                        name,
                        "maxGIOPVersion"
                            | "giopMaxMsgSize"
                            | "giopFragmentSize"
                            | "clientConnectTimeOutPeriod"
                            | "clientCallTimeOutPeriod"
                            | "supportPerThreadTimeOut"
                            | "maxServerThreadPoolSize"
                            | "followLinger"
                            | "followLimit"
                            | "spinWait"
                            | "outConScanPeriod"
                            | "inConScanPeriod"
                            | "maxServerConnections"
                            | "maxConnectionsPerServer"
                            | "maxGIOPConnectionPerServer"
                            | "offerBiDirectionalGIOP"
                            | "acceptBiDirectionalGIOP"
                            | "sslCAFile"
                            | "sslCertFile"
                            | "sslKeyFile"
                            | "sslVerifyClient"
                            | "sslVerifyHost"
                            | "traceLevel"
                            | "traceTime"
                            | "statistics"
                            | "id"
                            | "ServerId"
                    ) =>
                {
                    (name.to_owned(), Some(value.to_owned()))
                }
                _ => (option.to_owned(), None),
            };
            if !matches!(
                name.as_str(),
                "InitRef"
                    | "DefaultInitRef"
                    | "maxGIOPVersion"
                    | "giopMaxMsgSize"
                    | "giopFragmentSize"
                    | "clientConnectTimeOutPeriod"
                    | "clientCallTimeOutPeriod"
                    | "supportPerThreadTimeOut"
                    | "endPoint"
                    | "endPointPublish"
                    | "maxServerThreadPoolSize"
                    | "followLinger"
                    | "followLimit"
                    | "spinWait"
                    | "outConScanPeriod"
                    | "inConScanPeriod"
                    | "maxServerConnections"
                    | "maxConnectionsPerServer"
                    | "maxGIOPConnectionPerServer"
                    | "offerBiDirectionalGIOP"
                    | "acceptBiDirectionalGIOP"
                    | "sslCAFile"
                    | "sslCertFile"
                    | "sslKeyFile"
                    | "sslVerifyClient"
                    | "sslVerifyHost"
                    | "traceLevel"
                    | "traceTime"
                    | "statistics"
                    | "id"
                    | "ServerId"
            ) {
                rest.push(arg);
                continue;
            }
            let value = match inline.or_else(|| iter.next()) {
                Some(value) => value,
                None => return Err(bad_option()),
            };
            match name.as_str() {
                "InitRef" => {
                    let (id, url) = value.split_once('=').ok_or_else(bad_option)?;
                    self.init_refs.insert(id.to_owned(), url.to_owned());
                }
                "DefaultInitRef" => self.default_init_ref = Some(value),
                "maxGIOPVersion" => {
                    let (major, minor) = value.split_once('.').ok_or_else(bad_option)?;
                    let version = Version {
                        major: major.parse().map_err(|_| bad_option())?,
                        minor: minor.parse().map_err(|_| bad_option())?,
                    };
                    if !version.is_supported() {
                        return Err(bad_option());
                    }
                    self.max_giop_version = version;
                }
                "giopMaxMsgSize" => {
                    let n: usize = value.parse().map_err(|_| bad_option())?;
                    if n < MIN_MESSAGE_SIZE {
                        return Err(bad_option());
                    }
                    self.max_message_size = n;
                }
                "giopFragmentSize" => {
                    let n: usize = value.parse().map_err(|_| bad_option())?;
                    if n != 0 && n < MIN_MESSAGE_SIZE {
                        return Err(bad_option());
                    }
                    self.fragment_size = n;
                }
                "clientConnectTimeOutPeriod" => self.connect_timeout = millis(&value)?,
                "clientCallTimeOutPeriod" => self.request_timeout = millis(&value)?,
                // rustorb always honours per-thread timeouts.
                "supportPerThreadTimeOut" => {
                    if !matches!(value.as_str(), "0" | "1") {
                        return Err(bad_option());
                    }
                }
                "endPoint" if value.starts_with("giop:unix:") => {
                    if !cfg!(unix) {
                        return Err(bad_option());
                    }
                    self.unix_endpoints
                        .push(value["giop:unix:".len()..].to_owned());
                }
                "endPoint" if value.starts_with("giop:ssl:") => self
                    .tls_endpoints
                    .push(EndpointAddr::parse_tls(&value).ok_or_else(bad_option)?),
                "endPoint" => self
                    .endpoints
                    .push(EndpointAddr::parse(&value).ok_or_else(bad_option)?),
                // `all(addr)` (every address of the host, omniORB's
                // spelling) is what the ORB publishes anyway.
                "endPointPublish" if value == "all(addr)" => self.endpoint_publish = None,
                "endPointPublish" if value.starts_with("giop:ssl:") => {
                    self.tls_endpoint_publish =
                        Some(EndpointAddr::parse_tls(&value).ok_or_else(bad_option)?);
                }
                "endPointPublish" => {
                    self.endpoint_publish =
                        Some(EndpointAddr::parse(&value).ok_or_else(bad_option)?);
                }
                "maxServerThreadPoolSize" => {
                    let n: usize = value.parse().map_err(|_| bad_option())?;
                    if n == 0 {
                        return Err(bad_option());
                    }
                    self.max_server_threads = n;
                }
                "followLinger" => {
                    let us: u64 = value.parse().map_err(|_| bad_option())?;
                    self.follow_linger = Duration::from_micros(us);
                }
                "followLimit" => {
                    self.follow_limit = value.parse().map_err(|_| bad_option())?;
                }
                "spinWait" => {
                    let us: u64 = value.parse().map_err(|_| bad_option())?;
                    self.spin_wait = Duration::from_micros(us);
                }
                "outConScanPeriod" => self.client_idle_timeout = seconds(&value)?,
                "inConScanPeriod" => self.server_idle_timeout = seconds(&value)?,
                "maxServerConnections" => {
                    self.max_server_connections = value.parse().map_err(|_| bad_option())?;
                }
                "maxConnectionsPerServer" | "maxGIOPConnectionPerServer" => {
                    self.max_connections_per_server = match value.parse() {
                        Ok(n @ 1..) => n,
                        _ => return Err(bad_option()),
                    };
                }
                "sslCAFile" => self.tls.ca_file = Some(value.into()),
                "sslCertFile" => self.tls.cert_file = Some(value.into()),
                "sslKeyFile" => self.tls.key_file = Some(value.into()),
                "sslVerifyClient" => {
                    self.tls.client_auth = match value.as_str() {
                        "none" => ClientAuth::None,
                        "optional" => ClientAuth::Optional,
                        "required" => ClientAuth::Required,
                        _ => return Err(bad_option()),
                    };
                }
                "offerBiDirectionalGIOP" => self.offer_bidir = flag(&value)?,
                "acceptBiDirectionalGIOP" => self.accept_bidir = flag(&value)?,
                "sslVerifyHost" => {
                    self.tls.verify_host = match value.as_str() {
                        "0" => false,
                        "1" => true,
                        _ => return Err(bad_option()),
                    };
                }
                "traceLevel" => {
                    self.trace_level = Some(value.parse().map_err(|_| bad_option())?);
                }
                "id" => self.orb_id = value,
                "ServerId" => self.server_id = value,
                "traceTime" => {
                    self.trace_time = Some(match value.as_str() {
                        "0" => false,
                        "1" => true,
                        _ => return Err(bad_option()),
                    });
                }
                "statistics" => {
                    self.statistics = Some(match value.as_str() {
                        "0" => false,
                        "1" => true,
                        _ => return Err(bad_option()),
                    });
                }
                _ => unreachable!(),
            }
        }
        *args = rest;
        Ok(())
    }
}

fn flag(value: &str) -> Result<bool, SystemException> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(bad_option()),
    }
}

fn millis(value: &str) -> Result<Option<Duration>, SystemException> {
    let ms: u64 = value.parse().map_err(|_| bad_option())?;
    Ok((ms > 0).then(|| Duration::from_millis(ms)))
}

fn seconds(value: &str) -> Result<Option<Duration>, SystemException> {
    let s: u64 = value.parse().map_err(|_| bad_option())?;
    Ok((s > 0).then(|| Duration::from_secs(s)))
}

/// The smallest `-ORBgiopMaxMsgSize`: room for the headers of any request
/// and for a system exception reply.
const MIN_MESSAGE_SIZE: usize = 1024;

fn bad_option() -> SystemException {
    SystemException::new(SystemExceptionKind::BAD_PARAM, 0, CompletionStatus::No)
}
