# nekopoi

Scraper [nekopoi.care](https://nekopoi.care) — latest, search, detail series, episode, dan resolusi link download langsung ke file video. Bahasa Rust.

## Build

```bash
cd nekopoi
cargo build --release
# binary: target/release/nekopoi
```

Di Termux/Android:

```bash
pkg install rust
cargo build --release
```

## Usage

```bash
# post terbaru halaman 1 (pagination otomatis ada di field "next")
nekopoi latest
nekopoi latest 3

# cari series/anime
nekopoi search "ntr kishi"

# detail series + daftar episode
nekopoi detail https://nekopoi.care/hentai/ntr-kishi/

# detail episode + link download (masih ouo.io)
nekopoi episode https://nekopoi.care/ntr-kishi-episode-2-subtitle-indonesia/
```

Output JSON (`--pretty`), bisa dipipe ke `jq`.

## Direct download

`--direct` mencoba resolve setiap link (ouo.io → host → file langsung).

```bash
# pakai cookie cf_clearance dari browser
nekopoi --direct --cf-clearance "$CF" episode <URL>

# atau lewat FlareSolverr lokal
nekopoi --direct --flaresolverr http://127.0.0.1:8191/v1 episode <URL>
```

Env var: `NP_CF_CLEARANCE`, `NP_FLARESOLVERR`.

### Catatan Cloudflare

ouo.io dilindungi Cloudflare managed challenge (403 "Just a moment..."). Pure Rust tidak bisa menyelesaikan challenge JS ini. Yang sudah didukung:

- `--cf-clearance` — cookie dari browser asli (domain `.ouo.io`)
- `--flaresolverr` — endpoint FlareSolverr (butuh `curl` di PATH)
- Host langsung yang bisa di-resolve tanpa challenge: Pixeldrain (`https://pixeldrain.com/api/file/<id>?download`), dan halaman host yang mengekspos `source`/JSON `downloadUrl`.

Alur resolver: shortener → halaman form (`_csrfToken` + `data`) → POST → host page → direct media URL.

## Download

```bash
nekopoi --direct download <URL-EPISODE> -o ./out
nekopoi --direct download <URL> --ffmpeg /usr/bin/ffmpeg --stream 2 -o out.mp4
```

Flag: `--ffmpeg` (auto dari PATH kalau kosong), `-o/--output` (default `./downloads`), `--stream` (index, default 0), `-j/--threads` (koneksi paralel, default 8). HLS diunduh lewat ffmpeg; file biasa diunduh paralel via HTTP Range (progress di stderr).

Stream player yang didukung: `streamasia.live` (HLS), DoodStream-family (`my3cloud.com`, `playmogo.com`), StreamTape-family (`stmpoi.com`, `embed-*.html`). Host yang menolak TLS fingerprint rustls otomatis di-fetch ulang lewat `curl`.

## GitHub Actions

`.github/workflows/build.yml`:

- build matrix: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` (cross untuk non-x86)
- cache `Swatinem/rust-cache`
- artifact `.tar.gz` per target
- push tag `v*` → GitHub Release otomatis

## Struktur

```
nekopoi/
├── Cargo.toml
├── .github/workflows/build.yml
└── src/
    ├── main.rs      # CLI (clap)
    ├── client.rs    # HTTP client + retry
    ├── parse.rs     # HTML parsing (scraper)
    ├── resolve.rs   # ouo.io / host → direct link
    └── models.rs    # serde structs
```
# ndl
