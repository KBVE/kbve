//! Response middleware every axum service that serves a built site needs.

pub mod http;

pub use http::{cache_headers, security_headers};
