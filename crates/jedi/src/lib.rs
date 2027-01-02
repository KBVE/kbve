#![allow(clippy::doc_overindented_list_items)]

pub mod auth;
pub mod builder;
#[cfg(feature = "aws")]
pub mod cloud;
pub mod entity;
#[cfg(feature = "observ")]
pub mod observ;
pub mod proto;
pub mod rcon;
pub mod state;
pub mod supabase;
pub mod transport;
pub mod webhook;
pub mod wrapper;

pub use auth::{
    api_key, client_ip, jwks, jwt_cache, key_auth, key_limits, machine_access, request,
};
pub use builder::*;
pub use entity::*;
pub use state::*;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExamples;
