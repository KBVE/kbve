use std::collections::VecDeque;
use std::io;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::line::Line;
pub use super::line::ReadError;

pub const IAC: u8 = 255;
pub const DONT: u8 = 254;
pub const DO: u8 = 253;
pub const WONT: u8 = 252;
pub const WILL: u8 = 251;
pub const SB: u8 = 250;
pub const SE: u8 = 240;
pub const NOP: u8 = 241;

pub const OPT_BINARY: u8 = 0;
pub const OPT_ECHO: u8 = 1;
pub const OPT_SGA: u8 = 3;
pub const OPT_TTYPE: u8 = 24;
pub const OPT_NAWS: u8 = 31;

const TTYPE_IS: u8 = 0;
const TTYPE_SEND: u8 = 1;

const CR: u8 = 0x0D;
const LF: u8 = 0x0A;

const READ_CHUNK: usize = 512;
/// A peer that stops reading would otherwise hold its session, and a slot, forever.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_SUBNEG: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Data,
    Iac,
    Will,
    Wont,
    Do,
    Dont,
    Sb,
    SbIac,
}

/// Telnet-aware framing over a raw TCP socket, with NAWS and TTYPE captured out of band.
pub struct TelnetConn {
    stream: TcpStream,
    state: State,
    subneg: Vec<u8>,
    pending: VecDeque<u8>,
    /// Negotiation replies, queued so a cancelled read never drops the rest of a chunk.
    replies: Vec<u8>,
    will_sent: [bool; 256],
    do_sent: [bool; 256],
    pub width: u16,
    pub height: u16,
    pub term_type: Option<String>,
    /// Whether the client ever told us its window size. Without this a caller
    /// who never sends NAWS is indistinguishable from one reporting the 40x25
    /// fallback, and an ANSI terminal ends up laid out for a C64.
    pub naws_seen: bool,
    naws_changed: bool,
    idle_timeout: Duration,
    keepalive: Duration,
    /// Set once the caller sends an `IAC` of their own. Raw `nc` users never
    /// do, and painting `FF F1` into their scrollback every minute would be
    /// worse than the dropped link the heartbeat is there to prevent.
    peer_telnet: bool,
    pending_eol: bool,
}

impl TelnetConn {
    pub fn new(stream: TcpStream, idle_timeout: Duration) -> Self {
        Self {
            stream,
            state: State::Data,
            subneg: Vec::new(),
            pending: VecDeque::new(),
            replies: Vec::new(),
            will_sent: [false; 256],
            do_sent: [false; 256],
            width: 40,
            height: 25,
            term_type: None,
            naws_seen: false,
            naws_changed: false,
            idle_timeout,
            keepalive: super::keepalive(),
            peer_telnet: false,
            pending_eol: false,
        }
    }

    /// How long a silent caller is given before the line drops.
    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    /// Re-set the idle allowance mid-call. A caller who signs in earns a
    /// longer leash than an anonymous one holding a session slot.
    pub fn set_idle_timeout(&mut self, idle_timeout: Duration) {
        self.idle_timeout = idle_timeout;
    }

    /// Shorten the heartbeat so a test need not sit through a real minute.
    #[cfg(test)]
    pub fn set_keepalive(&mut self, keepalive: Duration) {
        self.keepalive = keepalive;
    }

    /// `IAC NOP` — a byte pair every telnet client discards. It costs nothing
    /// to read but keeps NAT and load-balancer flow tables from reaping a
    /// connection whose caller is reading rather than typing, and it is what
    /// turns a peer that vanished into a write error we can act on.
    async fn heartbeat(&mut self) -> Result<(), ReadError> {
        if !self.peer_telnet {
            return Ok(());
        }
        self.replies.extend_from_slice(&[IAC, NOP]);
        self.flush_replies().await?;
        Ok(())
    }

    /// Offer server-side echo plus suppress-go-ahead and ask for window size and terminal type.
    pub async fn negotiate(&mut self) -> io::Result<()> {
        for opt in [OPT_ECHO, OPT_SGA] {
            self.send_will(opt);
        }
        for opt in [OPT_NAWS, OPT_TTYPE, OPT_SGA] {
            self.send_do(opt);
        }
        self.flush_replies().await
    }

    async fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        let write = async {
            self.stream.write_all(bytes).await?;
            self.stream.flush().await
        };
        tokio::time::timeout(WRITE_TIMEOUT, write)
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }

    /// Cancel-safe: only bytes the socket accepted leave the queue.
    async fn flush_replies(&mut self) -> io::Result<()> {
        let write = async {
            while !self.replies.is_empty() {
                let n = self.stream.write(&self.replies).await?;
                if n == 0 {
                    return Err(io::ErrorKind::WriteZero.into());
                }
                self.replies.drain(..n);
            }
            self.stream.flush().await
        };
        tokio::time::timeout(WRITE_TIMEOUT, write)
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }

    fn send_cmd(&mut self, verb: u8, opt: u8) {
        self.replies.extend_from_slice(&[IAC, verb, opt]);
    }

    fn send_will(&mut self, opt: u8) {
        if !self.will_sent[opt as usize] {
            self.will_sent[opt as usize] = true;
            self.send_cmd(WILL, opt);
        }
    }

    fn send_do(&mut self, opt: u8) {
        if !self.do_sent[opt as usize] {
            self.do_sent[opt as usize] = true;
            self.send_cmd(DO, opt);
        }
    }

    /// Write bytes verbatim, doubling `0xFF` so PETSCII pi never reads as an IAC.
    pub async fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.flush_replies().await?;
        let mut escaped = Vec::with_capacity(bytes.len());
        for &b in bytes {
            escaped.push(b);
            if b == IAC {
                escaped.push(IAC);
            }
        }
        self.put(&escaped).await
    }

    /// Absorb the client's negotiation replies for a short window, discarding any early keystrokes.
    pub async fn drain_negotiation(&mut self, window: Duration) {
        let deadline = Instant::now() + window;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let mut buf = [0u8; READ_CHUNK];
            match tokio::time::timeout(remaining, self.stream.read(&mut buf)).await {
                Ok(Ok(0)) | Err(_) => break,
                Ok(Ok(n)) => {
                    self.consume(&buf[..n]);
                    if self.flush_replies().await.is_err() {
                        break;
                    }
                }
                Ok(Err(_)) => break,
            }
        }
        self.pending.clear();
    }

    pub async fn read_byte(&mut self) -> Result<u8, ReadError> {
        loop {
            if let Some(b) = self.pending.pop_front() {
                return Ok(b);
            }
            self.fill().await?;
        }
    }

    /// Wait for inbound bytes, heartbeating through the silence. The idle
    /// allowance is spent across the whole wait rather than reset by each
    /// nudge, so a signed-in caller still times out on schedule — the
    /// heartbeat keeps the socket from dying early, it does not make the
    /// session immortal.
    async fn fill(&mut self) -> Result<(), ReadError> {
        let mut waited = Duration::ZERO;
        loop {
            let remaining = self.idle_timeout.saturating_sub(waited);
            if remaining.is_zero() {
                return Err(ReadError::Timeout);
            }
            let slice = if self.keepalive.is_zero() {
                remaining
            } else {
                self.keepalive.min(remaining)
            };
            let mut buf = [0u8; READ_CHUNK];
            match tokio::time::timeout(slice, self.stream.read(&mut buf)).await {
                Err(_) => {
                    waited += slice;
                    self.heartbeat().await?;
                }
                Ok(Ok(0)) => return Err(ReadError::Closed),
                Ok(Ok(n)) => {
                    self.consume(&buf[..n]);
                    self.flush_replies().await?;
                    return Ok(());
                }
                Ok(Err(e)) => return Err(ReadError::Io(e)),
            }
        }
    }

    fn consume(&mut self, chunk: &[u8]) {
        for &b in chunk {
            match self.state {
                State::Data => match b {
                    IAC => {
                        self.peer_telnet = true;
                        self.state = State::Iac;
                    }
                    _ => self.pending.push_back(b),
                },
                State::Iac => match b {
                    IAC => {
                        self.pending.push_back(IAC);
                        self.state = State::Data;
                    }
                    WILL => self.state = State::Will,
                    WONT => self.state = State::Wont,
                    DO => self.state = State::Do,
                    DONT => self.state = State::Dont,
                    SB => {
                        self.subneg.clear();
                        self.state = State::Sb;
                    }
                    _ => self.state = State::Data,
                },
                State::Will => {
                    self.on_will(b);
                    self.state = State::Data;
                }
                State::Wont => {
                    self.do_sent[b as usize] = false;
                    self.state = State::Data;
                }
                State::Do => {
                    self.on_do(b);
                    self.state = State::Data;
                }
                State::Dont => {
                    self.will_sent[b as usize] = false;
                    self.state = State::Data;
                }
                State::Sb => {
                    if b == IAC {
                        self.state = State::SbIac;
                    } else if self.subneg.len() < MAX_SUBNEG {
                        self.subneg.push(b);
                    }
                }
                State::SbIac => {
                    if b == SE {
                        let payload = std::mem::take(&mut self.subneg);
                        self.on_subneg(&payload);
                        self.state = State::Data;
                    } else {
                        if b == IAC && self.subneg.len() < MAX_SUBNEG {
                            self.subneg.push(IAC);
                        }
                        self.state = State::Sb;
                    }
                }
            }
        }
    }

    fn on_will(&mut self, opt: u8) {
        match opt {
            OPT_NAWS | OPT_SGA | OPT_BINARY => self.send_do(opt),
            OPT_TTYPE => {
                self.send_do(opt);
                self.replies
                    .extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE]);
            }
            _ => self.send_cmd(DONT, opt),
        }
    }

    fn on_do(&mut self, opt: u8) {
        match opt {
            OPT_ECHO | OPT_SGA | OPT_BINARY => self.send_will(opt),
            _ => self.send_cmd(WONT, opt),
        }
    }

    fn on_subneg(&mut self, payload: &[u8]) {
        match payload.first().copied() {
            Some(OPT_NAWS) if payload.len() >= 5 => {
                let w = u16::from_be_bytes([payload[1], payload[2]]);
                let h = u16::from_be_bytes([payload[3], payload[4]]);
                if w > 0 {
                    self.width = w;
                    self.naws_seen = true;
                }
                if h > 0 {
                    self.height = h;
                }
                self.naws_changed = true;
            }
            Some(OPT_TTYPE) if payload.len() >= 2 && payload[1] == TTYPE_IS => {
                let name: String = payload[2..]
                    .iter()
                    .filter(|b| b.is_ascii_graphic() || **b == b' ')
                    .map(|b| *b as char)
                    .collect();
                if !name.is_empty() {
                    self.term_type = Some(name.trim().to_ascii_uppercase());
                }
            }
            _ => {}
        }
    }

    /// Read one keypress, normalising every end-of-line spelling to a single
    /// `\r`. Clients variously send `CR LF`, `CR NUL` or a bare `LF`; the pair
    /// forms collapse to one `\r` via `pending_eol`, and a lone `LF` reports as
    /// `\r` rather than vanishing, so Enter is a usable key and not just a
    /// menu no-op.
    pub async fn read_key(&mut self) -> Result<u8, ReadError> {
        loop {
            let b = self.read_byte().await?;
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

    /// Drop an end-of-line already sitting in the buffer from the same burst.
    ///
    /// A line-mode client sends `l\r\n` as one segment, so a screen that takes
    /// a single command key leaves the Enter behind for whatever is drawn next
    /// — where "press any key" reads it as a keypress and backs straight out.
    /// Only buffered bytes are touched, never the socket, so a later Enter the
    /// caller genuinely typed still arrives.
    pub fn drain_buffered_eol(&mut self) {
        while matches!(self.pending.front(), Some(&(CR | LF | 0))) {
            self.pending.pop_front();
        }
        self.pending_eol = false;
    }

    pub async fn shutdown(&mut self) {
        let _ = self.stream.shutdown().await;
    }
}

impl Line for TelnetConn {
    async fn read_key(&mut self) -> Result<u8, ReadError> {
        TelnetConn::read_key(self).await
    }

    async fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        TelnetConn::write(self, bytes).await
    }

    fn drain_buffered_eol(&mut self) {
        TelnetConn::drain_buffered_eol(self)
    }

    fn encrypted(&self) -> bool {
        false
    }

    fn resized(&mut self) -> Option<(usize, usize)> {
        std::mem::take(&mut self.naws_changed)
            .then_some((self.width as usize, self.height as usize))
    }

    fn idle_timeout(&self) -> Duration {
        TelnetConn::idle_timeout(self)
    }

    fn set_idle_timeout(&mut self, idle_timeout: Duration) {
        TelnetConn::set_idle_timeout(self, idle_timeout)
    }

    async fn shutdown(&mut self) {
        TelnetConn::shutdown(self).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test(start_paused = true)]
    async fn a_peer_that_stops_reading_times_the_write_out() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _peer = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let mut conn = TelnetConn::new(stream, Duration::from_secs(600));
        let chunk = vec![b'x'; 1 << 20];
        let err = loop {
            if let Err(e) = conn.write(&chunk).await {
                break e;
            }
        };
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[tokio::test]
    async fn a_chunk_is_consumed_whole_with_replies_queued() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _peer = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let mut conn = TelnetConn::new(stream, Duration::from_secs(600));
        conn.consume(&[IAC, DO, OPT_SGA, b'a', b'b', b'c']);
        assert_eq!(conn.pending, b"abc");
        assert_eq!(conn.replies, [IAC, WILL, OPT_SGA]);
    }
}
