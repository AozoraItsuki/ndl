use crate::client::Fetcher;
use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use std::thread::sleep;
use std::time::Duration;

#[derive(Debug, Default, Clone)]
pub struct ResolveConfig {
    /// cf_clearance cookie value set manually (from a real browser).
    pub cf_clearance: Option<String>,
    /// FlareSolverr-compatible endpoint, e.g. http://127.0.0.1:8191/v1
    pub flaresolverr: Option<String>,
}

/// Resolve an ouo.io (or other shortener) link down to a direct file URL.
///
/// Flow: shortener -> intermediate page (form) -> host page -> direct link.
/// Cloudflare challenges cannot be solved in pure Rust; provide either a
/// cf_clearance cookie or a FlareSolverr endpoint for those.
pub fn resolve(
    f: &Fetcher,
    cfg: &ResolveConfig,
    short_url: &str,
) -> Result<Option<String>> {
    // Already-direct links pass through.
    if let Some(d) = direct_from_host_url(short_url) {
        return Ok(Some(d));
    }

    let mut current = short_url.to_string();
    for _ in 0..6 {
        let html = fetch_maybe_challenged(f, cfg, &current)?;
        if html.is_empty() {
            return Ok(None);
        }

        // Intermediate shortener page: find the form and submit it.
        if let Some(form) = parse_form(&html, &current)? {
            let resp = f.post_form(&form.action, &form.fields, &[("Referer", &current)])?;
            let url = resp.url().to_string();
            if url != current {
                current = url;
                continue;
            }
        }

        // Host page: extract a direct media/file url.
        if let Some(d) = direct_from_host_url(&current) {
            return Ok(Some(d));
        }
        if let Some(d) = direct_from_page(&html) {
            return Ok(Some(d));
        }

        // Redirect chain: follow to final host page.
        let final_url = f.get(&current)?.url().to_string();
        if final_url != current {
            current = final_url;
            continue;
        }
        return Ok(None);
    }
    Ok(None)
}

struct Form {
    action: String,
    fields: Vec<(String, String)>,
}

fn parse_form(html: &str, page_url: &str) -> Result<Option<Form>> {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(html);
    let form_sel = Selector::parse("form").unwrap();
    let input_sel = Selector::parse("input").unwrap();
    let Some(form) = doc.select(&form_sel).next() else {
        return Ok(None);
    };
    let action = form
        .value()
        .attr("action")
        .map(|a| url::Url::parse(page_url).ok().and_then(|b| b.join(a).ok()).map(|u| u.to_string()).unwrap_or_else(|| a.to_string()))
        .unwrap_or_else(|| page_url.to_string());
    let mut fields = Vec::new();
    for i in form.select(&input_sel) {
        let v = i.value();
        let (Some(name), typ) = (v.attr("name"), v.attr("type").unwrap_or("text")) else {
            continue;
        };
        if typ == "submit" || typ == "button" {
            continue;
        }
        if let Some(value) = v.attr("value") {
            fields.push((name.to_string(), value.to_string()));
        }
    }
    if fields.is_empty() {
        return Ok(None);
    }
    Ok(Some(Form { action, fields }))
}

fn fetch_maybe_challenged(f: &Fetcher, cfg: &ResolveConfig, url: &str) -> Result<String> {
    let cookie = cfg.cf_clearance.as_ref().map(|c| format!("cf_clearance={c}"));
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(c) = &cookie {
        headers.push(("Cookie", c.as_str()));
    }
    let html = f.get_text_with(url, &headers)?;
    if !is_challenge(&html) {
        return Ok(html);
    }
    if let Some(endpoint) = &cfg.flaresolverr {
        return flaresolverr_get(endpoint, url);
    }
    anyhow::bail!(
        "Cloudflare challenge on {url}: set cf_clearance cookie or flaresolverr endpoint"
    )
}

fn is_challenge(html: &str) -> bool {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)just a moment|cf-challenge|challenge-platform").unwrap());
    RE.is_match(html)
}

fn flaresolverr_get(endpoint: &str, url: &str) -> Result<String> {
    let out = std::process::Command::new("curl")
        .args([
            "-sS",
            "-X",
            "POST",
            endpoint,
            "-H",
            "Content-Type: application/json",
            "-d",
            &serde_json::json!({
                "cmd": "request.get",
                "url": url,
                "maxTimeout": 60000
            })
            .to_string(),
        ])
        .output()
        .context("run curl for flaresolverr")?;
    let body = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&body).context("parse flaresolverr response")?;
    if v["status"].as_str() != Some("ok") {
        anyhow::bail!("flaresolverr failed: {body}");
    }
    Ok(v["solution"]["response"].as_str().unwrap_or_default().to_string())
}

/// Direct file urls derivable from a host page url alone (APIs).
pub fn direct_from_host_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    let segs: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();

    match host {
        "pixeldrain.com" => {
            // /u/<id> or /l/<id>
            let id = segs.get(1)?;
            Some(format!("https://pixeldrain.com/api/file/{id}?download"))
        }
        "gofile.io" => {
            // /d/<contentId> needs API token; left to direct_from_page.
            None
        }
        _ => None,
    }
}

fn direct_from_page(html: &str) -> Option<String> {
    static RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#""(?:link|downloadUrl|fileUrl|url)"\s*:\s*"(https?://[^"]+\.(?:mp4|mkv|avi))""#).unwrap()
    });
    if let Some(c) = RE.captures(html) {
        return Some(c.get(1).unwrap().as_str().to_string());
    }
    static SRC: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<source[^>]+src="(https?://[^"]+)""#).unwrap());
    SRC.captures(html).map(|c| c.get(1).unwrap().as_str().to_string())
}

/// Small politeness delay for host pages.
pub fn polite_delay() {
    sleep(Duration::from_millis(800));
}
