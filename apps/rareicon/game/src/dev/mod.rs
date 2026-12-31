//! Dev tools. Each is off unless asked for and must cost a shipped build nothing.

pub mod chart;
pub mod frames;
pub mod lab;
pub mod lift;
pub mod menu;
pub mod panel;
pub mod passes;
pub mod pipelines;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub mod playthrough;
pub mod reload;
pub mod ride;
#[cfg(feature = "dev")]
pub mod rows;
pub mod shot;
pub mod soak;
pub mod spend;

/// What the run was asked for: an environment variable natively, a meta tag on
/// the page in a browser.
///
/// A tab has no environment, so every dev tool here was native-only until this
/// existed -- and the browser is where the frames are hardest to hold, which
/// made the measuring tools absent from exactly the build that needed them.
/// The page names them the way it already names the server: see `play.astro`.
pub fn asked(name: &str) -> Option<String> {
    static SAID: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<String, Option<String>>>,
    > = std::sync::LazyLock::new(Default::default);
    let mut said = SAID
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(answer) = said.get(name) {
        return answer.clone();
    }
    let answer = read(name);
    said.insert(name.to_owned(), answer.clone());
    answer
}

#[cfg(target_arch = "wasm32")]
fn read(name: &str) -> Option<String> {
    crate::page::meta(&format!("rareicon:{name}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read(name: &str) -> Option<String> {
    std::env::var(format!("RAREICON_{}", name.to_uppercase())).ok()
}
