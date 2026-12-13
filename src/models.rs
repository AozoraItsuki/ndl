use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct PostCard {
    pub title: String,
    pub url: String,
    pub thumbnail: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SearchItem {
    pub title: String,
    pub url: String,
    pub thumbnail: Option<String>,
    pub genres: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MetaField {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct EpisodeCard {
    pub title: String,
    pub url: String,
    pub badge: Option<String>,
    pub thumbnail: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SeriesDetail {
    pub title: String,
    pub url: String,
    pub poster: Option<String>,
    pub synopsis: Option<String>,
    pub meta: Vec<MetaField>,
    pub episodes: Vec<EpisodeCard>,
}

#[derive(Debug, Serialize)]
pub struct DownloadLink {
    pub host: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DownloadRow {
    pub name: String,
    pub links: Vec<DownloadLink>,
}

#[derive(Debug, Serialize)]
pub struct EpisodeDetail {
    pub title: String,
    pub url: String,
    pub streams: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stream_direct: Vec<String>,
    pub downloads: Vec<DownloadRow>,
}

#[derive(Debug, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}
