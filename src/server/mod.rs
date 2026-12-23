//! A web server for the graphical interface. It only talks to this computer: everything it can
//! do is meant for the person sitting in front of it.

mod api;
mod assets;
mod desk;
mod hands;

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;

pub use desk::Desk;

/// Serves the interface and the solves in a folder until Ctrl-C is pressed.
pub fn run(folder: &Path, port: u16, log: impl Fn(&str) + Clone + Send + Sync + 'static) -> Result<(), String> {
    let desk = Desk::new(folder, log.clone())?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
    let runtime = runtime.map_err(|e| e.to_string())?;
    let result = runtime.block_on(async {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = tokio::net::TcpListener::bind(address).await;
        let listener = listener.map_err(|e| format!("cannot listen on port {port}: {e}. Another one can be chosen with --port"))?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        log(&format!("open http://localhost:{} in a browser; solves are in {}", address.port(), desk.folder.display()));
        log("Ctrl-C ends the server and stores what is being solved");
        let router = router(desk.clone());
        let server = tokio::spawn(async move { axum::serve(listener, router).await });

        interrupted().await;
        // Whoever cannot wait for the solve to be stored may press Ctrl-C again.
        tokio::spawn(async {
            interrupted().await;
            std::process::exit(130);
        });
        let waiting = tokio::task::spawn_blocking(move || desk.close()).await.map_err(|e| e.to_string())?;
        if !waiting.is_empty() {
            log(&format!("not started: {}", waiting.join(", ")));
        }
        server.abort();
        Ok(())
    });
    runtime.shutdown_background();
    result
}

/// Waits for Ctrl-C or a request to terminate.
async fn interrupted() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Whether a host, perhaps with a port, is this computer.
fn is_local(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]")
}

/// Other web sites that are open in the same browser must not get at the solver, neither by
/// sending requests here nor by pointing a name of their own to this computer.
fn is_allowed(method: &Method, headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).map(|v: &HeaderValue| v.to_str().unwrap_or("?").to_ascii_lowercase());
    let host = text(header::HOST).is_some_and(|h| is_local(&h));
    let origin = text(header::ORIGIN).is_none_or(|o| o.strip_prefix("http://").is_some_and(is_local));
    host && (origin || matches!(*method, Method::GET | Method::HEAD))
}

/// All pages and answers, for requests from this computer.
fn router(desk: Arc<Desk>) -> Router {
    api::router(desk).fallback(assets::serve).layer(middleware::from_fn(guard))
}

async fn guard(request: Request, next: Next) -> Response {
    if !is_allowed(request.method(), request.headers()) {
        return api::problem(StatusCode::FORBIDDEN, "only pages of this computer may use the solver");
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let policy = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::TcpStream;

    /// Sends a request as it is, and returns the status and what comes after the headers.
    fn send(address: SocketAddr, request: String) -> (u16, String) {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_string())
    }

    fn get(address: SocketAddr, path: &str, headers: &str) -> (u16, Value) {
        let (status, body) = send(address, format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{headers}\r\n"));
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    fn post(address: SocketAddr, path: &str, headers: &str, body: Value) -> (u16, Value) {
        let body = body.to_string();
        let start = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1:1\r\nConnection: close\r\nContent-Type: application/json\r\n");
        let (status, body) = send(address, format!("{start}Content-Length: {}\r\n{headers}\r\n{body}", body.len()));
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    #[test]
    fn requests_are_answered() {
        let folder = std::env::temp_dir().join(format!("roker-{}-http", std::process::id()));
        let desk = Desk::new(&folder, |_| {}).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let at = listener.local_addr().unwrap();
        runtime.spawn(async move { axum::serve(listener, router(desk)).await });

        assert_eq!(get(at, "/api/status", "").1["jobs"], json!([]));
        assert_eq!(get(at, "/api/examples", "").1.as_array().unwrap().len(), crate::config::EXAMPLES.len());
        assert_eq!(get(at, "/api/terms", "").1["combos"].as_array().unwrap().len(), 1326);
        // The interface has its page, even if it only says how to build it.
        for (path, status) in [("/", 200), ("/gto/", 308), ("/gto", 308), ("/x", 404)] {
            let answer = send(at, format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"));
            assert_eq!(answer.0, status, "{path}");
        }

        // Only pages of this computer may do something.
        let evil = "Origin: https://evil.example\r\n";
        assert_eq!(post(at, "/api/range", evil, json!({ "text": "AA" })).0, 403);
        assert_eq!(send(at, "GET /api/status HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n".into()).0, 403);
        let range = post(at, "/api/range", "Origin: http://localhost:5173\r\n", json!({ "text": "AA:0.5" }));
        assert_eq!((range.0, &range.1["combos"]), (200, &json!(3.0)));
        let weights = range.1["weights"].clone();
        assert_eq!(post(at, "/api/range", "", json!({ "weights": weights })).1["text"], "AA:0.500");
        assert_eq!(post(at, "/api/range", "", json!({ "weights": [1, 2] })).0, 422);
        assert_eq!(send(at, "POST /api/range HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}".into()).0, 415);

        let checked = post(at, "/api/check", "", json!({ "toml": crate::config::EXAMPLES[3].1 })).1;
        assert!(checked["forecast"]["fits"] == true && checked["players"] == json!(["SB", "BB"]), "{checked}");
        let same = post(at, "/api/check", "", json!({ "config": checked["config"] })).1;
        assert_eq!(same["toml"], checked["toml"]);
        let bad = post(at, "/api/check", "", json!({ "config": { "game": { "stacks": [10] } } }));
        assert!(bad.0 == 422 && bad.1["error"].as_str().unwrap().contains("stacks"));

        let e = post(at, "/api/equity", "", json!({ "ranges": ["AA", "KK"], "board": "Ks7h2d" })).1;
        assert!(e["share"][0].as_f64().unwrap() < 0.1 && e["combos"] == json!([6.0, 3.0]));
        // Two players left, winner takes all: chips are worth the same whether won or lost.
        let icm = post(at, "/api/icm", "", json!({ "payouts": [100], "stacks": [30, 10] })).1;
        assert!((icm["equities"][0].as_f64().unwrap() - 75.0).abs() < 1e-9 && icm["factors"][0][0].is_null());
        assert!((icm["factors"][0][1].as_f64().unwrap() - 1.0).abs() < 1e-9);
        let bubble = post(at, "/api/icm", "", json!({ "payouts": [50, 30, 20], "stacks": [10, 10, 10, 10] })).1;
        assert!(bubble["factors"][0][1].as_f64().unwrap() > 1.5);

        let mut config = checked["config"].clone();
        config["solve"]["time"] = json!(0.3);
        assert_eq!(post(at, "/api/solves", "", json!({ "name": "a b", "config": config })).0, 200);
        while get(at, "/api/status", "").1["jobs"] != json!([]) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let list = get(at, "/api/solves", "").1;
        assert!(list[0]["name"] == "a b" && list[0]["steps"].as_u64().unwrap() > 0, "{list}");
        assert_eq!(list[0]["config"], config);
        let view = get(at, "/api/solves/a%20b/view?effort=100", "").1;
        assert_eq!((&view["player"], &view["steps"], view["choices"].as_array().unwrap().len()), (&json!(0), &list[0]["steps"], 2));
        let brief = get(at, "/api/solves/a%20b/view?brief=true", "").1;
        assert!(brief["choices"][0]["strategy"] == view["choices"][0]["strategy"] && brief["seats"][0]["equity"].is_null());
        assert!(get(at, "/api/solves/a%20b", "").1["history"].as_array().is_some_and(|h| !h.is_empty()));
        for (path, status) in [("/api/solves/x", 404), ("/api/solves/a%20b/view?node=99", 404), ("/api/solves/a%20b/runouts", 422), ("/api/x", 404)] {
            let answer = get(at, path, "");
            assert!(answer.0 == status && answer.1["error"].is_string(), "{path}: {answer:?}");
        }
        assert_eq!(post(at, "/api/solves/a%20b/stop", "", Value::Null).0, 409);

        // Hands that were played have a list of their own.
        let history = folder.join("history");
        std::fs::create_dir_all(&history).unwrap();
        std::fs::write(history.join("a_holdem.txt"), include_str!("../../tests/winamax.txt")).unwrap();
        let hands = get(at, &format!("/api/hands?folder={}", folder.display()), "").1;
        assert_eq!((&hands["folder"], &hands["sessions"][0]["hands"][1]["position"]), (&json!(history), &json!("BB")));
        let session = get(at, &format!("/api/hands/session?folder={}&file=a_holdem.txt", folder.display()), "").1;
        assert!(session[0]["actions"][6]["act"] == "sb" && session[0]["order"]["names"][0] == "UTG" && session[1]["gone"] == 1, "{session}");
        assert_eq!(get(at, "/api/hands?folder=/no/such/folder", "").0, 422);
        assert_eq!(get(at, &format!("/api/hands/session?folder={}&file=../a.rkr", folder.display()), "").0, 422);
        let request = json!({ "folder": folder, "file": "a_holdem.txt", "ids": ["42-51-1791565000"], "seconds": 0.2 });
        assert_eq!(post(at, "/api/hands/reviews", "", request).1["started"], json!(["42-51-1791565000"]));
        while get(at, "/api/status", "").1["jobs"] != json!([]) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let reviews = get(at, "/api/hands/reviews", "").1;
        assert!(reviews[0]["street"] == 0 && reviews[0]["judged"]["decisions"][0]["options"][1]["kind"] == "call", "{reviews}");
        assert_eq!(get(at, "/api/solves", "").1.as_array().unwrap().len(), 1);
        runtime.shutdown_background();
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_this_computer_is_local() {
        for good in ["localhost", "localhost:8118", "127.0.0.1", "127.0.0.1:80", "[::1]:8118", "[::1]"] {
            assert!(is_local(good), "{good}");
        }
        for bad in ["", "example.com", "localhost.example.com:80", "127.0.0.1.example.com", "localhost@example.com", "::1", "10.0.0.1", "?"] {
            assert!(!is_local(bad), "{bad}");
        }
    }
}
