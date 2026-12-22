//! The interfaces themselves: the files that `npm run build` made of `ui/` and `ui-gto/`, compiled in.

use axum::http::{Uri, header};
use axum::response::{Html, IntoResponse, Redirect, Response};

// `FILES: &[(&str, &[u8])]`, written by build.rs; without those of an interface that had not been built.
include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// The second interface, in the style of GTO Wizard, is a page of its own below this address.
pub const GTO: &str = "gto/";

fn find(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(name, _)| *name == path).map(|(_, content)| *content)
}

/// Whether the interface at an address (empty, or [`GTO`]) is part of this program.
pub fn has(place: &str) -> bool {
    find(&format!("{place}index.html")).is_some()
}

/// What is shown instead of an interface that is not there.
fn missing(folder: &str) -> Response {
    let page = format!(
        "<!doctype html><title>Roker</title><style>body{{font:16px/1.5 system-ui;max-width:40em;margin:4em auto;padding:0 1em}}\
         pre{{background:#8882;padding:1em}}</style><h1>The interface has not been built</h1><p>The solver is running, but this program \
         was compiled without this web interface. With Node.js installed, build both like this:</p><pre>cd {folder}\nnpm ci\n\
         npm run build\ncd ..\ncargo build --release</pre><p>While working on the interface, <code>npm run dev</code> in \
         <code>{folder}/</code> uses this server too.</p>"
    );
    Html(page).into_response()
}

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
        "gto/" => "gto/index.html",
        // The page finds its files next to it, so its address has to end like a folder.
        "gto" => return Redirect::permanent("/gto/").into_response(),
        path => path,
    };
    match (find(path), path) {
        (Some(content), _) => {
            // Names of files in assets/ change with their content.
            let lasting = path.trim_start_matches(GTO).starts_with("assets/");
            let keep = if lasting { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, kind(path)), (header::CACHE_CONTROL, keep)], content).into_response()
        }
        (None, "index.html") => missing("ui"),
        (None, "gto/index.html") => missing("ui-gto"),
        (None, _) => super::api::problem(axum::http::StatusCode::NOT_FOUND, "there is no such page"),
    }
}
