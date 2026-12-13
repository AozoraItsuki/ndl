mod client;
mod download;
mod models;
mod parse;
mod resolve;

use anyhow::Result;
use clap::{Parser, Subcommand};
use client::{Fetcher, BASE};
use resolve::ResolveConfig;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "nekopoi", about = "Scraper nekopoi.care")]
struct Cli {
    /// Ambil direct link dari ouo.io (butuh cf_clearance / flaresolverr untuk Cloudflare)
    #[arg(long, global = true)]
    direct: bool,
    #[arg(long, global = true, env = "NP_CF_CLEARANCE")]
    cf_clearance: Option<String>,
    #[arg(long, global = true, env = "NP_FLARESOLVERR")]
    flaresolverr: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Post terbaru (halaman N)
    Latest {
        #[arg(default_value = "1")]
        page: u32,
    },
    /// Cari anime/series
    Search { query: String },
    /// Detail series + daftar episode
    Detail { url: String },
    /// Detail episode + link download
    Episode { url: String },
    /// Download stream episode ke file (butuh --direct)
    Download {
        url: String,
        /// Path ffmpeg (otomatis cari di PATH kalau tidak diisi)
        #[arg(long, env = "NP_FFMPEG")]
        ffmpeg: Option<String>,
        /// Folder/file output (default: ./downloads)
        #[arg(short, long, env = "NP_OUTPUT")]
        output: Option<PathBuf>,
        /// Index stream yang diunduh (default 0)
        #[arg(long, default_value = "0")]
        stream: usize,
        /// Jumlah koneksi paralel (default 8)
        #[arg(short = 'j', long, default_value = "8")]
        threads: usize,
    },
}

fn resolve_config(cli: &Cli) -> ResolveConfig {
    ResolveConfig {
        cf_clearance: cli.cf_clearance.clone(),
        flaresolverr: cli.flaresolverr.clone(),
    }
}

fn resolve_streams(f: &Fetcher, ep: &mut models::EpisodeDetail) {
    for stream in &ep.streams {
        match resolve::resolve_stream(f, stream) {
            Ok(Some(d)) => ep.stream_direct.push(d),
            Ok(None) => eprintln!("stream unresolved: {stream}"),
            Err(e) => eprintln!("stream {stream}: {e}"),
        }
        resolve::polite_delay();
    }
}

fn resolve_links(f: &Fetcher, cfg: &ResolveConfig, mut ep: models::EpisodeDetail) -> models::EpisodeDetail {
    resolve_streams(f, &mut ep);
    for row in &mut ep.downloads {
        for link in &mut row.links {
            match resolve::resolve(f, cfg, &link.url) {
                Ok(d) => link.direct = d,
                Err(e) => eprintln!("resolve {}: {e}", link.url),
            }
            resolve::polite_delay();
        }
    }
    ep
}

fn slug(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn output_path(output: &Option<PathBuf>, title: &str, stream_url: &str) -> PathBuf {
    let ext = if download::is_hls(stream_url) { "mp4" } else { "mp4" };
    let name = format!("{}.{ext}", slug(title));
    match output {
        Some(p) if p.is_dir() || p.to_string_lossy().ends_with('/') => p.join(name),
        Some(p) => p.clone(),
        None => PathBuf::from("downloads").join(name),
    }
}

#[allow(clippy::too_many_arguments)]
fn download_cmd(
    f: &std::sync::Arc<client::Fetcher>,
    _cfg: &ResolveConfig,
    cli: &Cli,
    url: String,
    ffmpeg: Option<String>,
    output: Option<PathBuf>,
    stream: usize,
    threads: usize,
) -> Result<()> {
    let ep = parse::parse_episode(&f.get_text(&url)?, &url)?;
    let mut ep = ep;
    resolve_streams(f, &mut ep);
    let Some(stream_url) = ep.stream_direct.get(stream) else {
        anyhow::bail!("stream #{stream} tidak ada / gagal resolve (tersedia: {})", ep.stream_direct.len());
    };
    let out = output_path(&output, &ep.title, stream_url);
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if download::is_hls(stream_url) {
        let ff = download::ffmpeg_path(&ffmpeg).ok_or_else(|| {
            anyhow::anyhow!("ffmpeg tidak ditemukan; isi --ffmpeg atau install ffmpeg")
        })?;
        download::fetch_hls(&ff, stream_url, &out, &url)?;
    } else {
        let referer = ep.streams.get(stream).map(|s| s.as_str()).unwrap_or(&url).to_string();
        download::fetch_file_fast(f, stream_url, &out, &referer, threads)?;
    }
    println!("{}", out.display());
    let _ = cli;
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let f = std::sync::Arc::new(Fetcher::new()?);
    let cfg = resolve_config(&cli);
    let out = match &cli.cmd {
        Cmd::Latest { page } => {
            let url = if *page <= 1 {
                format!("{BASE}/")
            } else {
                format!("{BASE}/page/{page}/")
            };
            let p = parse::parse_latest(&f.get_text(&url)?)?;
            serde_json::to_value(p)?
        }
        Cmd::Search { query } => {
            let url = format!("{BASE}/?s={}&post_type=anime", urlencode(query));
            let p = parse::parse_search(&f.get_text(&url)?)?;
            serde_json::to_value(p)?
        }
        Cmd::Detail { url } => {
            let d = parse::parse_series(&f.get_text(url)?, url)?;
            serde_json::to_value(d)?
        }
        Cmd::Episode { url } => {
            let ep = parse::parse_episode(&f.get_text(url)?, url)?;
            let ep = if cli.direct { resolve_links(&f, &cfg, ep) } else { ep };
            serde_json::to_value(ep)?
        }
        Cmd::Download { url, ffmpeg, output, stream, threads } => {
            return download_cmd(&f, &cfg, &cli, url.clone(), ffmpeg.clone(), output.clone(), *stream, *threads);
        }
    };
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
