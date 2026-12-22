use std::io::Read;
use std::io::Write;
use std::str;

use anyhow::Result;
use yu_translate::review::server;

use crate::Fixture;

#[test]
fn online_html_loads_single_module_and_stylesheet_entry() -> Result<()> {
    let f = Fixture::new()?;
    let r = f.review()?;
    let html = str::from_utf8(&r.page)?;
    assert!(html.contains(r#"<link rel="stylesheet" href="/assets/css/main.css">"#));
    assert!(html.contains(r#"<script type="module" src="/assets/js/main.js"></script>"#));
    assert!(!html.contains("<style>"));
    assert_eq!(html.matches("<script").count(), 2);
    assert!(html.contains("script-src 'self' 'unsafe-inline' blob:"));
    Ok(())
}

#[test]
fn offline_html_inlines_style_and_native_module_map() -> Result<()> {
    let f = Fixture::new()?;
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let contracts_dir = f.root().join("docs/translate/contracts");
    for entry in std::fs::read_dir(repo_root.join("docs/translate/contracts"))? {
        let entry = entry?;
        if entry.path().extension().is_some_and(|ext| ext == "md") {
            std::fs::copy(entry.path(), contracts_dir.join(entry.file_name()))?;
        }
    }
    yu_translate::review::git::text(f.root(), &["add", "docs/translate/contracts"])?;
    yu_translate::review::git::text(f.root(), &["commit", "-qm", "contracts"])?;
    let output = f.root().join("offline.html");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_yu-translate"))
        .current_dir(f.root())
        .arg("review")
        .arg("--output")
        .arg(&output)
        .arg("--base")
        .arg("HEAD")
        .arg("--generate-only")
        .arg("--no-browser")
        .arg("localization/translate/scenes/s1.jsonl")
        .output()?;
    assert!(
        status.status.success(),
        "yu-translate review failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    let html = std::fs::read_to_string(&output)?;
    assert!(html.contains("<style>"));
    assert!(html.contains(r#"id="yu-modules""#));
    assert!(html.contains("importmap"));
    assert!(!html.contains(r#"src="/assets/"#));
    assert!(!html.contains("@import"));
    assert!(html.contains("--paper:"));
    Ok(())
}

#[test]
fn bundled_assets_and_css_variables_resolve_over_http() -> Result<()> {
    let f = Fixture::new()?;
    let mut review = f.review()?;
    let http = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let addr = http.server_addr().to_ip().unwrap();
    let mut get = |path: &str| -> Result<String> {
        let mut client = std::net::TcpStream::connect(addr)?;
        client.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
        client.write_all(format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes())?;
        server::handle(http.recv()?, &mut review);
        let mut response = String::new();
        client.read_to_string(&mut response)?;
        Ok(response)
    };

    let main_js = get("/assets/js/main.js")?;
    assert!(main_js.starts_with("HTTP/1.1 200"), "{main_js}");
    assert!(main_js.contains("text/javascript"));
    for (path, js) in [
        ("main.js", get("/assets/js/main.js")?),
        ("blind.js", get("/assets/js/blind.js")?),
        ("chains.js", get("/assets/js/chains.js")?),
        ("delivery.js", get("/assets/js/delivery.js")?),
        ("fusion.js", get("/assets/js/fusion.js")?),
        ("guidance.js", get("/assets/js/guidance.js")?),
        ("inspector.js", get("/assets/js/inspector.js")?),
        ("layout.js", get("/assets/js/layout.js")?),
        ("library.js", get("/assets/js/library.js")?),
        ("notebook.js", get("/assets/js/notebook.js")?),
        ("proof.js", get("/assets/js/proof.js")?),
        ("proposals.js", get("/assets/js/proposals.js")?),
        ("quality.js", get("/assets/js/quality.js")?),
        ("reading.js", get("/assets/js/reading.js")?),
        ("record.js", get("/assets/js/record.js")?),
        ("recovery.js", get("/assets/js/recovery.js")?),
        ("related.js", get("/assets/js/related.js")?),
        ("review.js", get("/assets/js/review.js")?),
        ("revisions.js", get("/assets/js/revisions.js")?),
        ("select.js", get("/assets/js/select.js")?),
        ("terms.js", get("/assets/js/terms.js")?),
        ("vlist.js", get("/assets/js/vlist.js")?),
        ("voices.js", get("/assets/js/voices.js")?),
        ("workbench.js", get("/assets/js/workbench.js")?),
    ] {
        let body = js.split_once("\r\n\r\n").map_or("", |(_, b)| b);
        assert!(!body.is_empty(), "{path} must not be empty");
        if path != "main.js" {
            assert!(body.contains("export"), "{path} must export ESM bindings");
        }
    }

    assert!(get("/assets/css/main.css")?.starts_with("HTTP/1.1 200"));
    for path in [
        "/assets/../Cargo.toml",
        "/assets/js/../Cargo.toml",
        "/assets/js/nested/mod.js",
        "/assets/nonexistent.js",
    ] {
        assert!(get(path)?.starts_with("HTTP/1.1 404"), "{path} should return 404");
    }

    for name in [
        "review.css",
        "edition.css",
        "workbench.css",
        "delivery.css",
        "guidance.css",
        "routes.css",
        "select.css",
        "themes.css",
    ] {
        let resp = get(&format!("/assets/css/{name}"))?;
        let body = resp.split_once("\r\n\r\n").map_or("", |(_, b)| b);
        for line in body.lines() {
            let code = line.split(':').next().unwrap_or("").trim();
            assert!(
                !code.starts_with("--"),
                "custom property outside tokens.css in {name}: {line}"
            );
        }
    }
    let tokens = get("/assets/css/tokens.css")?;
    assert!(tokens.contains("--paper:"));
    Ok(())
}
