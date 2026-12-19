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

### Baidu general web search

Install `deploy/searxng-cn/joons_baidu.py` as `joons_baidu.py` in the Shanghai
SearXNG Python package's `searx/engines/` directory. For containers, mount the
file read-only at that location inside the image. Install the engine before
using the CN settings. Keep existing server secrets and bind addresses.
Use the following entry under `engines` and restart SearXNG.

```yaml
  - name: baidu
    engine: joons_baidu
    disabled: true
    timeout: 8.5
```

The engine is opt-in to avoid contacting Baidu for unrelated queries.
Call `search.searxng_cn` with `{"query":"Shanghai Museum","engines":"baidu"}`.
This reads public www.baidu.com web results and prefers direct result links.
It does not call Baidu Kaifa or substitute another engine. A challenge suspends
the engine according to SearXNG policy. Inspect `unresponsive_engines` before
interpreting an empty result. Run `python deploy/searxng-cn/test_joons_baidu.py`
in the configured SearXNG environment for offline parser tests.
