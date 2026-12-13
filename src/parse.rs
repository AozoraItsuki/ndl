use crate::models::*;
use anyhow::Result;
use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};

/// Extract url(...) from an inline style attribute.
fn bg_url(style: &str) -> Option<String> {
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"url\(\s*['"]?([^'")]+)['"]?\s*\)"#).unwrap());
    RE.captures(style).map(|c| c.get(1).unwrap().as_str().to_string())
}

fn text_of(el: &ElementRef) -> String {
    el.text().collect::<Vec<_>>().join(" ").trim().to_string()
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn abs(base: &str, href: &str) -> String {
    url::Url::parse(base)
        .ok()
        .and_then(|b| b.join(href).ok())
        .map(|u| u.to_string())
        .unwrap_or_else(|| href.to_string())
}

fn next_page(doc: &Html) -> Option<String> {
    let a = sel("nav.navigation.pagination a.next");
    doc.select(&a)
        .next()
        .and_then(|e| e.value().attr("href"))
        .map(|h| abs("https://nekopoi.care/", h))
}

pub fn parse_latest(html: &str) -> Result<Page<PostCard>> {
    let doc = Html::parse_document(html);
    let card = sel("div.nk-post-card");
    let title_a = sel("div.nk-post-meta h2 a");
    let thumb = sel("div.nk-thumb-crop");
    let date = sel("div.nk-post-meta span");

    let mut items = Vec::new();
    for c in doc.select(&card) {
        let Some(a) = c.select(&title_a).next() else { continue };
        let url = a.value().attr("href").unwrap_or_default().to_string();
        if url.is_empty() {
            continue;
        }
        items.push(PostCard {
            title: text_of(&a),
            url,
            thumbnail: c
                .select(&thumb)
                .next()
                .and_then(|t| t.value().attr("style"))
                .and_then(bg_url),
            date: c.select(&date).next().map(|d| text_of(&d)).filter(|s| !s.is_empty()),
        });
    }
    Ok(Page { items, next: next_page(&doc) })
}

pub fn parse_search(html: &str) -> Result<Page<SearchItem>> {
    let doc = Html::parse_document(html);
    let item = sel("div.nk-search-results ul li a.nk-search-item");
    let h2 = sel("div.nk-search-info h2");
    let thumb = sel("div.nk-search-thumb");
    let genres = sel("span.nk-search-genres");
    let desc = sel("p.nk-search-desc");

    let mut items = Vec::new();
    for a in doc.select(&item) {
        let url = a.value().attr("href").unwrap_or_default().to_string();
        if url.is_empty() {
            continue;
        }
        items.push(SearchItem {
            title: a.select(&h2).next().map(|t| text_of(&t)).unwrap_or_default(),
            url,
            thumbnail: a
                .select(&thumb)
                .next()
                .and_then(|t| t.value().attr("style"))
                .and_then(bg_url),
            genres: a.select(&genres).next().map(|g| text_of(&g)).filter(|s| !s.is_empty()),
            description: a.select(&desc).next().map(|d| text_of(&d)).filter(|s| !s.is_empty()),
        });
    }
    Ok(Page { items, next: next_page(&doc) })
}

pub fn parse_series(html: &str, page_url: &str) -> Result<SeriesDetail> {
    let doc = Html::parse_document(html);
    let h2 = sel("div.nk-series-info h2");
    let poster = sel("div.nk-series-poster");
    let synopsis = sel("span.nk-series-synopsis");
    let meta_li = sel("div.nk-series-meta-list ul li");

    let title = doc.select(&h2).next().map(|e| text_of(&e)).unwrap_or_default();

    let mut meta = Vec::new();
    for li in doc.select(&meta_li) {
        let t = text_of(&li);
        if let Some((k, v)) = t.split_once(':') {
            meta.push(MetaField {
                key: k.trim().to_string(),
                value: v.trim().to_string(),
            });
        }
    }

    let ep_a = sel("div.nk-episode-grid ul li a.nk-episode-card");
    let badge = sel("span.nk-episode-badge");
    let ep_title = sel("span.nk-episode-card-title");
    let ep_date = sel("span.nk-episode-card-date");
    let ep_thumb = sel("div.nk-episode-thumb");

    let mut episodes = Vec::new();
    for a in doc.select(&ep_a) {
        let url = a.value().attr("href").unwrap_or_default().to_string();
        if url.is_empty() {
            continue;
        }
        episodes.push(EpisodeCard {
            title: a.select(&ep_title).next().map(|e| text_of(&e)).unwrap_or_default(),
            url,
            badge: a.select(&badge).next().map(|e| text_of(&e)).filter(|s| !s.is_empty()),
            thumbnail: a
                .select(&ep_thumb)
                .next()
                .and_then(|t| t.value().attr("style"))
                .and_then(bg_url),
            date: a.select(&ep_date).next().map(|e| text_of(&e)).filter(|s| !s.is_empty()),
        });
    }

    Ok(SeriesDetail {
        title,
        url: page_url.to_string(),
        poster: doc
            .select(&poster)
            .next()
            .and_then(|p| p.value().attr("style"))
            .and_then(bg_url),
        synopsis: doc.select(&synopsis).next().map(|s| text_of(&s)).filter(|s| !s.is_empty()),
        meta,
        episodes,
    })
}

pub fn parse_episode(html: &str, page_url: &str) -> Result<EpisodeDetail> {
    let doc = Html::parse_document(html);
    let h1 = sel("h1");
    let iframe = sel("div.nk-player-wrapper iframe");
    let row = sel("div.nk-download-row");
    let row_name = sel("div.nk-download-name");
    let link = sel("div.nk-download-links a");

    let title = doc
        .select(&h1)
        .next()
        .map(|e| text_of(&e))
        .unwrap_or_default();

    let streams: Vec<String> = doc
        .select(&iframe)
        .filter_map(|f| f.value().attr("src"))
        .map(|s| abs(page_url, s))
        .collect();

    let mut downloads = Vec::new();
    for r in doc.select(&row) {
        let name = r.select(&row_name).next().map(|n| text_of(&n)).unwrap_or_default();
        let mut links = Vec::new();
        for a in r.select(&link) {
            let href = a.value().attr("href").unwrap_or_default().to_string();
            if href.is_empty() {
                continue;
            }
            links.push(DownloadLink {
                host: text_of(&a),
                url: abs(page_url, &href),
                direct: None,
            });
        }
        if !links.is_empty() {
            downloads.push(DownloadRow { name, links });
        }
    }

    Ok(EpisodeDetail {
        title,
        url: page_url.to_string(),
        streams,
        stream_direct: Vec::new(),
        downloads,
    })
}
