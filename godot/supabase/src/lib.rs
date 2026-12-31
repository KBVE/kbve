//! KBVE sign-in for a Godot app. An app's own GDExtension links this crate.

mod kept;
mod loopback;
mod node;

pub use node::KbveAuth;

pub const KBVE_URL: &str = "https://supabase.kbve.com";

/// Public by design: it names the project and authorizes nothing.
pub const KBVE_ANON_KEY: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg";
