//! The page's static shell (page.md 21.2 rule 2; 21.4): the web build, embedded, with its own
//! entry `next.html` served at `/` and at every path of the page (one with no dot in its last
//! segment) that is not the API's, so that an address of the page is the page. Public, like
//! the code's exchange.
//!
//! **Only the build's own names are served**: the build is compiled in, in every build of
//! this crate (rust-embed's `debug-embed`), so a name is looked up in the list the build made,
//! never handed to the filesystem; each is served with its own content type. A path that
//! names a file the build does not hold is not here (404), never the page in its place.
//!
//! Nothing is written into the HTML: the page learns everything from the API, its session
//! included, so the same bytes are served to everyone. Before the build is made (`pnpm build`
//! in frontend/web, then this crate built again), the shell says that the page is not built;
//! it still removes a sign-in fragment from the address, by a script of its own
//! ([`NOT_BUILT_SCRIPT`]), as the built page does: whatever build serves the shell, the code
//! does not stay in the address.
//!
//! **One build** (wire.md 3): `vite build` writes its id beside the page (`build.txt`);
//! [`build`] reads it from the embedded build, and every API answer ([`answer::guard`]) and the
//! change stream's first event name it, so a page of another build loads the document again.

use std::sync::OnceLock;

use axum::Router;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use super::answer::Refusal;

#[derive(rust_embed::Embed)]
#[folder = "../../frontend/web/dist/"]
#[allow_missing = true]
struct Build;

/// The shell before the build exists.
const NOT_BUILT: &str = "<!doctype html>\n<html>\n  <head>\n    <meta charset=\"UTF-8\" />\n    <meta name=\"referrer\" content=\"no-referrer\" />\n    <title>workriver</title>\n    <script src=\"/not-built.js\"></script>\n  </head>\n  <body>\n    <p>The page is not built. Build it (<code>pnpm build</code> in frontend/web), then build and start the daemon again.</p>\n  </body>\n</html>\n";

/// The not-built shell's one script: it removes a sign-in fragment (`#code=…`) from the
/// address, and only that one; an ordinary anchor stays.
pub const NOT_BUILT_SCRIPT: &str = "if (/^#code=/.test(location.hash)) history.replaceState(null, '', location.pathname + location.search)\n";

/// The page's content policy: its own origin's scripts and connections only, no inline script,
/// and no frame either way: it shows none and is shown in none.
pub const POLICY: &str = "default-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self' blob: data:; style-src 'self' 'unsafe-inline'; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; frame-ancestors 'none'";

/// The header that names the build on every API answer.
pub const BUILD_HEADER: &str = "x-workriver-build";

/// The id of the page build this service holds, `none` before the build exists.
pub(super) fn build() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(build_of::<Build>)
}

/// The id `E` was built with: its `build.txt`, trimmed; `none` for a build without one.
fn build_of<E: RustEmbed>() -> String {
    E::get("build.txt").map(|f| String::from_utf8_lossy(&f.data).trim().to_string()).filter(|id| !id.is_empty()).unwrap_or_else(|| "none".into())
}

pub(super) fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().fallback(shell)
}

async fn shell(uri: Uri) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return Refusal::missing("http.no_route", format!("no route {path}")).into_response();
    }
    serve::<Build>(path)
}

/// The answer for `path` from the build `E`: one of its files by its name in the build's list,
/// the page's entry for a path of the page, or not here.
fn serve<E: RustEmbed>(path: &str) -> Response {
    let name = path.trim_start_matches('/');
    let entry = E::get("next.html");
    let page_name = name.is_empty() || name == "next.html" || name == "index.html";
    let file = (!page_name).then_some(name).and_then(E::get);
    let mut response = match (file, entry) {
        (Some(f), _) => {
            let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, f.metadata.mimetype().to_string()), (header::CACHE_CONTROL, cache.to_string())], f.data).into_response()
        }
        (None, None) if name == "not-built.js" => script(NOT_BUILT_SCRIPT),
        // A name of a file the build does not hold: not here, never the page as that file.
        (None, _) if !page_name && name.rsplit('/').next().is_some_and(|last| last.contains('.')) => Refusal::missing("http.no_file", format!("the build holds no {path}")).into_response(),
        (None, Some(page)) => html(page.data.into_owned()),
        (None, None) => html(NOT_BUILT.as_bytes().to_vec()),
    };
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    response
}

fn html(page: Vec<u8>) -> Response {
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], page).into_response()
}

fn script(text: &'static str) -> Response {
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], text).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build of two files, compiled in like the real one.
    #[derive(rust_embed::Embed)]
    #[folder = "src/http/__fixtures__/build/"]
    struct Fixture;

    /// An empty build: the page is not built.
    #[derive(rust_embed::Embed)]
    #[folder = "src/http/__fixtures__/no-build/"]
    #[allow_missing = true]
    struct Missing;

    async fn body(r: Response) -> String {
        String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap()
    }

    fn kind(r: &Response) -> &str {
        r.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap()
    }

    /// A file put into the build's folder after the build (a file, or a link to one outside
    /// it) is not served: the build's list is compiled in, in this build as in a release.
    #[tokio::test]
    async fn only_the_builds_own_names_are_served() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/http/__fixtures__/build/assets");
        struct Gone(Vec<std::path::PathBuf>);
        impl Drop for Gone {
            fn drop(&mut self) {
                for p in &self.0 {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let late = folder.join("late.js");
        let link = folder.join("link.js");
        let _gone = Gone(vec![late.clone(), link.clone()]);
        std::fs::write(&late, "late").unwrap();
        std::os::unix::fs::symlink(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"), &link).unwrap();
        for p in ["/assets/late.js", "/assets/link.js", "/../Cargo.toml", "/assets/../../../Cargo.toml"] {
            assert_eq!(serve::<Fixture>(p).status(), StatusCode::NOT_FOUND, "{p}");
        }
        let app = serve::<Fixture>("/assets/app.js");
        assert_eq!(app.status(), StatusCode::OK);
        assert!(kind(&app).contains("javascript"), "{}", kind(&app));
        assert_eq!(body(app).await, "export {}\n");
        let page = serve::<Fixture>("/projects/x");
        assert!(kind(&page).starts_with("text/html"));
        assert!(body(page).await.contains("/assets/app.js"));
    }

    /// A build names the id `vite build` wrote beside it; no build names `none`.
    #[test]
    fn a_build_names_its_id() {
        assert_eq!(build_of::<Fixture>(), "b5d1c0de");
        assert_eq!(build_of::<Missing>(), "none");
    }

    /// Before the build exists, a path of the page is a shell that says so, and carries the
    /// script that removes a sign-in fragment; a module's path is not the page as a module.
    #[tokio::test]
    async fn an_unbuilt_tree_says_so_and_still_removes_the_fragment() {
        let page = serve::<Missing>("/");
        assert!(kind(&page).starts_with("text/html"));
        let text = body(page).await;
        assert!(text.contains("not built") && text.contains("<script src=\"/not-built.js\">"), "{text}");
        let js = serve::<Missing>("/not-built.js");
        assert!(kind(&js).starts_with("text/javascript"));
        assert_eq!(body(js).await, NOT_BUILT_SCRIPT);
        let module = serve::<Missing>("/src/next/main.ts");
        assert_eq!(module.status(), StatusCode::NOT_FOUND);
        assert!(kind(&module).starts_with("application/json"));
    }
}
