//! Whom the costs port answers: whoever holds this run's token, so no web
//! page open on the same machine.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

const TOKEN: &str = "X-Rentearth-Token";
/// Bytes a request's head may take, and how long it may be in coming: one
/// thread serves them all.
const HEAD: usize = 8 * 1024;
const PATIENCE: Duration = Duration::from_secs(2);

/// The routes that change nothing. Any other must be a POST.
const READS: [&str; 5] = ["/", "/log", "/profile", "/hitches", "/state"];

/// A status, and why.
pub type Refusal = (&'static str, &'static str);

pub struct Door {
    port: u16,
    token: String,
}

impl Door {
    /// A new token, left at `path` for this user alone as the header line
    /// `curl -H @<path>` sends.
    pub fn open(port: u16, path: &Path) -> std::io::Result<Self> {
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|error| std::io::Error::other(error.to_string()))?;
        let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let _ = std::fs::remove_file(path);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(path)?
            .write_all(format!("{TOKEN}: {token}\n").as_bytes())?;
        Ok(Self { port, token })
    }

    /// The path asked for, if the request may ask for it.
    pub fn admit(&self, stream: &TcpStream) -> Result<String, Refusal> {
        self.judge(&head(stream)?)
    }

    fn judge(&self, head: &str) -> Result<String, Refusal> {
        const BAD: Refusal = ("400 Bad Request", "not a request");
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (Some(method), Some(path), Some("HTTP/1.1" | "HTTP/1.0"), None) =
            (first.next(), first.next(), first.next(), first.next())
        else {
            return Err(BAD);
        };
        if !path.starts_with('/') {
            return Err(BAD);
        }
        let headers: Vec<(&str, &str)> = lines
            .map(|line| line.split_once(':').map(|(name, v)| (name, v.trim())))
            .collect::<Option<_>>()
            .ok_or(BAD)?;
        let all = |wanted: &str| -> Vec<&str> {
            headers
                .iter()
                .filter(|(name, _)| name.trim().eq_ignore_ascii_case(wanted))
                .map(|(_, value)| *value)
                .collect()
        };
        let own = ["127.0.0.1", "localhost"].map(|name| format!("{name}:{}", self.port));
        if !matches!(all("Host")[..], [host] if own.iter().any(|own| own == host)) {
            return Err(("403 Forbidden", "not this port's own name"));
        }
        if !all("Origin").is_empty() {
            return Err(("403 Forbidden", "not for a web page"));
        }
        if !matches!(all(TOKEN)[..], [token] if same(token, &self.token)) {
            return Err(("403 Forbidden", "not this run's token"));
        }
        let route = path.split_once('?').map_or(path, |(route, _)| route);
        let wanted = if READS.contains(&route) {
            "GET"
        } else {
            "POST"
        };
        if method != wanted {
            return Err(("405 Method Not Allowed", "GET to read, POST to change"));
        }
        Ok(path.to_owned())
    }

    #[cfg(test)]
    pub fn token(&self) -> &str {
        &self.token
    }
}

/// Compared whole, so the time taken says nothing of where they part.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// A request's line and headers, less the blank line that ends them.
fn head(mut stream: &TcpStream) -> Result<String, Refusal> {
    const LATE: Refusal = ("408 Request Timeout", "the request did not come whole");
    let end = Instant::now() + PATIENCE;
    let mut head = Vec::new();
    let mut some = [0; 1024];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return Err(LATE);
        }
        match stream.read(&mut some) {
            Ok(0) | Err(_) => return Err(LATE),
            Ok(n) => head.extend_from_slice(&some[..n]),
        }
        if let Some(at) = head.windows(4).position(|four| four == b"\r\n\r\n") {
            head.truncate(at);
            return String::from_utf8(head).map_err(|_| ("400 Bad Request", "not a request"));
        }
        if head.len() > HEAD {
            return Err(("431 Request Header Fields Too Large", "too long a request"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door() -> Door {
        Door {
            port: 7890,
            token: "0123abcd".into(),
        }
    }

    /// The status `GET /` with these headers is refused with, if it is.
    fn refused(headers: &[&str]) -> Option<&'static str> {
        let head = [&["GET / HTTP/1.1"], headers].concat().join("\r\n");
        door().judge(&head).err().map(|(status, _)| status)
    }

    const KEY: &str = "X-Rentearth-Token: 0123abcd";

    #[test]
    fn the_token_under_the_ports_own_name_is_let_in() {
        assert_eq!(refused(&["Host: 127.0.0.1:7890", KEY]), None);
        assert_eq!(refused(&["host: localhost:7890", KEY]), None);
    }

    #[test]
    fn a_host_not_the_ports_own_is_refused() {
        for host in [
            "Host: evil.example:7890",
            "Host: evil.example",
            "Host: 127.0.0.1",
            "Host: localhost",
            "Host: 127.0.0.1:7891",
            "Host: 127.0.0.1:7890.evil.example",
            "Host: localhost.evil.example:7890",
            "Host: 0.0.0.0:7890",
            "Host: [::1]:7890",
            "Host: ",
            "X-Host: 127.0.0.1:7890",
        ] {
            assert_eq!(refused(&[host, KEY]), Some("403 Forbidden"), "{host}");
        }
        let twice = ["Host: 127.0.0.1:7890", "Host: evil.example", KEY];
        assert_eq!(refused(&twice), Some("403 Forbidden"));
    }

    #[test]
    fn a_missing_or_wrong_token_is_refused() {
        let host = "Host: 127.0.0.1:7890";
        assert_eq!(refused(&[host]), Some("403 Forbidden"));
        for key in ["", "0123abce", "0123abc", "0123abcd0", "0123ABCD"] {
            let key = format!("X-Rentearth-Token: {key}");
            assert_eq!(refused(&[host, &key]), Some("403 Forbidden"), "{key}");
        }
        assert_eq!(refused(&[host, KEY, KEY]), Some("403 Forbidden"));
    }

    #[test]
    fn any_origin_is_refused_even_with_the_token() {
        for origin in ["http://127.0.0.1:7890", "https://evil.example", "null", ""] {
            let origin = format!("Origin: {origin}");
            let said = refused(&["Host: 127.0.0.1:7890", &origin, KEY]);
            assert_eq!(said, Some("403 Forbidden"), "{origin}");
        }
    }

    #[test]
    fn a_change_is_a_post_and_a_reading_a_get() {
        let asked = |line: &str| {
            door()
                .judge(&format!("{line} HTTP/1.1\r\nHost: localhost:7890\r\n{KEY}"))
                .map_err(|(status, _)| status)
        };
        let not = Err("405 Method Not Allowed");
        assert_eq!(asked("POST /sweep"), Ok("/sweep".into()));
        assert_eq!(asked("GET /state?x=1"), Ok("/state?x=1".into()));
        for line in [
            "GET /sweep",
            "GET /shot?name=a",
            "HEAD /sweep",
            "OPTIONS /sweep",
            "OPTIONS /",
            "POST /state",
        ] {
            assert_eq!(asked(line), not, "{line}");
        }
        for line in ["GET http://127.0.0.1:7890/", "GET", "GET / HTTP/1.1 /x"] {
            assert_eq!(asked(line), Err("400 Bad Request"), "{line}");
        }
    }

    #[test]
    fn each_run_has_its_own_token_for_its_user_alone() {
        let path =
            std::env::temp_dir().join(format!("rentearth-door-{}.token", std::process::id()));
        std::fs::write(&path, "left by another").unwrap();
        let first = Door::open(1, &path).unwrap();
        let second = Door::open(1, &path).unwrap();
        assert_eq!(second.token.len(), 64);
        assert_ne!(first.token, second.token);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("X-Rentearth-Token: {}\n", second.token)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
