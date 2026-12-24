//! Client side GIOP connections.
//!
//! A [`Connection`] owns one TCP stream. Requests are written under a lock,
//! and a reader task takes every message off the stream, joins fragments
//! and hands each `Reply` or `LocateReply` to the caller waiting for its
//! request id. A caller that is the only one waiting reads its reply
//! itself instead ([`Connection::read_reply_here`]). A connection to a
//! TLS endpoint does both through [`Tls`].
//!
//! Bidirectional GIOP (docs/bidir-giop.md) adds two cases. A connection
//! this ORB opened and offered for bidirectional use also takes requests
//! from the server: the reader task hands them to the server side through
//! a [`ServerConn`] over the same stream. And a connection a client
//! offered is used for calls to that client's objects: the [`Connection`]
//! then writes through the server connection's [`Outbox`], and the server
//! connection's reader hands it the replies.

use std::io::{self, IoSlice};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use std::time::{Duration, Instant};

use rustorb_cdr::ByteOrder;
use rustorb_giop::{
    Body, LocateReplyHeader, Message, MessageEncoder, OutMessage, ReplyView, ServiceContext,
    Version,
};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpSocket, TcpStream};
use tokio::sync::oneshot;

use crate::fasthash::FastMap;
use crate::idle::Stamp;
use crate::server::{Outbox, ReqHead, Server, ServerConn};
use crate::sock::{Stream, WriteHalf};
use crate::stats::{self, Counter};
use crate::tls::{self, Tls};
use crate::trace;
use crate::wire::{FirstRead, Here, Inbound, Lag, ReadError, Received};
use crate::{CodeSets, OrbOptions};

/// Why a connection stopped delivering replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Closed {
    /// The server sent `CloseConnection`: requests without a reply were
    /// not processed and may be sent again.
    Orderly,
    /// The stream failed, or a message could not be read.
    Failed(String),
}

/// At most this many pieces go into one vectored write.
const MAX_SLICES: usize = 64;

/// How long [`Connection::close`] waits to write `CloseConnection`.
const CLOSE_TIME: Duration = Duration::from_secs(2);

/// Why [`Connection::send`] did not write a message. Either way the
/// server cannot have read the whole of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendError {
    /// The deadline passed first.
    TimedOut,
    /// The stream failed; the connection is closed.
    Failed,
    /// The connection is being closed and took nothing: the message may
    /// go on a new connection.
    Closing,
}

/// What a connection runs over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Transport {
    /// Plain TCP (`giop:tcp`).
    Tcp,
    /// TLS over TCP (`giop:ssl`, SSLIOP).
    Tls,
    /// A Unix domain socket (omniORB's `giop:unix`); the host is the path
    /// of the socket and the port 0.
    Unix,
}

/// What the ORB pools connections by: host (or socket path), port, and
/// the transport.
pub(crate) type EndpointKey = (String, u16, Transport);

/// The ORB's client connections, by endpoint. Looked up on every call:
/// hashed cheaply ([`FastMap`]); its keys are the addresses this ORB
/// connected to.
pub(crate) type ConnectionPool = Mutex<FastMap<EndpointKey, Slot>>;

/// The connections to one endpoint (docs/connections.md): up to
/// [`OrbOptions::max_connections_per_server`], opened as calls run at
/// the same time. A call takes a connection no call is on, the one the
/// calling thread used last if it can; with none free it opens another,
/// and at the limit it shares the one with the fewest calls.
#[derive(Debug, Default)]
pub(crate) struct Slot {
    conns: Vec<Arc<Connection>>,
    /// Connections being opened for the endpoint.
    opening: usize,
    /// Wakes the calls waiting for a connection being opened.
    opened: Arc<tokio::sync::Notify>,
}

/// What [`Slot::pick`] chose.
pub(crate) enum Pick {
    /// Use this connection.
    Use(Lease),
    /// Open a connection; the slot counts it as opening.
    Open,
    /// Wait for one being opened, and pick again: the limit is reached
    /// with connections being opened only.
    Wait(Arc<tokio::sync::Notify>),
}

impl Slot {
    /// A slot with `conn` only (a connection a client offered for
    /// bidirectional GIOP).
    pub(crate) fn only(conn: Arc<Connection>) -> Slot {
        Slot {
            conns: vec![conn],
            ..Slot::default()
        }
    }

    /// The usable connections.
    pub(crate) fn usable(&self) -> impl Iterator<Item = &Arc<Connection>> {
        self.conns.iter().filter(|c| c.is_usable())
    }

    /// Whether the slot has `conn`.
    pub(crate) fn has(&self, conn: &Arc<Connection>) -> bool {
        self.conns.iter().any(|c| Arc::ptr_eq(c, conn))
    }

    /// Chooses the connection for a call, with at most `max` connections.
    pub(crate) fn pick(&mut self, max: usize) -> Pick {
        let me = thread_tag();
        let mut usable = 0;
        let mut best: Option<(&Arc<Connection>, usize)> = None;
        for c in self.conns.iter().filter(|c| c.is_usable()) {
            // Calls to a client's objects go over the connection it
            // offered: it may not be reachable otherwise.
            if c.is_accepted() {
                return Pick::Use(Lease::new(c));
            }
            usable += 1;
            let calls = c.calls.load(Ordering::Relaxed);
            if calls == 0 && c.last_thread.load(Ordering::Relaxed) == me {
                return Pick::Use(Lease::new(c));
            }
            if best.is_none_or(|(_, fewest)| calls < fewest) {
                best = Some((c, calls));
            }
        }
        match best {
            Some((c, 0)) => Pick::Use(Lease::new(c)),
            _ if usable + self.opening < max.max(1) => {
                self.opening += 1;
                Pick::Open
            }
            Some((c, _)) => {
                stats::count(Counter::connection_shares);
                Pick::Use(Lease::new(c))
            }
            None => Pick::Wait(Arc::clone(&self.opened)),
        }
    }

    /// Ends an opening [`pick`](Self::pick) asked for: `conn` joins the
    /// slot, unless it holds `max` usable connections already (others
    /// opened meanwhile); then the call uses the least busy of those and
    /// `conn` is returned to be closed.
    pub(crate) fn opened(
        &mut self,
        conn: Option<Arc<Connection>>,
        max: usize,
    ) -> Option<(Lease, Option<Arc<Connection>>)> {
        self.opening = self.opening.saturating_sub(1);
        self.opened.notify_waiters();
        let conn = conn?;
        let full = self.usable().any(|c| c.is_accepted()) || self.usable().count() >= max.max(1);
        if full {
            let existing = self
                .usable()
                .min_by_key(|c| (!c.is_accepted(), c.calls.load(Ordering::Relaxed)))
                .expect("a usable connection");
            return Some((Lease::new(existing), Some(conn)));
        }
        self.conns.retain(|c| c.is_usable());
        self.conns.push(Arc::clone(&conn));
        Some((Lease::new(&conn), None))
    }

    /// Takes the connections out that `choose` picks.
    pub(crate) fn take(
        &mut self,
        mut choose: impl FnMut(&Connection) -> bool,
    ) -> Vec<Arc<Connection>> {
        let mut taken = Vec::new();
        self.conns.retain(|c| {
            if choose(c) {
                taken.push(Arc::clone(c));
                false
            } else {
                true
            }
        });
        taken
    }

    /// Whether nothing is in the slot or being opened for it.
    pub(crate) fn is_empty(&self) -> bool {
        self.conns.is_empty() && self.opening == 0
    }
}

/// A connection taken for one call: counted as busy until dropped.
#[derive(Debug)]
pub(crate) struct Lease(Arc<Connection>);

impl Lease {
    /// Taken under the pool's lock, so that the next pick sees the call.
    fn new(conn: &Arc<Connection>) -> Lease {
        conn.calls.fetch_add(1, Ordering::Relaxed);
        conn.last_thread.store(thread_tag(), Ordering::Relaxed);
        Lease(Arc::clone(conn))
    }
}

impl std::ops::Deref for Lease {
    type Target = Arc<Connection>;

    fn deref(&self) -> &Arc<Connection> {
        &self.0
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.calls.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A number for the calling thread, never 0.
fn thread_tag() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! {
        static TAG: u64 = NEXT.fetch_add(1, Ordering::Relaxed);
    }
    TAG.with(|t| *t)
}

/// The answer to a request or a locate request.
#[derive(Debug)]
pub(crate) enum Answer {
    /// A `Reply`, its header read in place.
    Reply(ReplyView, Body),
    LocateReply(LocateReplyHeader, Body),
}

impl Answer {
    /// Id of the request this answers.
    pub(crate) fn request_id(&self) -> u32 {
        match self {
            Answer::Reply(view, _) => view.request_id(),
            Answer::LocateReply(header, _) => header.request_id,
        }
    }

    /// `received` if it is an answer, else `received` back.
    #[allow(clippy::result_large_err)]
    pub(crate) fn from_received(received: Received) -> Result<Answer, Received> {
        match received {
            Received::Reply(view, body) => Ok(Answer::Reply(view, body)),
            Received::Message(Message::LocateReply { header, body }) => {
                Ok(Answer::LocateReply(header, body))
            }
            other => Err(other),
        }
    }
}

/// What a waiting caller receives.
pub(crate) type Delivery = Result<Answer, Closed>;

#[derive(Debug)]
struct Pending {
    /// Request ids this ORB chose: hashed cheaply ([`FastMap`]).
    waiters: FastMap<u32, Waiter>,
    closed: Option<Closed>,
}

/// How a caller waits for its reply.
#[derive(Debug)]
enum Waiter {
    /// The caller means to read the reply on its own thread
    /// ([`Connection::read_reply_here`]) and has no channel: most calls
    /// read their reply themselves, and a channel per call would be an
    /// allocation for nothing. A reply someone else reads meanwhile is
    /// kept here; the caller takes it, or swaps in a channel to wait for
    /// the reader task ([`Connection::wait_reply`]).
    Here(Option<Answer>),
    /// The caller waits for the reader task to hand it the reply.
    Channel(oneshot::Sender<Delivery>),
}

impl Waiter {
    /// Whether the reply has not come yet.
    fn waits(&self) -> bool {
        !matches!(self, Waiter::Here(Some(_)))
    }
}

/// What [`Connection::expect_reply`] registered.
#[derive(Debug)]
pub(crate) enum Waiting {
    /// No channel: read the reply here, or ask
    /// [`Connection::wait_reply`] for it.
    Here,
    /// The reader task hands the reply to this channel.
    Channel(oneshot::Receiver<Delivery>),
}

/// What [`Connection::wait_reply`] found.
pub(crate) enum ReplyWait {
    /// The reply, or why it will not come.
    Ready(Delivery),
    /// Wait for the reader task on this channel.
    Channel(oneshot::Receiver<Delivery>),
}

/// Where a connection writes its requests.
enum Writer {
    /// A stream of its own (a connection this ORB opened).
    Stream(tokio::sync::Mutex<WriteHalf>),
    /// The outbox of a server connection a client offered for
    /// bidirectional GIOP.
    Outbox(Arc<Outbox>),
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Writer::Stream(_) => "Stream",
            Writer::Outbox(_) => "Outbox",
        })
    }
}

/// The server side of a connection this ORB opened and offered for
/// bidirectional GIOP.
pub(crate) struct Serving {
    pub(crate) server: Weak<Server>,
    pub(crate) conn: Arc<ServerConn>,
    /// The `BI_DIR_IIOP` service context with the ORB's listen points.
    context: ServiceContext,
}

impl std::fmt::Debug for Serving {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Serving").finish_non_exhaustive()
    }
}

/// One client connection to a server endpoint.
#[derive(Debug)]
pub(crate) struct Connection {
    endpoint: EndpointKey,
    inbound: Arc<Inbound>,
    writer: Writer,
    tls: Option<Arc<Tls>>,
    pending: Mutex<Pending>,
    next_request_id: AtomicU32,
    /// The code sets of the first request with a code set context; `None`
    /// until one was sent.
    code_sets: OnceLock<CodeSets>,
    /// The code set context of the requests, made once: the code sets
    /// are fixed for the connection.
    code_set_context: OnceLock<(CodeSets, ByteOrder, ServiceContext)>,
    /// Set under the `pending` lock (by [`close`](Self::close) too), so
    /// that an idle connection takes no new request once chosen to close.
    closing: AtomicBool,
    /// When a request or reply last went over the connection.
    last_used: Stamp,
    /// The pool the connection leaves when it ends.
    pool: Weak<ConnectionPool>,
    /// Set when the connection is offered for bidirectional GIOP.
    serving: OnceLock<Serving>,
    /// Whether a request with the `BI_DIR_IIOP` context went out.
    offered: AtomicBool,
    /// Calls on the connection now ([`Lease`]).
    calls: AtomicUsize,
    /// The thread that took the connection last ([`thread_tag`]).
    last_thread: AtomicU64,
}

impl Connection {
    /// Connects to `host:port`, with TLS when `tls` is given, or to the
    /// Unix socket at the path `host` with `unix`, and starts the reader
    /// task on the current runtime. The socket buffers are set before
    /// connecting, so that the window scale fits them.
    pub(crate) async fn connect(
        host: &str,
        port: u16,
        unix: bool,
        tls: Option<Arc<rustls::ClientConfig>>,
        options: &OrbOptions,
        pool: Weak<ConnectionPool>,
    ) -> io::Result<Arc<Connection>> {
        let max_message_size = options.max_message_size;
        let stream = if unix {
            connect_unix(host, options).await?
        } else {
            Stream::Tcp(connect_tcp(host, port, options).await?)
        };
        let session = match (tls, stream.tcp()) {
            (Some(config), Some(tcp)) => match tls::connect(tcp, config, host).await {
                Ok(session) => Some(session),
                Err(e) => {
                    trace::info!("TLS handshake with {host}:{port} failed: {e}");
                    return Err(e);
                }
            },
            _ => None,
        };
        let transport = match (unix, session.is_some()) {
            (true, _) => Transport::Unix,
            (false, true) => Transport::Tls,
            (false, false) => Transport::Tcp,
        };
        let endpoint = (host.to_owned(), port, transport);
        trace::info!(
            "connected to {}{}",
            Peer(&endpoint),
            if session.is_some() { " with TLS" } else { "" }
        );
        let (reader, writer) = stream.into_split()?;
        let conn = Arc::new(Connection {
            endpoint,
            inbound: Arc::new(Inbound::new(
                reader,
                session.clone(),
                max_message_size,
                options.spin_wait,
            )),
            writer: Writer::Stream(tokio::sync::Mutex::new(writer)),
            tls: session,
            pending: Mutex::new(Pending {
                waiters: FastMap::default(),
                closed: None,
            }),
            // The side that opened a connection uses even request ids,
            // the other side odd ones (GIOP 1.2, bidirectional GIOP).
            next_request_id: AtomicU32::new(0),
            code_sets: OnceLock::new(),
            code_set_context: OnceLock::new(),
            closing: AtomicBool::new(false),
            last_used: Stamp::new(),
            pool,
            serving: OnceLock::new(),
            offered: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
            last_thread: AtomicU64::new(0),
        });
        tokio::spawn(read_loop(Arc::clone(&conn)));
        stats::count(Counter::connects);
        Ok(conn)
    }

    /// A connection for calls over a server connection that a client
    /// offered for bidirectional GIOP. It has no reader task: the server
    /// connection's reader hands it the replies ([`deliver`](Self::deliver)),
    /// and ends it ([`fail`](Self::fail)).
    pub(crate) fn accepted(
        endpoint: EndpointKey,
        inbound: Arc<Inbound>,
        out: Arc<Outbox>,
        pool: Weak<ConnectionPool>,
    ) -> Arc<Connection> {
        Arc::new(Connection {
            endpoint,
            inbound,
            writer: Writer::Outbox(out),
            tls: None,
            pending: Mutex::new(Pending {
                waiters: FastMap::default(),
                closed: None,
            }),
            next_request_id: AtomicU32::new(1),
            code_sets: OnceLock::new(),
            code_set_context: OnceLock::new(),
            closing: AtomicBool::new(false),
            last_used: Stamp::new(),
            pool,
            serving: OnceLock::new(),
            offered: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
            last_thread: AtomicU64::new(0),
        })
    }

    /// Whether this is a connection a client offered for bidirectional
    /// GIOP ([`accepted`](Self::accepted)).
    pub(crate) fn is_accepted(&self) -> bool {
        matches!(self.writer, Writer::Outbox(_))
    }

    /// Offers the connection for bidirectional GIOP: `context` (the
    /// `BI_DIR_IIOP` context) goes with the next GIOP 1.2 request, and
    /// requests from the server go to `server` through `conn`.
    pub(crate) fn serve(
        &self,
        server: Weak<Server>,
        conn: Arc<ServerConn>,
        context: ServiceContext,
    ) {
        let _ = self.serving.set(Serving {
            server,
            conn,
            context,
        });
    }

    /// The `BI_DIR_IIOP` context for a GIOP 1.2 request, until one has
    /// gone out ([`offered`](Self::offered)).
    pub(crate) fn bidir_context(&self) -> Option<&ServiceContext> {
        let serving = self.serving.get()?;
        (!self.offered.load(Ordering::Relaxed)).then_some(&serving.context)
    }

    /// Records that a request with the `BI_DIR_IIOP` context went out.
    pub(crate) fn offered(&self) {
        if !self.offered.swap(true, Ordering::Relaxed) {
            trace::info!(
                "offered the connection to {} for bidirectional GIOP",
                self.peer()
            );
        }
    }

    /// The reading side of the stream.
    pub(crate) fn inbound(&self) -> Arc<Inbound> {
        Arc::clone(&self.inbound)
    }

    pub(crate) fn endpoint(&self) -> &EndpointKey {
        &self.endpoint
    }

    /// Whether no call holds the connection ([`Lease`]).
    pub(crate) fn is_free(&self) -> bool {
        self.calls.load(Ordering::Relaxed) == 0
    }

    /// Whether the connection can take new requests.
    pub(crate) fn is_usable(&self) -> bool {
        !self.closing.load(Ordering::Acquire) && self.pending.lock().unwrap().closed.is_none()
    }

    pub(crate) fn next_request_id(&self) -> u32 {
        self.next_request_id.fetch_add(2, Ordering::Relaxed)
    }

    /// The code sets already announced on this connection, if any.
    pub(crate) fn code_sets(&self) -> Option<CodeSets> {
        self.code_sets.get().copied()
    }

    /// Fixes the code sets of the connection to `proposed` unless an
    /// earlier request fixed them, and returns the ones in force.
    pub(crate) fn claim_code_sets(&self, proposed: CodeSets) -> CodeSets {
        *self.code_sets.get_or_init(|| proposed)
    }

    /// The code set context announcing `cs` in byte order `order`.
    pub(crate) fn code_set_context(
        &self,
        cs: CodeSets,
        order: ByteOrder,
    ) -> std::borrow::Cow<'_, ServiceContext> {
        let (made_cs, made_order, context) = self
            .code_set_context
            .get_or_init(|| (cs, order, cs.context().to_service_context(order)));
        if (*made_cs, *made_order) == (cs, order) {
            std::borrow::Cow::Borrowed(context)
        } else {
            std::borrow::Cow::Owned(cs.context().to_service_context(order))
        }
    }

    /// Registers a caller waiting for the reply to `request_id`. With
    /// `here`, the caller means to read the reply on its own thread and
    /// gets no channel ([`Waiting::Here`]); it asks for one with
    /// [`wait_reply`](Self::wait_reply) if it has to wait for the reader
    /// task after all.
    pub(crate) fn expect_reply(&self, request_id: u32, here: bool) -> Result<Waiting, Closed> {
        let mut pending = self.pending.lock().unwrap();
        if let Some(closed) = &pending.closed {
            return Err(closed.clone());
        }
        if self.closing.load(Ordering::Acquire) {
            // Closed by this side with nothing outstanding: the request
            // was not sent, and goes on a new connection.
            return Err(Closed::Orderly);
        }
        self.last_used.touch();
        if here && !self.is_accepted() {
            pending.waiters.insert(request_id, Waiter::Here(None));
            return Ok(Waiting::Here);
        }
        let (tx, rx) = oneshot::channel();
        pending.waiters.insert(request_id, Waiter::Channel(tx));
        Ok(Waiting::Channel(rx))
    }

    /// For a caller registered with [`Waiting::Here`] that did not read
    /// its reply itself: the reply if the reader task (or another caller
    /// reading here) took it meanwhile, why it will not come if the
    /// connection ended, or else a channel the reader task hands it to.
    /// Checked and swapped under the lock [`deliver`](Self::deliver) and
    /// [`fail`](Self::fail) take, so no reply falls between the two.
    pub(crate) fn wait_reply(&self, request_id: u32) -> ReplyWait {
        let mut pending = self.pending.lock().unwrap();
        let Some(waiter) = pending.waiters.get_mut(&request_id) else {
            // Taken by `fail` (`forget` is the caller's own).
            let closed = pending
                .closed
                .clone()
                .unwrap_or_else(|| Closed::Failed("reply waiter gone".into()));
            return ReplyWait::Ready(Err(closed));
        };
        match waiter {
            Waiter::Here(answer @ Some(_)) => {
                let answer = answer.take().unwrap();
                pending.waiters.remove(&request_id);
                ReplyWait::Ready(Ok(answer))
            }
            Waiter::Here(None) => {
                let (tx, rx) = oneshot::channel();
                *waiter = Waiter::Channel(tx);
                ReplyWait::Channel(rx)
            }
            // Registered with a channel, which the caller holds already:
            // not expected; the channel it awaits gets the reply.
            Waiter::Channel(_) => {
                ReplyWait::Ready(Err(Closed::Failed("reply waiter has a channel".into())))
            }
        }
    }

    /// Whether `request_id` is the only reply waited for, and has not come.
    fn waits_alone(&self, request_id: u32) -> bool {
        let pending = self.pending.lock().unwrap();
        pending.closed.is_none()
            && pending.waiters.len() == 1
            && pending.waiters.get(&request_id).is_some_and(Waiter::waits)
    }

    /// Reads the reply to `request_id` on the calling thread, if it is the
    /// only reply waited for: one thread hand-over less than through the
    /// reader task. Replies to requests sent meanwhile are handed to their
    /// callers. `None` when the caller is to wait for the reader task
    /// after all (others wait too, the task is reading, or the connection
    /// ended); `Some(None)` when `deadline` passed.
    ///
    /// Blocks the thread; the caller is a thread of its own (the sync API
    /// runs the call with `block_on` outside the runtime).
    ///
    /// With `keep`, the caller keeps the reading after its reply, off the
    /// runtime's poller, for its next call on the connection: that costs
    /// no `epoll_ctl` and no read for nothing each call. `keep` gives the
    /// reading back to the reader task if no call comes within
    /// [`crate::OrbOptions::follow_linger`], and a caller that waits for
    /// the task meanwhile gives it back at once ([`resume`](Self::resume)).
    pub(crate) fn read_reply_here(
        &self,
        request_id: u32,
        deadline: Option<Instant>,
        keep: Option<&Lag>,
    ) -> Option<Option<Answer>> {
        if self.is_accepted() {
            // The server connection's reader reads.
            return None;
        }
        if !self.waits_alone(request_id) {
            return None;
        }
        if !self.inbound.claim() {
            return None;
        }
        // The reader task may have delivered the reply between the check
        // above and the claim; it reads no more now.
        if !self
            .pending
            .lock()
            .unwrap()
            .waiters
            .get(&request_id)
            .is_some_and(Waiter::waits)
        {
            self.inbound.release();
            return None;
        }
        loop {
            let (version, message) = match self.inbound.read_here(deadline, FirstRead::Wait) {
                Here::Message(version, message) => (version, message),
                Here::TimedOut => return Some(None),
                Here::HandedBack => return None,
            };
            let answer = match Answer::from_received(message) {
                Ok(answer) => answer,
                Err(other) => {
                    self.inbound.give_back(version, other);
                    return None;
                }
            };
            let id = answer.request_id();
            if id == request_id {
                self.forget(request_id);
                match keep {
                    // Requests from the server come through the reader
                    // task, which must read whatever arrives.
                    Some(lag) if self.serving.get().is_none() => self.keep_reading(lag),
                    _ => self.inbound.release(),
                }
                return Some(Some(answer));
            }
            self.deliver(answer);
        }
    }

    /// After its reply, the caller keeps the reading for its next call,
    /// unless another caller waits for a reply: that one waits for the
    /// reader task.
    fn keep_reading(&self, lag: &Lag) {
        self.inbound.busy(true);
        lag.watch(&self.inbound);
        stats::count(Counter::reply_keeps);
        // A caller that registered before this saw the reading with this
        // thread and left it ([`resume`](Self::resume) found nothing to
        // do): it gets the task back now. One that registers after this
        // finds the reading kept.
        if !self.pending.lock().unwrap().waiters.is_empty() {
            self.resume();
        }
    }

    /// Gives the reading back to the reader task if a caller kept it
    /// after its reply ([`read_reply_here`](Self::read_reply_here)): the
    /// calling caller waits for the task to read its reply.
    pub(crate) fn resume(&self) {
        self.inbound.resume();
    }

    /// Stops waiting for `request_id`, after a timeout.
    pub(crate) fn forget(&self, request_id: u32) {
        self.pending.lock().unwrap().waiters.remove(&request_id);
        self.last_used.touch();
    }

    /// Chooses the connection to close if no reply is awaited, nothing
    /// was sent or received for `timeout`, and no reply is being read.
    /// From then on it takes no request ([`expect_reply`] and [`send`]
    /// refuse them, to go on a new connection); the caller closes it
    /// with [`close`](Self::close).
    ///
    /// [`expect_reply`]: Self::expect_reply
    /// [`send`]: Self::send
    ///
    /// A connection offered for bidirectional GIOP is chosen only when no
    /// request from the server runs either, nor came in for `timeout`;
    /// from then on the requests from the server that expect a reply are
    /// not processed (the server sends them again after the
    /// `CloseConnection` that [`close_idle`](Self::close_idle) sends). A
    /// connection a client offered ([`accepted`](Self::accepted)) is never
    /// chosen: the server side closes it.
    pub(crate) fn choose_idle(&self, timeout: Duration) -> bool {
        if self.is_accepted() {
            return false;
        }
        let pending = self.pending.lock().unwrap();
        if pending.closed.is_some()
            || !pending.waiters.is_empty()
            || self.closing.load(Ordering::Acquire)
            || self.last_used.idle_for() < timeout
            || self.inbound.mid_message()
        {
            return false;
        }
        if let Some(serving) = self.serving.get() {
            if !serving.conn.choose_idle(Some(timeout)) {
                return false;
            }
        }
        self.closing.store(true, Ordering::Release);
        true
    }

    /// For a connection a client offered: chooses it to close if no reply
    /// is awaited and (with `timeout`) none was sent or received for that
    /// long. Called by the server connection under its own lock.
    pub(crate) fn choose_close(&self, timeout: Option<Duration>) -> bool {
        let pending = self.pending.lock().unwrap();
        if pending.closed.is_some() || self.closing.load(Ordering::Acquire) {
            return true;
        }
        if !pending.waiters.is_empty() || timeout.is_some_and(|t| self.last_used.idle_for() < t) {
            return false;
        }
        self.closing.store(true, Ordering::Release);
        true
    }

    /// Whether no reply is awaited, for a connection a client offered.
    pub(crate) fn awaits_nothing(&self) -> bool {
        self.pending.lock().unwrap().waiters.is_empty()
    }

    /// When a request or reply last went over the connection.
    pub(crate) fn idle_for(&self) -> Duration {
        self.last_used.idle_for()
    }

    /// Closes a connection [`choose_idle`](Self::choose_idle) chose: one
    /// offered for bidirectional GIOP with `CloseConnection` (GIOP 1.2,
    /// where either side may send it), so that the server sends again
    /// the requests it sent meanwhile; any other without.
    pub(crate) async fn close_idle(&self, order: ByteOrder) {
        let close_connection = self
            .offered
            .load(Ordering::Relaxed)
            .then_some((Version::V1_2, order));
        self.close(close_connection).await;
    }

    /// Writes one whole message, giving up at `deadline`. A message cut
    /// short by the deadline leaves the stream unusable, so the connection
    /// is then closed; one not started leaves it as it was.
    pub(crate) async fn send(
        &self,
        msg: &OutMessage,
        deadline: Option<Instant>,
    ) -> Result<(), SendError> {
        let writer = match &self.writer {
            Writer::Stream(writer) => writer,
            Writer::Outbox(out) => return self.send_outbox(out, msg),
        };
        let mut writer = match deadline {
            Some(at) => match tokio::time::timeout_at(at.into(), writer.lock()).await {
                Ok(writer) => writer,
                Err(_) => return Err(SendError::TimedOut),
            },
            None => writer.lock().await,
        };
        if self.closing.load(Ordering::Acquire) {
            return Err(SendError::Closing);
        }
        self.last_used.touch();
        trace::trace!("sent {} to {}", summary(msg), self.peer());
        if let Some(tls) = &self.tls {
            return self.send_tls(tls, &writer, msg, deadline).await;
        }
        let mut written = 0;
        while written < msg.len() {
            let (one, many);
            let slices: &[IoSlice<'_>] = match msg.as_single() {
                Some(bytes) => {
                    one = [IoSlice::new(&bytes[written..])];
                    &one
                }
                None => {
                    many = msg.slices_from(written, MAX_SLICES);
                    &many
                }
            };
            let write = writer.write_vectored(slices);
            let result = match deadline {
                Some(at) => match tokio::time::timeout_at(at.into(), write).await {
                    Ok(result) => result,
                    Err(_) if written == 0 => return Err(SendError::TimedOut),
                    Err(_) => {
                        let _ = writer.shutdown().await;
                        drop(writer);
                        self.fail(Closed::Failed("write timed out".into()));
                        return Err(SendError::TimedOut);
                    }
                },
                None => write.await,
            };
            match result {
                Ok(0) => {
                    drop(writer);
                    self.fail(Closed::Failed("write failed: stream closed".into()));
                    return Err(SendError::Failed);
                }
                Ok(n) => written += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    drop(writer);
                    self.fail(Closed::Failed(format!("write failed: {e}")));
                    return Err(SendError::Failed);
                }
            }
        }
        Ok(())
    }

    /// [`send`](Self::send) through a server connection's outbox, which
    /// writes it, or queues it for its writer task, without waiting.
    fn send_outbox(&self, out: &Outbox, msg: &OutMessage) -> Result<(), SendError> {
        if self.closing.load(Ordering::Acquire) {
            return Err(SendError::Closing);
        }
        self.last_used.touch();
        trace::trace!("sent {} to {}", summary(msg), self.peer());
        if out.send(msg.clone()) {
            Ok(())
        } else {
            self.fail(Closed::Failed("the connection is closed".into()));
            Err(SendError::Failed)
        }
    }

    /// [`send`](Self::send) over TLS. The whole message is encrypted at
    /// once and cannot be taken back, so a deadline passing before it is
    /// written closes the connection: the server never gets the rest of
    /// its last record.
    async fn send_tls(
        &self,
        tls: &Tls,
        writer: &WriteHalf,
        msg: &OutMessage,
        deadline: Option<Instant>,
    ) -> Result<(), SendError> {
        tls.encrypt(msg, 0);
        loop {
            match tls.flush(|bytes| writer.try_write(bytes)) {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(e) => {
                    self.fail(Closed::Failed(format!("write failed: {e}")));
                    return Err(SendError::Failed);
                }
            }
            let writable = match deadline {
                Some(at) => match tokio::time::timeout_at(at.into(), writer.writable()).await {
                    Ok(result) => result,
                    Err(_) => {
                        self.fail(Closed::Failed("write timed out".into()));
                        return Err(SendError::TimedOut);
                    }
                },
                None => writer.writable().await,
            };
            if let Err(e) = writable {
                self.fail(Closed::Failed(format!("write failed: {e}")));
                return Err(SendError::Failed);
            }
        }
    }

    /// Sends `CloseConnection` (when `version` is given) and shuts the
    /// stream down. Requests issued afterwards use a new connection.
    /// A peer that stopped reading gets [`CLOSE_TIME`] before the stream
    /// is dropped without it.
    ///
    /// An idle connection is closed without `CloseConnection`, which a
    /// client sends only from GIOP 1.2 on: the server sees the stream end
    /// with nothing outstanding, the orderly close of a client.
    ///
    /// A connection a client offered only takes no more requests: the
    /// server side closes the stream.
    pub(crate) async fn close(&self, close_connection: Option<(Version, ByteOrder)>) {
        self.closing.store(true, Ordering::Release);
        let writer = match &self.writer {
            Writer::Stream(writer) => writer,
            Writer::Outbox(_) => return,
        };
        trace::info!("closing the connection to {}", self.peer());
        let msg = match close_connection {
            Some((version, order)) => match MessageEncoder::close_connection(version, order) {
                Ok(msg) => Some(msg),
                Err(_) => return,
            },
            None => None,
        };
        let _ = tokio::time::timeout(CLOSE_TIME, async {
            let mut writer = writer.lock().await;
            match &self.tls {
                Some(tls) => {
                    if let Some(msg) = msg {
                        tls.encrypt(&msg.into(), 0);
                    }
                    tls.close_notify();
                    while let Ok(false) = tls.flush(|bytes| writer.try_write(bytes)) {
                        if writer.writable().await.is_err() {
                            break;
                        }
                    }
                }
                None => {
                    if let Some(msg) = msg {
                        let _ = writer.write_all(&msg).await;
                    }
                }
            }
            let _ = writer.shutdown().await;
        })
        .await;
    }

    /// Marks the connection closed and wakes every waiting caller.
    pub(crate) fn fail(&self, why: Closed) {
        let waiters = {
            let mut pending = self.pending.lock().unwrap();
            if pending.closed.is_none() {
                pending.closed = Some(why.clone());
                match &why {
                    _ if self.closing.load(Ordering::Acquire) => {
                        trace::info!("connection to {} closed", self.peer());
                    }
                    Closed::Orderly => {
                        trace::info!("{} closed the connection (CloseConnection)", self.peer())
                    }
                    Closed::Failed(e) => trace::info!("connection to {} lost: {e}", self.peer()),
                }
            }
            std::mem::take(&mut pending.waiters)
        };
        // Ends the wait of a caller reading its reply. The stream of a
        // connection a client offered belongs to the server connection.
        if !self.is_accepted() {
            self.inbound.shutdown();
        }
        for (_, waiter) in waiters {
            // A caller without a channel finds `closed` in `wait_reply`.
            if let Waiter::Channel(tx) = waiter {
                let _ = tx.send(Err(why.clone()));
            }
        }
    }

    /// `host:port` of the server, for trace lines.
    fn peer(&self) -> Peer<'_> {
        Peer(&self.endpoint)
    }

    pub(crate) fn deliver(&self, answer: Answer) {
        self.last_used.touch();
        let id = answer.request_id();
        let mut pending = self.pending.lock().unwrap();
        match pending.waiters.get_mut(&id) {
            // Kept for the caller, which reads no more here: it takes it
            // in `wait_reply`.
            Some(Waiter::Here(slot @ None)) => *slot = Some(answer),
            Some(Waiter::Channel(_)) => {
                let Some(Waiter::Channel(tx)) = pending.waiters.remove(&id) else {
                    unreachable!()
                };
                drop(pending);
                let _ = tx.send(Ok(answer));
            }
            // A second reply to one request, or none awaited: dropped.
            Some(Waiter::Here(Some(_))) | None => {}
        }
    }
}

/// Opens a TCP connection to `host:port`, trying each address in turn.
async fn connect_tcp(host: &str, port: u16, options: &OrbOptions) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no address");
    for addr in tokio::net::lookup_host((host, port)).await? {
        let socket = if addr.is_ipv4() {
            TcpSocket::new_v4()?
        } else {
            TcpSocket::new_v6()?
        };
        if let Some(size) = options.socket_send_buffer {
            socket.set_send_buffer_size(u32::try_from(size).unwrap_or(u32::MAX))?;
        }
        if let Some(size) = options.socket_receive_buffer {
            socket.set_recv_buffer_size(u32::try_from(size).unwrap_or(u32::MAX))?;
        }
        match socket.connect(addr).await {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                return Ok(stream);
            }
            Err(e) => {
                trace::info!("could not connect to {addr} ({host}:{port}): {e}");
                last = e;
            }
        }
    }
    Err(last)
}

/// Opens a connection to the Unix socket at `path`.
#[cfg(unix)]
async fn connect_unix(path: &str, options: &OrbOptions) -> io::Result<Stream> {
    let stream = match tokio::net::UnixStream::connect(path).await {
        Ok(stream) => stream,
        Err(e) => {
            trace::info!("could not connect to unix:{path}: {e}");
            return Err(e);
        }
    };
    let socket = socket2::SockRef::from(&stream);
    if let Some(size) = options.socket_send_buffer {
        socket.set_send_buffer_size(size)?;
    }
    if let Some(size) = options.socket_receive_buffer {
        socket.set_recv_buffer_size(size)?;
    }
    Ok(Stream::Unix(stream))
}

#[cfg(not(unix))]
async fn connect_unix(_: &str, _: &OrbOptions) -> io::Result<Stream> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The server of a connection in trace lines.
pub(crate) struct Peer<'a>(pub(crate) &'a EndpointKey);

impl std::fmt::Display for Peer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            (path, _, Transport::Unix) => write!(f, "unix:{path}"),
            (host, port, _) => write!(f, "{host}:{port}"),
        }
    }
}

/// The type, version and size of an outgoing message, for trace lines.
pub(crate) fn summary(msg: &OutMessage) -> trace::MessageSummary<'_> {
    let head = msg.pieces().next().unwrap_or(&[]);
    trace::MessageSummary(head, msg.len())
}

async fn read_loop(conn: Arc<Connection>) {
    let why = match read_messages(&conn).await {
        Ok(why) => why,
        Err(e) => Closed::Failed(e),
    };
    conn.fail(why);
    if let Writer::Stream(writer) = &conn.writer {
        let _ = writer.lock().await.shutdown().await;
    }
    // The socket closes once the last caller holding the connection is
    // done with it.
    conn.leave_pool();
}

impl Connection {
    /// Takes the connection out of its pool, under every key it has there
    /// (a connection a client offered has one per listen point).
    pub(crate) fn leave_pool(self: &Arc<Self>) {
        if let Some(pool) = self.pool.upgrade() {
            pool.lock().unwrap().retain(|_, slot| {
                slot.take(|c| std::ptr::eq(c, &**self));
                !slot.is_empty()
            });
        }
    }
}

/// Reads messages until the stream ends. Returns how it ended.
async fn read_messages(conn: &Connection) -> Result<Closed, String> {
    loop {
        let (version, message) = match conn.inbound.next().await {
            Ok(read) => read,
            Err(ReadError::Closed(e)) if e.kind() == io::ErrorKind::UnexpectedEof => {
                return Err("connection closed by the server".into());
            }
            Err(ReadError::Closed(e) | ReadError::Truncated(e)) => {
                return Err(format!("read failed: {e}"));
            }
            Err(ReadError::BadHeader(e) | ReadError::Malformed(_, e)) => return Err(e),
            Err(ReadError::TooLarge(total, _)) => {
                return Err(format!("message of {total} bytes exceeds the limit"));
            }
        };
        let message = match message {
            Received::Message(Message::LocateReply { header, body }) => {
                conn.deliver(Answer::LocateReply(header, body));
                continue;
            }
            Received::Message(message) => message,
            Received::Reply(view, body) => {
                conn.deliver(Answer::Reply(view, body));
                continue;
            }
            Received::Request(view, body) => {
                // As `Message::Request` below.
                if let Some(serving) = conn.serving.get() {
                    if let Some(server) = serving.server.upgrade() {
                        let head = ReqHead::View(view);
                        server.on_request_detached(&serving.conn, version, head, body);
                    }
                }
                continue;
            }
        };
        match message {
            // Made into `Received::Reply` and delivered above.
            Message::Reply { header, body } => conn.deliver(Answer::Reply(header.into(), body)),
            Message::LocateReply { header, body } => {
                conn.deliver(Answer::LocateReply(header, body))
            }
            Message::CloseConnection => return Ok(Closed::Orderly),
            Message::MessageError => return Err("the server sent MessageError".into()),
            Message::Request { header, body } => {
                // Without an offer of bidirectional GIOP, requests from
                // the server are not expected and are dropped.
                if let Some(serving) = conn.serving.get() {
                    if let Some(server) = serving.server.upgrade() {
                        let head = ReqHead::Owned(header);
                        server.on_request_detached(&serving.conn, version, head, body);
                    }
                }
            }
            Message::LocateRequest(header) => {
                if let Some(serving) = conn.serving.get() {
                    if let Some(server) = serving.server.upgrade() {
                        server.on_locate_request(&serving.conn, version, &header);
                    }
                }
            }
            Message::CancelRequest(header) => {
                if let Some(serving) = conn.serving.get() {
                    serving.conn.cancel_request(header.request_id);
                }
            }
            Message::Fragment { .. } => {}
        }
    }
}
