use std::str;

use anyhow::Result;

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
