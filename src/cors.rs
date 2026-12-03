//! CORS for browser clients (F10). Hand-written rather than `tower-http`'s `CorsLayer`
//! (D18), so exact-origin matching (S11) and refusal logging stay in one place.

use axum::http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, HeaderValue, VARY,
};
use axum::response::Response;

use crate::config::Cors;

/// Add the headers every response to an allowed origin carries, errors included:
/// without them the browser hides the status and body, and the client sees only a
/// network error.
pub fn decorate(resp: &mut Response, origin: &HeaderValue, cors: &Cors) {
    let h = resp.headers_mut();
    h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
    h.append(VARY, HeaderValue::from_static("origin"));
    if !cors.expose_headers.is_empty() {
        let list = cors.expose_headers.join(", ");
        h.insert(
            ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_str(&list).expect("validated header names"),
        );
    }
}
