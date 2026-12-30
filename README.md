# JOONS Search 261220

## Why this deployment is private (2026-12-21)

This independent JOONS 3.0 repository starts at public revision `1deedb1`.
The private integration connects the search coordinator to regional workers.
Deployment paths, error evidence and regional routing policy must evolve
together without publishing operational details or modifying the shared 2.0
installation. A successful network check is not proof of article extraction.
Keep download, parsing and argument failures distinct. Do not use an overseas
fallback for direct-only requests or replay a challenge. Review upstream
updates privately; never commit article bodies, signed URLs, cookies, credentials
or live host inventories. Verify both a large and a normal article and compare
structured errors to text before promoting a revision. Roll back the coordinator
and its matching worker together if these contracts regress.

[Maintainer guide and quick recovery](MAINTENANCE.md) — start here for tool contracts, configuration, diagnosis, and safe verification.

JOONS 3.0 transparent pass-through MCP module (`edition = "2024"`, MIT, `serde_json` and `urlencoding`).

## Automatic recovery

Default web and SearXNG searches can try one alternate pool in the same region on a partial, empty or failed response. Explicit engine selections, filters, subsequent pages and fallback denial stay pinned. The selected response contains engine_attempts and engine_fallback_used when the alternate ran. Results are never merged. When an alternate pool runs, each engine_attempts entry includes elapsed_ms if the pool reported a duration. The enclosing elapsed_ms measures the whole operation. Missing timing is unknown.
The configured search.one_search Google adapter also permits Yahoo and Bing failover. It forwards the query on restriction, temporary failure or empty results. See [adapter behavior](deploy/one-search/README.md) for provenance and cache rules.

For One Search, check the MCP error flag and the adapter response. An explicit
top-level `ok: false` in the adapter JSON is a failure even at exit code zero.
The result keeps `stdout` and `exit_code` and reports the adapter error code
or `ONE_SEARCH_FAILED` if that code is missing or malformed.

For general Baidu web search, pass engine=baidu and text to search.openserp. Default searches request zh-CN results. On timeout or no valid rows the coordinator can query only the baidu engine through the China SearXNG endpoint. The response names the actual upstream and preserves primary failure evidence. Explicit region, language, paging or extraction options retain the original request. Access restrictions are terminal.

## Design Principles

- **Regional routing**: Use `fetch.extract` for public URLs and `search.web` for keyword queries. [search.guide](docs/routing.md) documents Shanghai-first routing, measured exits, strict constraints and fallback. The caller judges relevance; results are not merged, ranked or rewritten.
- **One tool per upstream program**: AI clients choose the exact upstream tool and region explicitly.
- **Diagnostics** include HTTP status and engine failures. Direct SearXNG tools retain the upstream response. Routed web search validates its selected page.
- **Network boundaries**: Self-hosted services bind to `127.0.0.1` or private internal Docker/Tailscale networks. `search.perq` explicitly calls Perq's public HTTPS API.

## Tokyo worker

Set `target_pc=JOONS-TOKYO` on the gateway call. Use `route=tokyo` for
`search.web` or `region=tokyo` for `search.searxng_global`. Only explicit
Tokyo searches use this worker. It makes one request to the configured
loopback instance. See [routing](docs/routing.md#tokyo-search) for setup.

## Tools (27)

| Tool | Upstream Program | Phase | Default Endpoint / Binary Env |
| --- | --- | --- | --- |
| `search.guide` | Embedded routing guide | 1 | `docs/routing.md` |
| `fetch.extract` | JOONS 2.0 direct extraction worker | — | `url`; optional `target_region`, `route`, `egress_require`, `fallback` |
| `search.web` | Checked SearXNG endpoints | — | `query`; same routing options plus `min_results` |
| `search.apify_credits` | Apify Free | — | Seattle account credits, JOONS monthly balance and holds. |
| `search.apify` | Apify Free | — | Explicit Google page or public Instagram hashtag job. Approval, unique request ID and a verified budget required. |
| `search.apify_result` | Apify Free | — | Check a previous request by ID. No new run. |
| `search.semantic_scholar` | Semantic Scholar Graph | — | `query`, optional `limit`. Server key, approved use only. |
| `search.openalex` | OpenAlex Works | — | `query`, optional `limit`. Keyless free pool. |
| `search.crossref` | Crossref Works | — | `query`, optional `limit`. Public pool. |
| `search.perq` | Perq public offers search | — | System `curl`; fixed `https://perq.sh/api/search` |
| `search.searxng_cn` | SearXNG (Shanghai, China IP) | 1 | `SEARXNG_CN_URL` (`http://127.0.0.1:8080`) |
| `search.searxng_global` | SearXNG (Seattle / Frankfurt / Tokyo) | 1 | `SEARXNG_GLOBAL_SEATTLE_URL` (`:8081`), `SEARXNG_GLOBAL_FRANKFURT_URL` (`:8082`), `SEARXNG_GLOBAL_TOKYO_URL` (local only, no default) |
| `fetch.trafilatura` | Trafilatura CLI (Apache-2.0) | 1 | `TRAFILATURA_BIN` (`trafilatura`) |
| `fetch.firecrawl` | Firecrawl self-hosted (AGPL-3.0) | 1 | `FIRECRAWL_URL` required, no default (suggested `http://127.0.0.1:3002`) |
| `search.openserp` | karust/openserp (MIT) | 2 | `OPENSERP_URL` required, no default (suggested `http://127.0.0.1:7000`) |
| `search.one_search` | yokingma/one-search-mcp (MIT) | 2 | `ONE_SEARCH_BIN` (`one-search-mcp`) |
| `fetch.jina` | jina-ai/reader:oss | 2 | `JINA_READER_URL` required, no default (suggested `http://127.0.0.1:8083`, host-mapped to container 8081; host 8081 is Seattle SearXNG) |
| `fetch.crawl4ai` | unclecode/crawl4ai (Apache-2.0) | 2 | `CRAWL4AI_URL` required, no default (suggested `http://127.0.0.1:11235`) |
| `fetch.scrapling` | D4Vinci/Scrapling (BSD-3-Clause) | 2 | `SCRAPLING_BIN` (`scrapling`) |
| `feed.rsshub` | DIYgod/RSSHub (AGPL-3.0) | 2 | `RSSHUB_URL` required, no default (suggested `http://127.0.0.1:1200`) |
| `feed.horizon` | [Horizon](https://github.com/Thysrael/Horizon) (MIT) | 2 | Seattle `HORIZON_BIN` (`/opt/joons-horizon/horizon-brief`), see [routing](docs/routing.md) |
| `cn.wechat` | tmwgsicp/wechat-download-api (AGPL-3.0) | 2 | `WECHAT_API_URL` (required; no default). Public articles use `fetch.extract` independently. |
| `watch.changedetection` | changedetection.io | 2 | `CHANGEDETECTION_URL` required, no default (suggested `http://127.0.0.1:5000`) |
| `archive.archivebox` | ArchiveBox | 2 | `ARCHIVEBOX_BIN` (`archivebox`) |
| `media.ytdlp` | yt-dlp | 2 | `YTDLP_BIN` (`yt-dlp`) |
| `download.aria2` | aria2 JSON-RPC | 2 | `ARIA2_RPC_URL` required, no default (suggested `http://127.0.0.1:6800/jsonrpc`) |
| `download.gallery_dl` | gallery-dl | 2 | `GALLERY_DL_BIN` (`gallery-dl`) |

## Honest upstream status

Read the [Apify example calls](docs/routing.md#apify-free-on-joons-seattle) and [server setup](MAINTENANCE.md#apify-free). An Apify job uses Free credits only and stops at the JOONS ceiling of USD 4.50 per account billing cycle.

The [academic search guide](docs/routing.md#academic-search) explains source selection, key provisioning and limits. Academic calls use a fixed HTTPS endpoint and system curl. They keep successful metadata in provider order and withhold unsafe or invalid responses. They never select a second engine, use payment credentials or retry automatically.

`search.perq` maps only to Perq's public search API, not its MCP pack, trend, change, signup or claim functions. `q` is a required string with at least one character; it is passed without trimming, so whitespace-only strings are accepted. Example arguments: `{"q":"GPU","limit":1,"category":"cloud-gpu"}`. It sends the query to Perq; do not include credentials or personal information. The result preserves the HTTP body, status, curl exit code and stderr. It requires system curl on Windows or Linux and does not retry or follow redirects.

Self-hosted services that may not be installed (OpenSERP, Firecrawl, Jina Reader, Crawl4AI, RSSHub, WeChat, changedetection, aria2) have **no guessed default address**. Set the env var in the module configuration when the service is actually installed; unset returns `ok:false`, `configured:false`, `error_code:"NOT_CONFIGURED"` with the suggested address. A configured address that refuses connection returns `error_code:"CONNECTION_FAILED"` instead, and a non-2xx upstream reply returns `UPSTREAM_HTTP_ERROR`. Failure bodies longer than 1500 characters are clipped and marked `truncated`. There is no public `r.jina.ai` fallback: Jina is self-hosted only, on host port 8083 (container 8081); host 8081 is the Seattle SearXNG instance.

Search, fetch and feed tools report `EMPTY_RESPONSE` for empty or whitespace-only HTTP bodies. The HTTP client reports `UPSTREAM_ERROR` if the response ends before the declared `Content-Length` or the empty line that terminates a chunked response. Trafilatura, Scrapling and one-search report `EMPTY_OUTPUT` for empty stdout and `TIMEOUT` when the CLI exceeds `JOONS_SEARCH_TIMEOUT_SECS` (default 30 seconds). On timeout the wrapper stops the process it launched directly.

The same deadline applies to ArchiveBox list and status, yt-dlp info and subtitle listing, and gallery-dl JSON metadata. ArchiveBox add and gallery-dl download retain their existing execution settings.

Direct SearXNG replies add `results`, `result_count`, `unresponsive_engines`, and `partial`. On a successful parsed reply `raw_body` is omitted by default; pass `include_raw:true` to retain the verbatim body. Errors and fallback replies keep `raw_body`. `pageno` accepts 1 to 50. Results with some failed engines stay `ok:true` with `partial:true`; zero results with failed engines is `ok:false` with `error_code:"SEARXNG_ENGINES_UNRESPONSIVE"` and a message explaining the range, distinct from a true zero-result search (`ok:true`, `partial:false`).

Pass optional string fields as strings or omit them. A number, boolean, object, array or explicit null is rejected before dispatch. Pass the RSSHub format once in the route query or the separate argument. For WeChat and changedetection use a path starting with `/` and a method of `GET` (default) or `POST`.

For aria2, `params_json` must encode an array. An HTTP success can still carry a JSON-RPC error. Check `ok` and `error_code`. A matching error reply gives `UPSTREAM_RPC_ERROR`. A malformed reply or a mismatched request ID gives `INVALID_RPC_RESPONSE`. The raw reply remains available for diagnosis. Verify the queue before retrying a request that may have started a transfer.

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

## Non-article content

fetch.extract reports UNSUPPORTED_MEDIA_TYPE with source_url when the
a text-only route returns a PDF signature. See the opt-in PDF converter below.
Global routes recognize paths containing sitemap and ending in .xml.
The existing Node worker needs fast-xml-parser. The response reports
http_status, content_type, loc_count and total_entries. raw_body lists
at most 500 HTTP(S) locations (120,000 bytes) without fetching child URLs.
Treat these URLs as untrusted input. The worker decodes a single layer of
predefined and numeric XML references and preserves literal CDATA. Locations
with missing hosts, embedded credentials, whitespace or control characters
are skipped. Truncated XML and DTDs are rejected.

### Search quality and PDF workers

`search.web` validates destinations on each response, including cache hits.
It enforces explicit site domains, hides unsafe and malformed links, and
checks Chinese term overlap on automatic China routes and fallback pages. Read
`result_quality.original_indices` to map a visible row back to its source.
`valid_result_count` counts visible rows, `upstream_result_count` the original
page. A fully excluded successful page reports `NO_USABLE_RESULTS`.
See [routing](docs/routing.md) for the exact constraints.

For multi-term searches, read `lexical_match.top_matches` before interpreting
the raw rows. Each index refers to the visible result list. A year
alone never qualifies a row. `year_match_count` counts topical hits mentioning
a requested year in the title or snippet. This is a retrieval hint, not date
verification. Where two engine pools already returned results, the selector
prefers year-and-topic overlap, then topic overlap, then the original tie break.

For quoted searches, a matching title moves up within the same date
priority. Check `source_checks.github_title_conflicts` before following
links. It lists zero-based rows whose explicit GitHub repository title and
direct repository URL disagree. These rows stay in the original response
and lexical counts. The recommendation preview skips them. A link without
a detected conflict still needs verification.

Inspect `engine_status.engines` on a SearXNG response. Each entry counts
the result rows attributed to one engine, with duplicate labels counted
once per row. An engine may contribute rows and also report errors.
A suspension is reported only when the provider says so. Check the raw
response for details before scheduling a retry.

PDF conversion is opt-in for named global Linux workers. Install Poppler
`pdftotext` and `/usr/bin/prlimit` on the worker, verify its execution PATH,
then set `JOONS_POPPLER_HOSTS` on the Search process to a comma-separated
list of enabled worker names (seattle or frankfurt). Only URLs whose path
ends in .pdf qualify. Default and Shanghai routes keep their existing
extractor unless a configured global worker handles the request. The converter
reads up to 20 MB via the public-only fetcher, runs within a memory and time
budget, and flags clipped text. See the scanned PDF behavior below when the text layer is empty.

### Scanned PDFs
On Poppler-enabled Linux routes, text extraction runs first. For up to four
pages without text anywhere in the PDF, pdftoppm and Tesseract (eng, kor,
chi_sim) run locally within the original request deadline. Mixed PDFs keep
existing selectable text and insert recognized text in page order. An image
on a page that already contains text is not separately transcribed.

Check ocr_used, ocr_page_numbers (one-based), pdf_pages and partial. If pages
remain unread, needs_ocr, ocr_remaining_pages and ocr_error_code describe the
gap. A genuinely blank page can also cause partial output. OCR can misread
text. Images are never sent to a separate OCR service.

### Recovered search links

When an opaque Google redirect resolves to a GitHub repository, the title
check uses that destination and its visible row number. Conflicts are
excluded from the recommendation preview. The visible results include recovered URLs.

### Default web searches

For a query with no other arguments, the search process may check up
to ten opaque Google redirects via local Node. Only the
fixed Google endpoint is contacted, never the destination. The optional
link_recovery.links array contains zero-based row indices and URLs.
Retained rows preserve relative order. Regional, filtered, and
engine-pinned requests skip this step. Successful public global searches
with at least one result can be reused even if marked partial. A cache hit
can repeat earlier warnings. The cache holds 32 entries of at most 256 KiB
each for 60 seconds, or 120 seconds with more than two recovery candidates.
Check search_cached and cache_age_ms. Cached timing for prior attempts is
historical. Non-China default pools skip redundant retries on at least
five topical matches with no missing requested year and sufficient count.

On the Seattle global route, a bare query first tries Yahoo via local
SearXNG (two-second limit). Accept only a complete page with five distinct
web URLs, three topical matches or a matching first row plus a second match or explicit site constraint, matching site hostnames and no
missing requested year. See direct_link_engine. Otherwise use the regular
pool. Add explicit engines to pin the provider.

The first two Google candidates are checked immediately. For cacheable
responses, one background worker may check missing links in a paced pass
(up to two queued searches). A subsequent identical call within 60 seconds
can observe the updated links. HTTP 403/429 stops that pass. A newer result
for the same query cannot be overwritten. Node is optional and on Windows
is discovered only in the standard Program Files nodejs directories.

Background redirect checks are spaced three seconds apart. Pages with
more than two opaque candidates have a 120-second cache lifetime, so a
queued job can finish. The initial two checks share a 700 ms budget.
A query without two qualifying terms skips the speculative Yahoo probe unless a site filter supplies a domain constraint.

### Optional local browser for independent workstations

For automatic global search.web requests only, install Node and Playwright
with Chromium and create ~/.config/joons-search/local.json under the account
running the server. Set node to the absolute Node executable path and
playwright to the absolute Playwright package directory. Protect this file
like an executable. The module reads it on every call. Remove it to restore
the default routing. A malformed file fails closed.

This mode sends queries to Bing from a fresh local browser, returns up to ten
decoded result links and never navigates to them. No SSH or SearXNG service
is required. Explicit routes, China routing and named engines retain their
existing behavior. Local results do not attest to an exit country.

Set the optional local.json property `"korean_engine":"naver"` to send
Hangul queries to Naver instead of Bing. This selects one provider before
the search. Local mode never merges results or retries on another provider.

### Optional local HTML extraction

For a PC with Node and [Trafilatura](https://trafilatura.readthedocs.io/en/latest/usage-cli.html), set the absolute `node` executable path in the same protected `~/.config/joons-search/local.json`. Preserve the existing Playwright settings. Supply Trafilatura on the service PATH or set `TRAFILATURA_BIN` to its absolute executable. The browser and Playwright do not run during extraction. Keep the configuration and executable paths writable only by the authorized operator.

Send `{"url":"https://example.org/article","route":"local"}` to `fetch.extract`. To opt into the same behavior for eligible automatic requests, set the boolean `"local_extract":true`. Omitting this setting or using `false` retains checked server routing for automatic requests. Remove that setting to roll back automatic selection. Explicit local extraction requires a valid Node configuration. A malformed workstation config fails closed. Existing local browser search settings do not enable local extraction.

- The workstation resolves a public domain once, checks every returned address, and pins one verified address to the connection. It keeps the original hostname for TLS. No proxy, credentials, redirects, retries, alternate hosts or exit attestation. See the [Node networking API](https://nodejs.org/api/net.html) and IANA [IPv4](https://www.iana.org/assignments/iana-ipv4-special-registry/iana-ipv4-special-registry.xhtml) and [IPv6](https://www.iana.org/assignments/iana-ipv6-special-registry/iana-ipv6-special-registry.xhtml) special-purpose registries.
- Only uncompressed HTTP 200 HTML or XHTML of at most 2,000,000 bytes enters extraction. The article URL goes to Node on stdin. Trafilatura receives HTML on stdin and returns Markdown. The two commands share one deadline of at most 45 seconds, respecting a shorter service timeout. Local output includes one attempt and no measured exit. Check `ok`, `error_code`, `coverage`, and `executed_on` from the gateway before using it.
- Explicit server routes, China routing, required egress, PDF and XML routes stay on their existing paths. A local request cannot override those constraints. This setting changes neither `search.web` nor named tools.
- Run `node --test tests/local-extract.cjs` for network-free policy tests and `node tests/local-stdio.cjs path/to/joons-search` for offline stdio checks on Windows and Linux. Also run `python3 tests/local_extract.py path/to/joons-search` on Linux for synthetic dispatch and timeout checks. They need Node and a built binary, with no credentials or live URL.

### Interpreting search responses

- For recent offers use `search.perq` with `{"q":"GPU","sort":"newest","limit":1}`. Check `ok` and HTTP 2xx before citing rows. A failed request can include fallback rows in the diagnostic body.
- For `fetch.firecrawl`, omit mode to scrape a single page. Explicit `crawl` submits a job. A job ID confirms submission only.
- A time filter requests a date range from the selected engine. Verify publication dates on the original pages before citing recent news.
