use std::borrow::Cow;
use std::collections::VecDeque;
use std::io;
use std::net::{IpAddr, Shutdown, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use russh::keys::{Algorithm, HashAlg, PrivateKey};
use russh::server::{
    Auth, Handle, Handler, Msg, PublicKeyOffer, Response, RunningSession, Session as SshSession,
    VerifiedPublicKey, run_stream,
};
use russh::{Channel, ChannelId, ChannelOpenFailure, MethodKind, MethodSet, Preferred, SshId};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc, oneshot, watch};

use crate::state::AppState;

use super::limit::Limiter;
use super::line::{Line, ReadError};
use super::render::Term;
use super::session::Session;

const KEY_QUEUE: usize = 64;
const DEFAULT_WIDTH: usize = 80;
const DEFAULT_HEIGHT: usize = 24;

/// A connection that has not asked for a shell by now, banner included, is a
/// scanner or a stalled handshake, and it is holding a session slot to do it.
const SHELL_WINDOW: Duration = Duration::from_secs(30);

/// How long a client told to disconnect gets to close its side.
const HANG_UP_WINDOW: Duration = Duration::from_secs(2);

/// An RSA key signing with SHA-1, which OpenSSH refuses too.
const RSA_SHA1: Algorithm = Algorithm::Rsa { hash: None };

const CR: u8 = 0x0D;
const LF: u8 = 0x0A;

/// The host key is the board's identity to every caller's `known_hosts`, so
/// it has to outlive the pod. Without a file the board still answers, under a
/// key that changes on every restart.
fn host_key() -> Option<PrivateKey> {
    match std::env::var("BBS_SSH_HOST_KEY_FILE") {
        Ok(path) => match russh::keys::load_secret_key(&path, None) {
            Ok(key) => Some(key),
            Err(e) => {
                tracing::error!(%path, error = %e, "[bbs] ssh host key unreadable, ssh off");
                None
            }
        },
        Err(_) => {
            tracing::warn!("[bbs] BBS_SSH_HOST_KEY_FILE unset, ssh host key is ephemeral");
            PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).ok()
        }
    }
}

fn config(key: PrivateKey) -> russh::server::Config {
    let keepalive = super::keepalive();
    russh::server::Config {
        server_id: SshId::Standard(Cow::Borrowed("SSH-2.0-KBVE")),
        // `none` would let a client in before it ever shows a key, leaving
        // nothing to remember. Keyless clients still get in, as guests, by
        // keyboard-interactive with no prompts.
        methods: MethodSet::from(&[MethodKind::PublicKey, MethodKind::KeyboardInteractive][..]),
        // Every key a client holds that is not the remembered one is turned
        // away so it tries the next, and each turn costs this much.
        auth_rejection_time: Duration::from_millis(300),
        auth_rejection_time_initial: Some(Duration::ZERO),
        keys: vec![key],
        preferred: Preferred {
            key: Preferred::DEFAULT
                .key
                .iter()
                .filter(|a| **a != RSA_SHA1)
                .cloned()
                .collect(),
            ..Preferred::DEFAULT
        },
        // The session's own idle allowance decides when a caller is gone;
        // this would cut a signed-in caller off at the guest limit.
        inactivity_timeout: None,
        keepalive_interval: (!keepalive.is_zero()).then_some(keepalive),
        nodelay: true,
        ..Default::default()
    }
}

/// The project doc declares the fingerprint callers are told to expect, and
/// the deployment passes it here. A key that does not match it would greet
/// every caller with a changed-host-key warning the doc says will not happen,
/// so the board serves no SSH at all rather than serve that key.
pub(super) fn matches_declared(key: &PrivateKey, declared: Option<&str>) -> Result<(), String> {
    let Some(declared) = declared.map(str::trim).filter(|d| !d.is_empty()) else {
        return Ok(());
    };
    let served = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    if served == declared {
        Ok(())
    } else {
        Err(format!(
            "loaded key is {served}, SSH_HOST_KEY_FINGERPRINT says {declared}"
        ))
    }
}

pub(super) async fn listen(
    addr: SocketAddr,
    permits: Arc<Semaphore>,
    per_address: Arc<super::limit::PerAddress>,
    idle: Duration,
    state: Arc<AppState>,
) {
    let Some(key) = host_key() else {
        return;
    };
    let declared = std::env::var("SSH_HOST_KEY_FINGERPRINT").ok();
    if let Err(e) = matches_declared(&key, declared.as_deref()) {
        tracing::error!(error = %e, "[bbs] ssh host key is not the declared one, ssh off");
        return;
    }
    let config = Arc::new(config(key));
    let listener = match TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(%addr, error = %e, "[bbs] ssh bind failed");
            return;
        }
    };
    tracing::info!(%addr, "[bbs] ssh listening");
    state.listeners.up("ssh");

    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(pair) => pair,
            Err(e) => {
                tracing::warn!(%addr, error = %e, "[bbs] ssh accept failed");
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
        };
        super::tune_socket(&stream);

        let Some(slot) = per_address.try_take(peer.ip()) else {
            tracing::debug!(%peer, "[bbs] rejecting ssh caller, address at its session cap");
            continue;
        };
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            tracing::debug!(%peer, "[bbs] rejecting ssh caller, board full");
            continue;
        };

        let config = config.clone();
        let state = state.clone();
        tokio::spawn(async move {
            let _held = (slot, permit);
            if let Err(e) = serve(stream, peer.ip(), config, idle, SHELL_WINDOW, state).await {
                tracing::debug!(%peer, error = ?e, "[bbs] ssh session ended");
            }
        });
    }
}

struct Shell {
    channel: ChannelId,
    size: watch::Receiver<(usize, usize)>,
    user_id: Option<String>,
    key: Option<String>,
    width: usize,
    height: usize,
    keys: mpsc::Receiver<Vec<u8>>,
}

async fn serve(
    stream: TcpStream,
    peer: IpAddr,
    config: Arc<russh::server::Config>,
    idle: Duration,
    shell_window: Duration,
    state: Arc<AppState>,
) -> Result<(), ReadError> {
    let deadline = tokio::time::Instant::now() + shell_window;
    let std = stream.into_std().map_err(ReadError::Io)?;
    let _socket = Socket(std.try_clone().map_err(ReadError::Io)?);
    let stream = TcpStream::from_std(std).map_err(ReadError::Io)?;
    let (shell_tx, shell_rx) = oneshot::channel();
    let handler = Caller {
        state: state.clone(),
        peer,
        owner: None,
        user_id: None,
        key: None,
        shell: Some(shell_tx),
        channel: None,
        pty: None,
        keys: None,
        size: None,
    };
    let Ok(running) = tokio::time::timeout_at(deadline, run_stream(config, stream, handler)).await
    else {
        return Ok(());
    };
    let mut running = running.map_err(|e| ReadError::Io(io::Error::other(e)))?;
    let handle = running.handle();

    let shell = tokio::select! {
        shell = tokio::time::timeout_at(deadline, shell_rx) => match shell {
            Ok(Ok(shell)) => shell,
            _ => {
                hang_up(&handle, running).await;
                return Ok(());
            }
        },
        _ = &mut running => return Ok(()),
    };

    // Whatever a terminal wrapper types into the channel as it opens is not
    // the caller pressing keys, and the human check would read it as strays.
    let mut keys = shell.keys;
    tokio::time::sleep(super::NEGOTIATION_WINDOW).await;
    while keys.try_recv().is_ok() {}

    let line = SshLine {
        handle: handle.clone(),
        channel: shell.channel,
        size: shell.size,
        keys,
        pending: VecDeque::new(),
        pending_eol: false,
        idle_timeout: idle,
    };
    let mut session = Session::new(line, Term::Ansi, shell.width, shell.height, state);
    if let Some(key) = shell.key {
        session.offer_key(key);
    }
    if let Some(user_id) = shell.user_id {
        session.sign_in_by_key(user_id).await;
    }
    let result = session.run().await;
    // A caller that stopped reading leaves russh's queue full, and a send into
    // it would wait for ever with the slot held.
    let _ = tokio::time::timeout(HANG_UP_WINDOW, session.close()).await;
    hang_up(&handle, running).await;
    result
}

/// russh's connection task waits on the client to close after a disconnect,
/// for ever with no inactivity timeout, so the socket is shut under it when
/// `serve` ends however it ends.
struct Socket(std::net::TcpStream);

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

async fn hang_up(handle: &Handle, running: RunningSession<Caller>) {
    let _ = tokio::time::timeout(HANG_UP_WINDOW, async {
        let _ = handle
            .disconnect(
                russh::Disconnect::ByApplication,
                String::new(),
                String::new(),
            )
            .await;
        let _ = running.await;
    })
    .await;
}

/// russh's per-connection callbacks. It owns nothing of the visit itself:
/// once a shell is asked for, the keystroke queue is handed to `serve`, which
/// runs the session where the slot permit lives.
struct Caller {
    state: Arc<AppState>,
    peer: IpAddr,
    /// The account the login name belongs to and the keys it has remembered,
    /// looked up once per connection however many keys the client tries.
    owner: Option<Option<(String, Vec<String>)>>,
    user_id: Option<String>,
    /// The first key the client proved it holds, offered for remembering
    /// once the caller signs in another way.
    key: Option<String>,
    shell: Option<oneshot::Sender<Shell>>,
    channel: Option<ChannelId>,
    pty: Option<(usize, usize)>,
    keys: Option<mpsc::Sender<Vec<u8>>>,
    size: Option<watch::Sender<(usize, usize)>>,
}

impl Caller {
    fn start(&mut self, channel: ChannelId, session: &mut SshSession) -> Result<(), russh::Error> {
        let Some(shell) = self.shell.take().filter(|_| self.channel == Some(channel)) else {
            return session.channel_failure(channel);
        };
        let (width, height) = self
            .pty
            .filter(|&(w, h)| w > 0 && h > 0)
            .unwrap_or((DEFAULT_WIDTH, DEFAULT_HEIGHT));
        let (tx, rx) = mpsc::channel(KEY_QUEUE);
        self.keys = Some(tx);
        let (size_tx, size_rx) = watch::channel((width, height));
        self.size = Some(size_tx);
        session.channel_success(channel)?;
        let _ = shell.send(Shell {
            channel,
            user_id: self.user_id.take(),
            key: self.key.take(),
            size: size_rx,
            width,
            height,
            keys: rx,
        });
        Ok(())
    }

    async fn owner(&mut self, login: &str) -> Option<&(String, Vec<String>)> {
        if self.owner.is_none() {
            let peer = self.peer.to_canonical().to_string();
            let found = if LOOKUPS.throttled(self.state.kv.as_deref(), &peer).await {
                None
            } else {
                lookup_owner(&self.state, login).await
            };
            self.owner = Some(found);
        }
        self.owner.as_ref().and_then(Option::as_ref)
    }
}

/// Each lookup is two service-role reads made before the caller has proved
/// anything; past this many a minute an address is simply a guest.
static LOOKUPS: LazyLock<Limiter> = LazyLock::new(|| Limiter::new("ssh_lookup", 60, 20));

async fn lookup_owner(state: &AppState, login: &str) -> Option<(String, Vec<String>)> {
    let profiles = state.profiles.as_ref()?;
    let user_id = match profiles.get_id_by_username(login).await {
        Ok(found) => found?,
        Err(e) => {
            tracing::warn!(error = %e, "[bbs] ssh login name lookup failed");
            return None;
        }
    };
    match profiles.ssh_keys(&user_id).await {
        Ok(keys) => Some((user_id, keys)),
        Err(e) => {
            tracing::warn!(error = %e, "[bbs] ssh key lookup failed");
            None
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision<'a> {
    SignIn(&'a str),
    Reject,
    Guest,
}

/// A login name whose account has saved keys is never let in as a guest.
fn decide<'a>(owner: Option<&'a (String, Vec<String>)>, fingerprint: &str) -> Decision<'a> {
    match owner {
        Some((user_id, keys)) if keys.iter().any(|k| k == fingerprint) => Decision::SignIn(user_id),
        Some((_, keys)) if !keys.is_empty() => Decision::Reject,
        _ => Decision::Guest,
    }
}

impl Handler for Caller {
    type Error = russh::Error;

    async fn auth_publickey_offered(
        &mut self,
        _login: &str,
        offer: PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        if *offer.algorithm == RSA_SHA1 {
            return Ok(Auth::reject());
        }
        Ok(Auth::Accept)
    }

    async fn auth_publickey(
        &mut self,
        login: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let fingerprint = key.public_key.fingerprint(HashAlg::Sha256).to_string();
        let owner = self.owner(login).await.cloned();
        let decision = decide(owner.as_ref(), &fingerprint);
        if let Decision::SignIn(user_id) = decision {
            self.user_id = Some(user_id.to_owned());
            return Ok(Auth::Accept);
        }
        self.key.get_or_insert(fingerprint);
        match decision {
            Decision::Reject => Ok(Auth::reject()),
            _ => Ok(Auth::Accept),
        }
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _login: &str,
        _submethods: &str,
        _response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: russh::server::ChannelOpenHandle,
        _session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        if self.channel.is_some() {
            reply
                .reject(ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        }
        self.channel = Some(channel.id());
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        if self.channel != Some(channel) {
            return session.channel_failure(channel);
        }
        self.pty = Some((col_width as usize, row_height as usize));
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        self.start(channel, session)
    }

    /// Terminal wrappers such as Warp's ask to run a bootstrap command rather
    /// than a shell. There is nothing here to run it in, so any command opens
    /// the board, which is what the caller came for.
    async fn exec_request(
        &mut self,
        channel: ChannelId,
        _command: &[u8],
        session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        self.start(channel, session)
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        _name: &str,
        session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        session.channel_failure(channel)
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        _session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        if self.channel != Some(channel) {
            return Ok(());
        }
        // Never wait on the session here: it may itself be waiting on this
        // connection to carry its output, and a paste that outruns the queue
        // is better dropped than deadlocked.
        if let Some(keys) = &self.keys
            && let Err(mpsc::error::TrySendError::Closed(_)) = keys.try_send(data.to_vec())
        {
            self.keys = None;
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        if self.channel == Some(channel)
            && col_width > 0
            && row_height > 0
            && let Some(size) = &self.size
        {
            let _ = size.send((col_width as usize, row_height as usize));
        }
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        _session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        if self.channel == Some(channel) {
            self.keys = None;
        }
        Ok(())
    }

    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut SshSession,
    ) -> Result<(), Self::Error> {
        if self.channel == Some(channel) {
            self.keys = None;
        }
        Ok(())
    }
}

/// One SSH session channel, seen as keys in and bytes out. The client's pty
/// does no line discipline of its own here, so Enter arrives as a bare `\r`,
/// but a pasted or piped `\r\n` still has to count once.
pub struct SshLine {
    handle: Handle,
    channel: ChannelId,
    size: watch::Receiver<(usize, usize)>,
    keys: mpsc::Receiver<Vec<u8>>,
    pending: VecDeque<u8>,
    pending_eol: bool,
    idle_timeout: Duration,
}

impl Line for SshLine {
    async fn read_key(&mut self) -> Result<u8, ReadError> {
        loop {
            let Some(b) = self.pending.pop_front() else {
                match tokio::time::timeout(self.idle_timeout, self.keys.recv()).await {
                    Err(_) => return Err(ReadError::Timeout),
                    Ok(None) => return Err(ReadError::Closed),
                    Ok(Some(chunk)) => self.pending.extend(chunk),
                }
                continue;
            };
            let after_cr = std::mem::take(&mut self.pending_eol);
            match b {
                CR => {
                    self.pending_eol = true;
                    return Ok(CR);
                }
                LF | 0 if after_cr => continue,
                LF => return Ok(CR),
                0 => continue,
                _ => return Ok(b),
            }
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let send = self.handle.data(self.channel, bytes.to_vec());
        match tokio::time::timeout(super::telnet::WRITE_TIMEOUT, send).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(io::ErrorKind::BrokenPipe.into()),
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        }
    }

    fn drain_buffered_eol(&mut self) {
        while matches!(self.pending.front(), Some(&(CR | LF | 0))) {
            self.pending.pop_front();
        }
        self.pending_eol = false;
    }

    fn encrypted(&self) -> bool {
        true
    }

    fn resized(&mut self) -> Option<(usize, usize)> {
        if !self.size.has_changed().unwrap_or(false) {
            return None;
        }
        Some(*self.size.borrow_and_update())
    }

    fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    fn set_idle_timeout(&mut self, idle_timeout: Duration) {
        self.idle_timeout = idle_timeout;
    }

    async fn shutdown(&mut self) {
        let _ = self.handle.exit_status_request(self.channel, 0).await;
        let _ = self.handle.eof(self.channel).await;
        let _ = self.handle.close(self.channel).await;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    const WINDOW: Duration = Duration::from_millis(300);

    async fn serve_one() -> (TcpStream, tokio::task::JoinHandle<Result<(), ReadError>>) {
        serve_within(WINDOW).await
    }

    async fn serve_within(
        window: Duration,
    ) -> (TcpStream, tokio::task::JoinHandle<Result<(), ReadError>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let config = Arc::new(config(key));
        let server = tokio::spawn(async move {
            let (stream, peer) = listener.accept().await.unwrap();
            let state = Arc::new(AppState::default());
            serve(
                stream,
                peer.ip(),
                config,
                Duration::from_secs(60),
                window,
                state,
            )
            .await
        });
        (TcpStream::connect(addr).await.unwrap(), server)
    }

    /// Reads until the server closes, and how long that took.
    async fn closed_after(client: &mut TcpStream) -> Duration {
        let start = Instant::now();
        let mut sink = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), client.read_to_end(&mut sink))
            .await
            .expect("the server never closed the socket")
            .ok();
        start.elapsed()
    }

    #[test]
    fn a_key_signs_in_only_as_the_account_that_saved_it() {
        let owner = |keys: &[&str]| {
            (
                "user-1".to_owned(),
                keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>(),
            )
        };
        let saved = owner(&["SHA256:mine", "SHA256:laptop"]);
        let keyless = owner(&[]);

        for (case, owner, fingerprint, want) in [
            (
                "saved key",
                Some(&saved),
                "SHA256:laptop",
                Decision::SignIn("user-1"),
            ),
            ("other key", Some(&saved), "SHA256:theirs", Decision::Reject),
            (
                "no keys saved",
                Some(&keyless),
                "SHA256:mine",
                Decision::Guest,
            ),
            (
                "no account or throttled",
                None,
                "SHA256:mine",
                Decision::Guest,
            ),
        ] {
            assert_eq!(decide(owner, fingerprint), want, "{case}");
        }
    }

    struct AnyHost;

    impl russh::client::Handler for AnyHost {
        type Error = russh::Error;

        async fn check_server_key(
            &mut self,
            _key: &russh::keys::PublicKeyOrCertificate,
        ) -> Result<bool, Self::Error> {
            Ok(true)
        }
    }

    async fn key_gets_in(key: Arc<PrivateKey>, hash: Option<HashAlg>) -> bool {
        let (stream, _server) = serve_within(Duration::from_secs(30)).await;
        let mut client = russh::client::connect_stream(Arc::default(), stream, AnyHost)
            .await
            .unwrap();
        client
            .authenticate_publickey("caller", russh::keys::PrivateKeyWithHashAlg::new(key, hash))
            .await
            .unwrap()
            .success()
    }

    #[tokio::test]
    async fn an_rsa_key_gets_in_unless_it_signs_with_sha1() {
        let pair =
            russh::keys::ssh_key::private::RsaKeypair::random(&mut rand::rng(), 2048).unwrap();
        let rsa = Arc::new(PrivateKey::from(pair));
        for (hash, want) in [
            (Some(HashAlg::Sha512), true),
            (Some(HashAlg::Sha256), true),
            (None, false),
        ] {
            assert_eq!(key_gets_in(rsa.clone(), hash).await, want, "{hash:?}");
        }
    }

    #[tokio::test]
    async fn a_caller_that_never_sends_its_banner_is_dropped_at_the_window() {
        let (mut client, server) = serve_one().await;
        let waited = closed_after(&mut client).await;
        assert!(waited >= WINDOW / 2, "closed before the window: {waited:?}");
        tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .expect("serve outlived the window")
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn a_caller_that_stalls_after_its_banner_loses_the_socket_too() {
        let (mut client, server) = serve_one().await;
        client.write_all(b"SSH-2.0-stall\r\n").await.unwrap();
        let waited = closed_after(&mut client).await;
        assert!(
            waited < WINDOW + HANG_UP_WINDOW + Duration::from_secs(1),
            "the socket outlived serve: {waited:?}"
        );
        server.await.unwrap().unwrap();
    }
}
