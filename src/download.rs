use crate::client::Fetcher;
use anyhow::{Context, Result};
use std::fs::File;
use std::io::copy;
use std::path::Path;
use std::process::Command;

/// Stream a direct file url into `out`.
pub fn fetch_file(f: &Fetcher, url: &str, out: &Path, referer: &str) -> Result<u64> {
    let mut resp = f.get_with(url, &[("Referer", referer)])?;
    if !resp.status().is_success() {
        anyhow::bail!("HTTP {} for {}", resp.status(), url);
    }
    let mut file = File::create(out).with_context(|| format!("create {}", out.display()))?;
    let n = copy(&mut resp, &mut file)?;
    Ok(n)
}

/// Resolve ffmpeg: explicit flag, else first `ffmpeg` on PATH.
pub fn ffmpeg_path(explicit: &Option<String>) -> Option<String> {
    if let Some(p) = explicit {
        return Some(p.clone());
    }
    which("ffmpeg")
}

pub fn which(bin: &str) -> Option<String> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        let p = dir.join(bin);
        if p.is_file() {
            Some(p.to_string_lossy().into_owned())
        } else {
            None
        }
    })
}

/// Download an HLS (m3u8) stream with ffmpeg, remuxing to mp4.
pub fn fetch_hls(ffmpeg: &str, url: &str, out: &Path, referer: &str) -> Result<()> {
    let status = Command::new(ffmpeg)
        .args(["-y", "-loglevel", "error"])
        .args(["-headers", &format!("Referer: {referer}\r\n")])
        .args(["-i", url, "-c", "copy"])
        .arg(out)
        .status()
        .context("run ffmpeg")?;
    if !status.success() {
        anyhow::bail!("ffmpeg exited with {status}");
    }
    Ok(())
}

pub fn is_hls(url: &str) -> bool {
    url.contains(".m3u8") || url.contains("/api/tg-stream")
}
