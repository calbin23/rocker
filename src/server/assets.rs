//! The interface itself: the files that `npm run build` made of `ui/`, compiled in.

use axum::http::{Uri, header};
use axum::response::{Html, IntoResponse, Redirect, Response};

// `FILES: &[(&str, &[u8])]`, written by build.rs; empty if the interface had not been built.
include!(concat!(env!("OUT_DIR"), "/assets.rs"));

fn find(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(name, _)| *name == path).map(|(_, content)| *content)
}

/// What is shown instead of the interface if it is not there.
const MISSING: &str = "<!doctype html><title>Roker</title><style>body{font:16px/1.5 system-ui;max-width:40em;margin:4em auto;\
    padding:0 1em}pre{background:#8882;padding:1em}</style><h1>The interface has not been built</h1><p>The solver is running, \
    but this program was compiled without the web interface. With Node.js installed, build both like this:</p>\
    <pre>cd ui\nnpm ci\nnpm run build\ncd ..\ncargo build --release</pre><p>While working on the interface, \
    <code>npm run dev</code> in <code>ui/</code> uses this server too.</p>";

fn kind(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub async fn serve(uri: Uri) -> Response {
    let path = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        // Where this interface was while there was another one.
        "gto" | "gto/" => return Redirect::permanent("/").into_response(),
        path => path,
    };
    match find(path) {
        Some(content) => {
            // Names of files in assets/ change with their content.
            let keep = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, kind(path)), (header::CACHE_CONTROL, keep)], content).into_response()
        }
        None if path == "index.html" => Html(MISSING).into_response(),
        None => super::api::problem(axum::http::StatusCode::NOT_FOUND, "there is no such page"),
    }
}
