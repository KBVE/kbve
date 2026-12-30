//! Alone in its file: it needs the process's one subscriber and one throttle.

use std::io::Write;
use std::sync::{Arc, Mutex};

use jedi::jwks::{HS256_LOG, JwtVerifier};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use tracing_subscriber::EnvFilter;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_verified_hs256_token_is_named_once_in_a_service_that_does_not_list_it() {
    let sink = Sink::default();
    let out = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::new("some_service=info").add_directive(HS256_LOG.parse().unwrap()),
        )
        .with_ansi(false)
        .with_writer(move || out.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let secret = b"legacy-shared-secret";
    let sign = |key: &[u8]| {
        let claims = serde_json::json!({
            "sub": "subject-7",
            "email": "someone@example.com",
            "exp": jiff::Timestamp::now().as_second() + 3600,
        });
        let key = EncodingKey::from_secret(key).unwrap();
        encode(&Header::new(Algorithm::HS256), &claims, &key).unwrap()
    };
    let read = || String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    let verifier = JwtVerifier::new("http://unused", Some(secret), None, None);

    verifier
        .verify::<serde_json::Value>(&sign(b"someone-else"))
        .unwrap_err();
    assert_eq!(read(), "");

    let token = sign(secret);
    for _ in 0..3 {
        verifier.verify::<serde_json::Value>(&token).unwrap();
    }
    let log = read();
    assert_eq!(log.lines().count(), 1, "{log}");
    for shown in ["WARN", "alg=\"HS256\"", "service=hs256_visible"] {
        assert!(log.contains(shown), "{log}");
    }
    for hidden in [token.as_str(), "subject-7", "someone@example.com"] {
        assert!(!log.contains(hidden), "{log}");
    }
}
