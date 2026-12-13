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
                    if status.is_success() || status.as_u16() == 404 {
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
        let resp = self.get(url)?;
        if !resp.status().is_success() {
            bail!("HTTP {} for {}", resp.status(), url);
        }
        Ok(resp.text()?)
    }

    pub fn get_text_with(&self, url: &str, headers: &[(&str, &str)]) -> Result<String> {
        let resp = self.get_with(url, headers)?;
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
}
