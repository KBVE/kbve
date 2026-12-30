//! Short paths to the policies discord.sh shares with KBVE, published on kbve.com.

use axum::{Router, response::Redirect, routing::get};

const KBVE_LEGAL: &str = "https://kbve.com/legal/";

/// A short path and the kbve.com policy it opens; an empty page is the index.
const PATHS: &[(&str, &str)] = &[
    ("/tos", "tos/"),
    ("/terms", "tos/"),
    ("/privacy", "privacy/"),
    ("/cookies", "privacy/"),
    ("/eula", "eula/"),
    ("/disclaimer", "disclaimer/"),
    ("/legal", ""),
];

pub fn target(page: &str) -> String {
    format!("{KBVE_LEGAL}{page}")
}

pub fn router() -> Router {
    PATHS.iter().fold(Router::new(), |router, &(path, page)| {
        let to = target(page);
        let again = to.clone();
        router
            .route(path, get(move || async move { Redirect::permanent(&to) }))
            .route(
                &format!("{path}/"),
                get(move || async move { Redirect::permanent(&again) }),
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_short_path_opens_a_kbve_policy() {
        for (path, page) in PATHS {
            assert!(path.starts_with('/') && !path.ends_with('/'), "{path}");
            assert!(target(page).starts_with("https://kbve.com/legal/"));
            assert!(target(page).ends_with('/'));
        }
    }
}
