use std::io;
use std::time::Duration;

#[derive(Debug)]
pub enum ReadError {
    Closed,
    Timeout,
    Io(#[allow(dead_code)] io::Error),
}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> Self {
        ReadError::Io(e)
    }
}

/// What a session needs from the wire beneath it. Telnet frames its own
/// option bytes out of the stream and SSH hands over channel data, but the
/// menus only ever see keys in and bytes out.
///
/// `read_key` sits inside `select!` arms, so an implementation must be cancel
/// safe: a key read off the wire is never lost to a dropped future.
pub trait Line: Send {
    fn read_key(&mut self) -> impl Future<Output = Result<u8, ReadError>> + Send;
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = io::Result<()>> + Send;
    fn drain_buffered_eol(&mut self);
    /// Whether what the caller types is safe from the network in between.
    fn encrypted(&self) -> bool;
    /// The caller's new window size, once per change since the last ask.
    fn resized(&mut self) -> Option<(usize, usize)>;
    fn idle_timeout(&self) -> Duration;
    fn set_idle_timeout(&mut self, idle_timeout: Duration);
    fn shutdown(&mut self) -> impl Future<Output = ()> + Send;
}
