# JOONS Search 261220

[Maintainer guide and quick recovery](MAINTENANCE.md) — start here for tool contracts, configuration, diagnosis, and safe verification.

JOONS 3.0 transparent pass-through MCP module (`edition = "2024"`, MIT, `serde_json` and `urlencoding`).

## Design Principles

- **Regional routing**: Use `fetch.extract` for public URLs and `search.web` for keyword queries. [search.guide](docs/routing.md) documents Shanghai-first routing, measured exits, strict constraints and fallback. The caller judges relevance; results are not merged, ranked or rewritten.
- **One tool per upstream program**: AI clients choose the exact upstream tool and region explicitly.
- **No silent degradation**: HTTP status codes, raw JSON bodies (including SearXNG `unresponsive_engines`), CLI exit codes, `stdout`, and `stderr` are returned verbatim.
- **Network boundaries**: Self-hosted services bind to `127.0.0.1` or private internal Docker/Tailscale networks. `search.perq` explicitly calls Perq's public HTTPS API.

## Tools (20)

| Tool | Upstream Program | Phase | Default Endpoint / Binary Env |
| --- | --- | --- | --- |
| `search.guide` | Embedded routing guide | 1 | `docs/routing.md` |
| `fetch.extract` | JOONS 2.0 direct extraction worker | — | `url`; optional `target_region`, `route`, `egress_require`, `fallback` |
| `search.web` | Checked SearXNG endpoints | — | `query`; same routing options plus `min_results` |
| `search.perq` | Perq public offers search | — | System `curl`; fixed `https://perq.sh/api/search` |
| `search.searxng_cn` | SearXNG (Shanghai, China IP) | 1 | `SEARXNG_CN_URL` (`http://127.0.0.1:8080`) |
| `search.searxng_global` | SearXNG (Seattle / Frankfurt) | 1 | `SEARXNG_GLOBAL_SEATTLE_URL` (`:8081`), `SEARXNG_GLOBAL_FRANKFURT_URL` (`:8082`) |
| `fetch.trafilatura` | Trafilatura CLI (Apache-2.0) | 1 | `TRAFILATURA_BIN` (`trafilatura`) |
| `fetch.firecrawl` | Firecrawl self-hosted (AGPL-3.0) | 1 | `FIRECRAWL_URL` required, no default (suggested `http://127.0.0.1:3002`) |
| `search.openserp` | karust/openserp (MIT) | 2 | `OPENSERP_URL` required, no default (suggested `http://127.0.0.1:7000`) |
| `search.one_search` | yokingma/one-search-mcp (MIT) | 2 | `ONE_SEARCH_BIN` (`one-search-mcp`) |
| `fetch.jina` | jina-ai/reader:oss | 2 | `JINA_READER_URL` required, no default (suggested `http://127.0.0.1:8083`, host-mapped to container 8081; host 8081 is Seattle SearXNG) |
| `fetch.crawl4ai` | unclecode/crawl4ai (Apache-2.0) | 2 | `CRAWL4AI_URL` required, no default (suggested `http://127.0.0.1:11235`) |
| `fetch.scrapling` | D4Vinci/Scrapling (BSD-3-Clause) | 2 | `SCRAPLING_BIN` (`scrapling`) |
| `feed.rsshub` | DIYgod/RSSHub (AGPL-3.0) | 2 | `RSSHUB_URL` required, no default (suggested `http://127.0.0.1:1200`) |
| `cn.wechat` | tmwgsicp/wechat-download-api (AGPL-3.0) | 2 | `WECHAT_API_URL` (`http://127.0.0.1:8090`) |
| `watch.changedetection` | changedetection.io | 2 | `CHANGEDETECTION_URL` (`http://127.0.0.1:5000`) |
| `archive.archivebox` | ArchiveBox | 2 | `ARCHIVEBOX_BIN` (`archivebox`) |
| `media.ytdlp` | yt-dlp | 2 | `YTDLP_BIN` (`yt-dlp`) |
| `download.aria2` | aria2 JSON-RPC | 2 | `ARIA2_RPC_URL` (`http://127.0.0.1:6800/jsonrpc`) |
| `download.gallery_dl` | gallery-dl | 2 | `GALLERY_DL_BIN` (`gallery-dl`) |

## Honest upstream status

`search.perq` maps only to Perq's public search API, not its MCP pack, trend, change, signup or claim functions. `q` is a required string with at least one character; it is passed without trimming, so whitespace-only strings are accepted. Example arguments: `{"q":"GPU","limit":1,"category":"cloud-gpu"}`. It sends the query to Perq; do not include credentials or personal information. The result preserves the HTTP body, status, curl exit code and stderr. It requires system curl on Windows or Linux and does not retry or follow redirects.

Self-hosted services that may not be installed (OpenSERP, Firecrawl, Jina Reader, Crawl4AI, RSSHub) have **no guessed default address**. Set the env var in the module configuration when the service is actually installed; unset returns `ok:false`, `configured:false`, `error_code:"NOT_CONFIGURED"` with the suggested address. A configured address that refuses connection returns `error_code:"CONNECTION_FAILED"` instead, and a non-2xx upstream reply returns `UPSTREAM_HTTP_ERROR` with the raw body. There is no public `r.jina.ai` fallback: Jina is self-hosted only, on host port 8083 (container 8081); host 8081 is the Seattle SearXNG instance.

Empty extraction is not success: an empty/whitespace HTTP body from search/fetch/feed tools returns `ok:false`, `empty:true`, `error_code:"EMPTY_RESPONSE"`, and empty CLI stdout from Trafilatura/Scrapling/one-search returns `EMPTY_OUTPUT`.

SearXNG replies keep `raw_body` verbatim and add `result_count`, `unresponsive_engines`, and `partial`. Results with some failed engines stay `ok:true` with `partial:true`; zero results with failed engines is `ok:false` with `error_code:"SEARXNG_ENGINES_UNRESPONSIVE"`, distinct from a true zero-result search (`ok:true`, `partial:false`).

## Build & Verify

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

Cross-platform Windows target:

```bash
cargo build --release --locked --target x86_64-pc-windows-msvc
```

## Deployment

See `deploy/docker-compose.phase1.yml`, `deploy/docker-compose.phase2.yml`, `deploy/searxng-cn/settings.yml`, and `deploy/searxng-global/settings.yml`. All ports are bound strictly to `127.0.0.1`.

Access-gate pages (WeChat environment-check, captcha, login walls) returned with HTTP 200 are labeled `ok:false`, `access_restricted:true`, `error_code:"ACCESS_RESTRICTED"` with the raw body preserved; the AI re-routes per `search.guide`. Code never bypasses the gate.
