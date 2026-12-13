use crate::client::Fetcher;
use anyhow::{Context, Result};
use std::fs::File;
use std::io::{copy, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Stream a direct file url into `out`.
pub fn fetch_file(f: &Fetcher, url: &str, out: &Path, referer: &str) -> Result<u64> {
    let mut resp = f.get_with(url, &[("Referer", referer)])?;
    if !resp.status().is_success() {
        anyhow::bail!("HTTP {} for {}", resp.status(), url);
    }
    let mut file = File::create(out).with_context(|| format!("create {}", out.display()))?;
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = std::io::Read::read(&mut resp, &mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        total += n as u64;
    }
    Ok(total)
}

/// Parallel ranged download (much faster on high-latency links).
pub fn fetch_file_fast(
    f: &Arc<Fetcher>,
    url: &str,
    out: &Path,
    referer: &str,
    conns: usize,
) -> Result<u64> {
    let total = probe_size(f, url, referer)?;
    let Some(total) = total.filter(|t| *t > 0) else {
        return fetch_file(f, url, out, referer);
    };
    if conns <= 1 || total < (1 << 20) {
        return fetch_file(f, url, out, referer);
    }

    let file = File::create(out).with_context(|| format!("create {}", out.display()))?;
    file.set_len(total)?;
    let file = Arc::new(file);
    let progress = Arc::new(AtomicU64::new(0));
    let chunk = (total / conns as u64).max(1 << 20);
    let start = Instant::now();
    let refs: Vec<(&str, &str)> = vec![("Referer", referer)];

    let mut handles = Vec::new();
    let mut offset = 0u64;
    while offset < total {
        let end = (offset + chunk - 1).min(total - 1);
        let f = Arc::clone(f);
        let file = Arc::clone(&file);
        let progress = Arc::clone(&progress);
        let url = url.to_string();
        let headers: Vec<(String, String)> =
            refs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        handles.push(std::thread::spawn(move || -> Result<u64> {
            let range = format!("bytes={offset}-{end}");
            let hv: Vec<(&str, &str)> = headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .chain(std::iter::once(("Range", range.as_str())))
                .collect();
            let mut last: Option<anyhow::Error> = None;
            for _ in 0..4 {
                match f.get_with(&url, &hv) {
                    Ok(mut resp) if resp.status().is_success() => {
                        let mut buf = vec![0u8; 1 << 20];
                        let mut pos = offset;
                        let mut n_total = 0u64;
                        loop {
                            let n = std::io::Read::read(&mut resp, &mut buf)?;
                            if n == 0 {
                                break;
                            }
                            let n = (n as u64).min(total - pos) as usize;
                            if n == 0 {
                                break;
                            }
                            file.write_all_at(&buf[..n], pos)?;
                            pos += n as u64;
                            n_total += n as u64;
                            progress.fetch_add(n as u64, Ordering::Relaxed);
                        }
                        return Ok(n_total);
                    }
                    Ok(resp) => last = Some(anyhow::anyhow!("HTTP {}", resp.status())),
                    Err(e) => last = Some(e),
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(last.unwrap_or_else(|| anyhow::anyhow!("range request failed")))
        }));
        offset = end + 1;
    }

    // progress reporter
    let done_flag = Arc::new(AtomicU64::new(0));
    let reporter = {
        let progress = Arc::clone(&progress);
        let done = Arc::clone(&done_flag);
        std::thread::spawn(move || {
            while done.load(Ordering::Relaxed) == 0 {
                std::thread::sleep(Duration::from_millis(500));
                let d = progress.load(Ordering::Relaxed);
                let secs = start.elapsed().as_secs_f64().max(0.001);
                let pct = d as f64 * 100.0 / total as f64;
                eprint!(
                    "\r{} / {} ({:.1}%) {:.1} MB/s   ",
                    mb(d),
                    mb(total),
                    pct,
                    d as f64 / secs / 1_048_576.0
                );
            }
        })
    };

    let mut written = 0u64;
    for h in handles {
        written += h.join().unwrap_or_else(|_| Err(anyhow::anyhow!("thread panicked")))?;
    }
    done_flag.store(1, Ordering::Relaxed);
    let _ = reporter.join();
    eprintln!();
    Ok(written)
}

fn mb(n: u64) -> String {
    format!("{:.1}MB", n as f64 / 1_048_576.0)
}

fn probe_size(f: &Fetcher, url: &str, referer: &str) -> Result<Option<u64>> {
    let resp = f.get_with(url, &[("Referer", referer), ("Range", "bytes=0-0")])?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let total = resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit('/').next())
        .and_then(|v| v.parse::<u64>().ok());
    let accepts = resp
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.contains("bytes"))
        .unwrap_or(total.is_some());
    Ok(if accepts { total } else { None })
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

/// Kept for callers that just want the whole body copied.
pub fn drain<R: std::io::Read, W: Write>(r: &mut R, w: &mut W) -> Result<u64> {
    Ok(copy(r, w)?)
}
