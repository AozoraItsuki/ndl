use anyhow::{bail, Context, Result};
use reqwest::blocking::{Client, Response};
use std::thread::sleep;
use std::time::Duration;

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
pub const BASE: &str = "https://nekopoi.care";

pub struct Fetcher {
    client: Client,
}

impl Fetcher {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .user_agent(UA)
            .timeout(Duration::from_secs(45))
            .cookie_store(true)
            .build()
            .context("build http client")?;
        Ok(Self { client })
    }

    pub fn get(&self, url: &str) -> Result<Response> {
        self.get_with(url, &[])
    }

    pub fn get_with(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response> {
        let mut last: Option<anyhow::Error> = None;
        for attempt in 0..4u64 {
            let mut req = self
                .client
                .get(url)
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                )
                .header("Accept-Language", "en-US,en;q=0.9,id;q=0.8");
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            match req.send() {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() || status.as_u16() == 403 || status.as_u16() == 404 {
                        return Ok(resp);
                    }
                    last = Some(anyhow::anyhow!("HTTP {status} for {url}"));
                }
                Err(e) => last = Some(e.into()),
            }
            sleep(Duration::from_secs(1 + attempt));
        }
        Err(last.unwrap_or_else(|| anyhow::anyhow!("unknown error"))).with_context(|| format!("failed to fetch {url}"))
    }

    pub fn get_text(&self, url: &str) -> Result<String> {
        self.get_text_with(url, &[])
    }

    pub fn get_text_with(&self, url: &str, headers: &[(&str, &str)]) -> Result<String> {
        let resp = self.get_with(url, headers)?;
        if resp.status().as_u16() == 403 {
            // Some hosts reject non-browser TLS fingerprints; retry via curl.
            return curl_text(url, headers);
        }
        if !resp.status().is_success() {
            bail!("HTTP {} for {}", resp.status(), url);
        }
        Ok(resp.text()?)
    }

    pub fn post_form(
        &self,
        url: &str,
        form: &[(String, String)],
        headers: &[(&str, &str)],
    ) -> Result<Response> {
        let mut req = self.client.post(url).form(form);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        Ok(req.send()?)
    }

    pub fn post_form_text(
        &self,
        url: &str,
        form: &[(String, String)],
        headers: &[(&str, &str)],
    ) -> Result<String> {
        let mut last: Option<anyhow::Error> = None;
        for attempt in 0..3u64 {
            let mut req = self.client.post(url).form(form);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            match req.send() {
                Ok(resp) => {
                    let status = resp.status();
                    if status.as_u16() == 403 || !status.is_success() {
                        // curl fallback with the same form body
                        if let Ok(t) = curl_post_text(url, form, headers) {
                            return Ok(t);
                        }
                        last = Some(anyhow::anyhow!("HTTP {status} for {url}"));
                    } else {
                        return Ok(resp.text()?);
                    }
                }
                Err(e) => last = Some(e.into()),
            }
            sleep(Duration::from_secs(1 + attempt));
        }
        Err(last.unwrap_or_else(|| anyhow::anyhow!("unknown error")))
            .with_context(|| format!("failed to post {url}"))
    }
}

fn curl_post_text(url: &str, form: &[(String, String)], headers: &[(&str, &str)]) -> Result<String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-sS", "-L", "--max-time", "60", "-A", UA, "-X", "POST"]);
    for (k, v) in form {
        cmd.args(["--data-urlencode", &format!("{k}={v}")]);
    }
    for (k, v) in headers {
        cmd.args(["-H", &format!("{k}: {v}")]);
    }
    cmd.arg(url);
    let out = cmd.output().context("run curl post")?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Fetch a page with curl (browser-like TLS fingerprint) and return the body.
fn curl_text(url: &str, headers: &[(&str, &str)]) -> Result<String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-sS", "-L", "--max-time", "60", "-A", UA, "-w", "\n__STATUS__%{http_code}"]);
    for (k, v) in headers {
        cmd.args(["-H", &format!("{k}: {v}")]);
    }
    cmd.arg(url);
    let out = cmd.output().context("run curl")?;
    let body = String::from_utf8_lossy(&out.stdout);
    let (content, status) = match body.rsplit_once("\n__STATUS__") {
        Some((c, s)) => (c.to_string(), s.trim().to_string()),
        None => (body.to_string(), String::new()),
    };
    if !status.starts_with('2') {
        bail!("HTTP {status} for {url} (curl)");
    }
    Ok(content)
}
