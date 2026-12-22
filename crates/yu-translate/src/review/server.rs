use std::io::Read;
use std::process::Command;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;
use tiny_http::Header;
use tiny_http::Method;
use tiny_http::Request;
use tiny_http::Response;
use tiny_http::Server;

use crate::review::workflow::Review;

const MAX: usize = 10 * 1024 * 1024;
fn respond(req: Request, code: u16, mime: &str, body: &[u8]) {
    let mut res = Response::from_data(body).with_status_code(code);
    for (k, v) in [
        ("Content-Type", mime),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("X-Frame-Options", "DENY"),
    ] {
        if let Ok(header) = Header::from_bytes(k, v) {
            res.add_header(header);
        }
    }
    let _ = req.respond(res);
}
pub fn handle(mut req: Request, review: &mut Review) {
    let path = req.url().split('?').next().unwrap_or("").to_owned();
    let header = |key: &str| {
        req.headers()
            .iter()
            .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(key))
            .map(|h| h.value.as_str())
    };
    let json_response =
        |req, code, v: Value| respond(req, code, "application/json; charset=utf-8", v.to_string().as_bytes());
    if let Some(origin) = header("origin")
        && origin != format!("http://{}", header("host").unwrap_or_default())
    {
        return json_response(req, 403, json!({"error":"request origin mismatch"}));
    }
    if req.method() == &Method::Get {
        match path.as_str() {
            "/" | "/index.html" => {
                if let Err(err) = review.refresh_if_stale() {
                    eprintln!("auto-refresh review page failed: {err:#}");
                }
                return respond(req, 200, "text/html; charset=utf-8", &review.page);
            }
            "/api/status" => return json_response(req, 200, json!({"reviewId":review.id})),
            _ if path.starts_with("/assets/") => {
                if let Some((mime, body)) = crate::review::bundle::asset(&path[8..]) {
                    return respond(req, 200, mime, body.as_bytes());
                }
            }
            "/MiSans.ttf" | "/OPPOSans.ttf" | "/OPPOSerif.ttf" => {
                if let Ok(bytes) = std::fs::read(review.opt.root.join("localization/fonts").join(&path[1..])) {
                    return respond(req, 200, "font/ttf", &bytes);
                }
            }
            _ => {}
        }
    } else if req.method() == &Method::Post && path.starts_with("/api/") {
        let mut data = vec![];
        if req.body_length().is_some_and(|n| n > MAX)
            || req.as_reader().take((MAX + 1) as u64).read_to_end(&mut data).is_err()
            || data.is_empty()
            || data.len() > MAX
        {
            return json_response(req, 413, json!({"error":"request is empty or too large"}));
        }
        let result = serde_json::from_slice(&data)
            .map_err(anyhow::Error::from)
            .and_then(|payload| review.dispatch(&path[5..], payload));
        return match result {
            Ok(value) => json_response(req, 200, value),
            Err(err) => {
                let text = format!("{err:#}");
                let stale = [
                    "Please refresh the page",
                    "Please regenerate",
                    "PR was updated",
                    "HEAD changed",
                    "Changed after generation",
                ]
                .iter()
                .any(|marker| text.contains(marker));
                json_response(req, 409, json!({"error": text, "stale": stale}))
            }
        };
    }
    json_response(req, 404, json!({"error":"page not found"}));
}

pub fn serve(mut review: Review) -> Result<()> {
    let server = Server::http((review.opt.host.as_str(), review.opt.port)).map_err(|e| anyhow::anyhow!("{e}"))?;
    let url = format!("http://{}/", server.server_addr());
    println!("local writeback server: {url}");
    if review.opt.browser {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        if let Err(e) = Command::new(opener).arg(&url).spawn() {
            eprintln!("Open {url} in your browser: {e}");
        }
    }
    for req in server.incoming_requests() {
        handle(req, &mut review);
    }
    Ok(())
}
