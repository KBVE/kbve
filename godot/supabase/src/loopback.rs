//! Where a desktop browser returns to: one address on this machine, for one sign-in.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// GoTrue refuses a code older than this anyway.
const WAIT: Duration = Duration::from_secs(300);

pub struct Door {
    pub redirect_to: String,
    shut: Arc<AtomicBool>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.shut.store(true, Ordering::Relaxed);
    }
}

/// `answered` gets each callback address, for any program here can send one, and
/// `None` when the time is up. Dropping the door shuts it.
pub fn open(answered: impl Fn(Option<String>) + Send + 'static) -> std::io::Result<Door> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let redirect_to = format!(
        "http://127.0.0.1:{}/callback",
        listener.local_addr()?.port()
    );
    let shut = Arc::new(AtomicBool::new(false));
    let (seen, base) = (shut.clone(), redirect_to.clone());
    thread::spawn(move || {
        let end = Instant::now() + WAIT;
        while !seen.load(Ordering::Relaxed) {
            if let Ok((stream, _)) = listener.accept()
                && let Some(query) = serve(stream)
            {
                answered(Some(format!("{base}{query}")));
            }
            if Instant::now() > end {
                return answered(None);
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    Ok(Door { redirect_to, shut })
}

/// The query of a request for the callback; other requests, a favicon say, get a 404.
fn serve(mut stream: TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut line = String::new();
    BufReader::new((&stream).take(8192))
        .read_line(&mut line)
        .ok()?;
    let query = line
        .strip_prefix("GET /callback")
        .and_then(|l| l.split(' ').next())
        .filter(|q| q.starts_with('?'))
        .map(str::to_owned);
    let (status, words) = match query {
        Some(_) => (
            "200 OK",
            "Done. You can close this page and go back to the app.",
        ),
        None => ("404 Not Found", "Nothing here."),
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>KBVE</title><p style=\"font:20px system-ui;margin:3em\">{words}"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    query
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    fn get(port: &str, path: &str) -> String {
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn only_the_callback_is_an_answer() {
        let (tell, told) = channel();
        let door = open(move |url| tell.send(url).unwrap()).unwrap();
        let port = door
            .redirect_to
            .split(':')
            .nth(2)
            .unwrap()
            .split('/')
            .next()
            .unwrap();
        assert!(get(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(get(port, "/callback?error=forged").starts_with("HTTP/1.1 200"));
        assert!(
            told.recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap()
                .ends_with("error=forged")
        );
        assert!(get(port, "/callback?code=abc").starts_with("HTTP/1.1 200"));
        let url = told.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(url, format!("{}?code=abc", door.redirect_to));
    }
}
