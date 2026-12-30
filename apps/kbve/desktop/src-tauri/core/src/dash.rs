//! kbve.com's dashboard proxies and mail API, and two reads of the metrics service, requested
//! with the signed-in session's token. It goes to these two hosts only. kbve.com's public
//! feeds are read without it.
use reqwest::blocking::ClientBuilder;
use reqwest::{redirect::Policy, Method, Url};
use serde::Serialize;
use std::time::Duration;

const KBVE: &str = "kbve.com";
const METRICS: &str = "metrics.kbve.com";
/// What the Frontend health card reads; the metrics service's other routes stay out of reach.
const METRICS_READS: [&str; 2] = ["/api/v1/groups", "/api/v1/perf"];
/// The weekly files kbve.com serves to anyone, which the Security and Releases cards read.
const FEEDS: [&str; 2] = [
    "/data/dashboard/security.json",
    "/data/dashboard/releases.json",
];

#[derive(Debug)]
pub struct KbveResponse {
    pub status: u16,
    pub body: String,
}

/// What the page gets: the service's answer, or that no request went out for want of a usable token.
#[derive(Debug, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum KbveAnswer {
    Answered { status: u16, body: String },
    Waiting,
}

const PREFIXES: [&str; 2] = ["/dashboard/", "/mail/"];

/// Only these prefixes on kbve.com ever get the token.
pub fn checked_path(path: &str) -> Result<&str, String> {
    let bad = !PREFIXES.iter().any(|p| path.starts_with(p))
        || path.contains("..")
        || path.contains("//")
        || path.contains('\\')
        || path.contains('@');
    if bad {
        Err(format!("{path} is not a kbve.com path the app may call"))
    } else {
        Ok(path)
    }
}

/// `path` on `host` over https, refused when it parses to any other place.
fn url_on(host: &str, path: &str) -> Result<Url, String> {
    let exact = |u: &Url| {
        u.scheme() == "https"
            && u.host_str() == Some(host)
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
    };
    Url::parse(&format!("https://{host}{path}"))
        .ok()
        .filter(exact)
        .ok_or_else(|| format!("{path} is not a path on {host}"))
}

fn kbve_url(path: &str) -> Result<Url, String> {
    url_on(KBVE, checked_path(path)?)
}

pub fn metrics_url(path: &str) -> Result<Url, String> {
    url_on(METRICS, path).and_then(|url| {
        if METRICS_READS.contains(&url.path()) {
            Ok(url)
        } else {
            Err(format!("{path} is not a metrics read the app may make"))
        }
    })
}

pub fn feed_url(path: &str) -> Result<Url, String> {
    if FEEDS.contains(&path) {
        url_on(KBVE, path)
    } else {
        Err(format!("{path} is not a feed the app may read"))
    }
}

pub fn checked_method(method: &str) -> Result<Method, String> {
    match method.to_ascii_uppercase().as_str() {
        "GET" => Ok(Method::GET),
        "POST" => Ok(Method::POST),
        other => Err(format!("{other} is not allowed")),
    }
}

/// GETs one of [`METRICS_READS`] from metrics.kbve.com; blocks the calling thread.
pub fn read_metrics(path: &str, token: &str) -> Result<KbveResponse, String> {
    ask(
        client(15),
        Method::GET,
        metrics_url(path)?,
        None,
        None,
        Some(token),
    )
}

/// GETs one of [`FEEDS`] from kbve.com without a token; blocks the calling thread.
pub fn read_feed(path: &str) -> Result<KbveResponse, String> {
    ask(client(10), Method::GET, feed_url(path)?, None, None, None)
}

/// One request to kbve.com with the token; blocks the calling thread.
pub fn send(
    method: Method,
    path: &str,
    body: Option<String>,
    content_type: Option<String>,
    token: &str,
) -> Result<KbveResponse, String> {
    ask(
        client(10),
        method,
        kbve_url(path)?,
        body,
        content_type,
        Some(token),
    )
}

/// https only, and a redirect is handed back rather than followed: either could take the token elsewhere.
fn client(timeout_secs: u64) -> ClientBuilder {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(Policy::none())
        .https_only(true)
}

fn ask(
    client: ClientBuilder,
    method: Method,
    url: Url,
    body: Option<String>,
    content_type: Option<String>,
    token: Option<&str>,
) -> Result<KbveResponse, String> {
    let client = client.build().map_err(|e| e.to_string())?;
    let mut req = client.request(method, url);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    if let Some(ct) = content_type {
        req = req.header(reqwest::header::CONTENT_TYPE, ct);
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let body = resp.text().map_err(|e| e.to_string())?;
    Ok(KbveResponse { status, body })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{channel, Receiver};

    /// A local server that hands back what it was sent and answers each request with `answer`.
    fn server(answer: String) -> (Url, Receiver<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        (Url::parse(&url).unwrap(), rx)
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let (elsewhere, reached) = server("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".into());
        let (first, asked) = server(format!(
            "HTTP/1.1 302 Found\r\nlocation: {elsewhere}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        ));
        let plain = client(5).https_only(false);
        let answer = ask(plain, Method::GET, first, None, None, Some("secret")).unwrap();
        assert_eq!(answer.status, 302);
        assert!(asked.recv().unwrap().contains("Bearer secret"));
        assert!(reached.try_recv().is_err());
    }

    #[test]
    fn nothing_is_sent_without_https() {
        let (url, asked) = server("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".into());
        assert!(ask(client(5), Method::GET, url, None, None, Some("secret")).is_err());
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn the_token_goes_to_the_two_hosts_only() {
        assert_eq!(
            kbve_url("/mail/me").unwrap().as_str(),
            "https://kbve.com/mail/me"
        );
        assert_eq!(
            metrics_url("/api/v1/perf?since_hours=24").unwrap().as_str(),
            "https://metrics.kbve.com/api/v1/perf?since_hours=24"
        );
        for host in [KBVE, METRICS] {
            for bad in [
                ".evil.example/api/v1/perf",
                "@evil.example/api/v1/perf",
                ":pw@evil.example/api/v1/perf",
                ":8443/api/v1/perf",
                "evil.example/api/v1/perf",
            ] {
                assert!(url_on(host, bad).is_err(), "{host}{bad}");
            }
        }
    }

    #[test]
    fn only_the_cards_two_metrics_reads_are_allowed() {
        assert!(metrics_url("/api/v1/groups?since_hours=24&limit=200").is_ok());
        for bad in [
            "/api/v1/events",
            "/api/v1/product/recent",
            "/api/v1/perf/",
            "/api/v1/perf/../ingest/errors",
            "/api/v1/perf/%2e%2e/events",
            "/API/v1/perf",
            "//evil.example/api/v1/perf",
            "https://evil.example/api/v1/perf",
            "",
        ] {
            assert!(metrics_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_public_read_carries_no_token() {
        let (url, asked) = server("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".into());
        let plain = client(5).https_only(false);
        ask(plain, Method::GET, url, None, None, None).unwrap();
        assert!(!asked
            .recv()
            .unwrap()
            .to_lowercase()
            .contains("authorization"));
    }

    #[test]
    fn only_the_two_public_feeds_are_read() {
        assert_eq!(
            feed_url("/data/dashboard/security.json").unwrap().as_str(),
            "https://kbve.com/data/dashboard/security.json"
        );
        assert!(feed_url("/data/dashboard/releases.json").is_ok());
        for bad in [
            "/data/dashboard/kanban.json",
            "/data/dashboard/security.json?x=1",
            "/data/dashboard/../security.json",
            "/dashboard/argo/proxy/api/v1/applications",
            "//evil.example/data/dashboard/security.json",
            "https://evil.example/data/dashboard/security.json",
            "@evil.example/data/dashboard/security.json",
            "",
        ] {
            assert!(feed_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_dashboard_and_mail_paths_carry_the_token() {
        assert!(checked_path("/dashboard/argo/proxy/api/v1/applications").is_ok());
        assert!(checked_path("/mail/threads?limit=20").is_ok());
        for bad in [
            "/api/v1/me",
            "/mailbox",
            "/mail/../auth",
            "/dashboard/../auth",
            "//evil.example/dashboard/",
            "/dashboard//evil.example",
            "/dashboard/x@evil.example",
            "https://evil.example/dashboard/",
        ] {
            assert!(checked_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_reads_and_queries_are_allowed() {
        assert!(checked_method("get").is_ok());
        assert!(checked_method("POST").is_ok());
        assert!(checked_method("DELETE").is_err());
    }
}
