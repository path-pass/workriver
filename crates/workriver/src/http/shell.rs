//! The page's static shell (page.md 21.2 rule 2; 21.4): the web build, embedded, with its own
//! entry `next.html` served at `/` and at every path that is not a file of the build or the
//! API's, so that an address of the page is the page. Public, like the code's exchange.
//!
//! Nothing is written into the HTML: the page learns everything from the API, its session
//! included, so the same bytes are served to everyone. Before the build is made (`pnpm build`
//! in frontend/web), the shell served is the source `next.html` itself.

use axum::Router;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

use super::answer::Refusal;

#[derive(rust_embed::Embed)]
#[folder = "../../frontend/web/dist/"]
#[allow_missing = true]
struct Build;

/// The shell before the build exists: the source entry, as committed.
const SOURCE: &str = include_str!("../../../../frontend/web/next.html");

/// The page's content policy: its own origin's scripts and connections only.
pub const POLICY: &str = "default-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self' blob: data:; style-src 'self' 'unsafe-inline'; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub(super) fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().fallback(shell)
}

async fn shell(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") {
        return Refusal::missing("http.no_route", format!("no route {}", uri.path())).into_response();
    }
    let asset = Some(path).filter(|p| !p.is_empty() && *p != "next.html" && *p != "index.html").and_then(Build::get);
    let mut response = match asset {
        Some(f) => {
            let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, f.metadata.mimetype().to_string()), (header::CACHE_CONTROL, cache.to_string())], f.data).into_response()
        }
        None => {
            let page = Build::get("next.html").map(|f| f.data.into_owned()).unwrap_or_else(|| SOURCE.as_bytes().to_vec());
            (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], page).into_response()
        }
    };
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    response
}
