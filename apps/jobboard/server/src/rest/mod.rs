mod applications;
mod auth;
mod browse;
mod cancelled_contracts;
#[cfg(test)]
mod cancelled_contracts_tests;
mod gig_applications;
#[cfg(test)]
mod gig_applications_tests;
mod gigs;
mod profiles;
mod proxy;
#[cfg(test)]
mod route_tests;
mod seo;
mod site;
mod system;
mod talent;
mod verticals;

pub use cancelled_contracts::watch;

use crate::state::AppState;
use axum::Router;
use axum::routing::any;
use std::sync::Arc;

pub fn router(app: Arc<AppState>) -> Router {
    let api = Router::new()
        .merge(system::api_routes())
        .merge(auth::routes())
        .merge(verticals::routes())
        .merge(applications::routes())
        .merge(profiles::routes())
        .merge(gigs::routes())
        .merge(gig_applications::routes())
        .merge(talent::routes());

    Router::new()
        .merge(system::routes())
        .merge(seo::routes())
        .nest("/api", api)
        .route("/supabase/{*rest}", any(proxy::supabase))
        .route("/kbveapi/{*rest}", any(proxy::kbve_api))
        .with_state(app)
        .fallback(site::handler)
}
