mod client;
mod models;
mod parse;
mod resolve;

use anyhow::Result;
use clap::{Parser, Subcommand};
use client::{Fetcher, BASE};
use resolve::ResolveConfig;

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
}

fn resolve_config(cli: &Cli) -> ResolveConfig {
    ResolveConfig {
        cf_clearance: cli.cf_clearance.clone(),
        flaresolverr: cli.flaresolverr.clone(),
    }
}

fn resolve_links(f: &Fetcher, cfg: &ResolveConfig, mut ep: models::EpisodeDetail) -> models::EpisodeDetail {
    for stream in &ep.streams {
        match resolve::resolve_stream(f, stream) {
            Ok(Some(d)) => ep.stream_direct.push(d),
            Ok(None) => eprintln!("stream unresolved: {stream}"),
            Err(e) => eprintln!("stream {stream}: {e}"),
        }
        resolve::polite_delay();
    }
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

fn main() -> Result<()> {
    let cli = Cli::parse();
    let f = Fetcher::new()?;
    let cfg = resolve_config(&cli);
    let out = match cli.cmd {
        Cmd::Latest { page } => {
            let url = if page <= 1 {
                format!("{BASE}/")
            } else {
                format!("{BASE}/page/{page}/")
            };
            let p = parse::parse_latest(&f.get_text(&url)?)?;
            serde_json::to_value(p)?
        }
        Cmd::Search { query } => {
            let url = format!("{BASE}/?s={}&post_type=anime", urlencode(&query));
            let p = parse::parse_search(&f.get_text(&url)?)?;
            serde_json::to_value(p)?
        }
        Cmd::Detail { url } => {
            let d = parse::parse_series(&f.get_text(&url)?, &url)?;
            serde_json::to_value(d)?
        }
        Cmd::Episode { url } => {
            let ep = parse::parse_episode(&f.get_text(&url)?, &url)?;
            let ep = if cli.direct { resolve_links(&f, &cfg, ep) } else { ep };
            serde_json::to_value(ep)?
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
