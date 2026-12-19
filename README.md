# joons-search

JOONS 3.0 transparent pass-through MCP module (`edition = "2024"`, MIT, zero external crate dependencies).

## Design Principles

- **Zero custom judgment**: No ranking, filtering, deduplication, merging, query rewriting, summarization, retries, or automatic failover.
- **One tool per upstream program**: AI clients choose the exact upstream tool and region explicitly.
- **No silent degradation**: HTTP status codes, raw JSON bodies (including SearXNG `unresponsive_engines`), CLI exit codes, `stdout`, and `stderr` are returned verbatim.
- **Internal network only**: All self-hosted services bind to `127.0.0.1` or private internal Docker/Tailscale networks.

## Tools (16)

| Tool | Upstream Program | Phase | Default Endpoint / Binary Env |
| --- | --- | --- | --- |
| `search.searxng_cn` | SearXNG (Shanghai, China IP) | 1 | `SEARXNG_CN_URL` (`http://127.0.0.1:8080`) |
| `search.searxng_global` | SearXNG (Seattle / Frankfurt) | 1 | `SEARXNG_GLOBAL_SEATTLE_URL` (`:8081`), `SEARXNG_GLOBAL_FRANKFURT_URL` (`:8082`) |
| `fetch.trafilatura` | Trafilatura CLI (Apache-2.0) | 1 | `TRAFILATURA_BIN` (`trafilatura`) |
| `fetch.firecrawl` | Firecrawl self-hosted (AGPL-3.0) | 1 | `FIRECRAWL_URL` (`http://127.0.0.1:3002`) |
| `search.openserp` | karust/openserp (MIT) | 2 | `OPENSERP_URL` (`http://127.0.0.1:7000`) |
| `search.one_search` | yokingma/one-search-mcp (MIT) | 2 | `ONE_SEARCH_BIN` (`one-search-mcp`) |
| `fetch.jina` | jina-ai/reader:oss | 2 | `JINA_READER_URL` (`http://127.0.0.1:8081`) |
| `fetch.crawl4ai` | unclecode/crawl4ai (Apache-2.0) | 2 | `CRAWL4AI_URL` (`http://127.0.0.1:11235`) |
| `fetch.scrapling` | D4Vinci/Scrapling (BSD-3-Clause) | 2 | `SCRAPLING_BIN` (`scrapling`) |
| `feed.rsshub` | DIYgod/RSSHub (AGPL-3.0) | 2 | `RSSHUB_URL` (`http://127.0.0.1:1200`) |
| `cn.wechat` | tmwgsicp/wechat-download-api (AGPL-3.0) | 2 | `WECHAT_API_URL` (`http://127.0.0.1:8090`) |
| `watch.changedetection` | changedetection.io | 2 | `CHANGEDETECTION_URL` (`http://127.0.0.1:5000`) |
| `archive.archivebox` | ArchiveBox | 2 | `ARCHIVEBOX_BIN` (`archivebox`) |
| `media.ytdlp` | yt-dlp | 2 | `YTDLP_BIN` (`yt-dlp`) |
| `download.aria2` | aria2 JSON-RPC | 2 | `ARIA2_RPC_URL` (`http://127.0.0.1:6800/jsonrpc`) |
| `download.gallery_dl` | gallery-dl | 2 | `GALLERY_DL_BIN` (`gallery-dl`) |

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
