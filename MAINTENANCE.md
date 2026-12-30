# Maintainer guide

## Check search result hints offline

Run `python3 tests/searxng_hints.py target/release/joons-search` on Linux.
The test supplies a local HTTP response and a stand-in for the host checks.
It checks four independent calls, their exact query and request counts, raw
response bytes, status fields and result positions. No provider session is
required. Compare `src/tools/result_hints.rs`, `annotate_searxng` and
`link_matches` if a result count differs from the recommendation preview.
An explicit repository conflict can leave a nonzero lexical count with no
preview. Never treat a preview as the full provider response.

## Quick recovery

1. Preserve the failing request and sanitized response, tool name, selected region, elapsed time and version. Do not publish queries, URLs, credentials or private endpoints.
2. Check `tools/list` and call `search.guide`; inspect the tool payload, not only the JSON-RPC envelope. Identify bad arguments, missing configuration, transport, upstream status or empty/restricted content below.
3. Compare the exact dispatch and tests in [src/tools.rs](src/tools.rs), [src/http.rs](src/http.rs) and [src/main.rs](src/main.rs). Reproduce with a synthetic fixture or local mock before changing code. Do not bypass access controls.
4. Review `attempts` under [docs/routing.md](docs/routing.md). Named engines remain single-shot. Only `fetch.extract` and `search.web` perform bounded regional fallback.

## Architecture and boundaries

[AGENTS.md](AGENTS.md) describes development checks. `main::handle_request` implements newline-delimited JSON-RPC stdio, `initialize`, `ping`, `tools/list`, and `tools/call`; notifications have no reply. `tools::list_tools` declares 27 tools. [src/json.rs](src/json.rs) handles JSON and URL encoding; `http::request` in [src/http.rs](src/http.rs) is a direct HTTP client, not a general HTTPS client. Academic sources use system curl with private input and source-specific cooldowns. Perq uses system curl for its fixed HTTPS API. [search.contract.json](search.contract.json), [module.json](module.json), [STANDARD.md](STANDARD.md), and source tests describe contracts. The embedded guide is compiled from [docs/routing.md](docs/routing.md).

Routed calls run `joons-check local --json` and `joons-check ip --json` on each candidate. Configure trusted SSH aliases `JOONS_SHANGHAI_SSH`, `JOONS_SEATTLE_SSH`, `JOONS_FRANKFURT_SSH` (BRAIN defaults `aliyun-sh`, `contabo-us`, `prepaid-fra`). A Linux worker on the dispatch host may set `JOONS_SEARCH_LOCAL_HOST` to its own logical name. Host keys must already be trusted. The extraction path needs `timeout`, Node and `/opt/joons-search/node/src/remote/node-stdio.mjs`; Check-only accounts cannot run extraction. The URL travels in JSON on stdin, never in a shell command. SearXNG endpoints must be mapped to those same hosts via `SEARXNG_CN_URL`, `SEARXNG_GLOBAL_SEATTLE_URL`, `SEARXNG_GLOBAL_FRANKFURT_URL`. Do not infer the exit from a hostname.

## MCP tools and upstreams

Required arguments are bold; others are optional. Strings are passed to upstreams unless noted. Schema descriptions are not necessarily enforced range validation: inspect dispatch before relying on a constraint.

| Tool / upstream | Arguments and default |
| --- | --- |
| `search.guide` | none |
| `search.perq` / Perq public search | **`q`**, integer `limit` (1–50), strings `category`, `type`, `audience`, `status`, `sort` |
| `search.apify_credits` / Apify | No arguments. Reads Free credits and the protected budget separately. |
| `search.apify` / Apify | **`source`**, **`query`**, **`request_id`**, optional `limit`. Explicit approval. |
| `search.apify_result` / Apify | **`request_id`**. Current-cycle runs started by this service only. |
| `search.searxng_cn` / SearXNG | **`query`**, `language`, `categories`, `engines`, `time_range`, integer `pageno` (1–50), boolean `include_raw` (default false on successful parsed replies) |
| `search.searxng_global` / SearXNG | same plus `region`: `seattle` (default), `frankfurt` or explicitly configured `tokyo`; `pageno` 1–50 |
| `search.openserp` / OpenSERP | **`engine`**, **`text`**, `lang`, `region`, integer `limit`, integer `extract` |
| `search.one_search` / one-search-mcp CLI | **`query`**, `engine` |
| `fetch.trafilatura` / Trafilatura CLI | **`url`** (max 2048 characters), `output_format` (default `markdown`) |
| `fetch.firecrawl` / Firecrawl | **`url`**, `mode` (`scrape` default or `crawl`) |
| `fetch.jina` / self-hosted Jina Reader | **`url`**, `accept` (default `text/plain`) |
| `fetch.crawl4ai` / Crawl4AI | **`url`**, `endpoint` (default `/crawl`) |
| `fetch.scrapling` / Scrapling CLI | **`url`**, `mode` (default `get`) |
| `feed.rsshub` / RSSHub | **`route`** beginning `/`, `format` |
| `feed.horizon` / Horizon | **`action`** (`status`, `run`, `fetch`, `search`), `profile`, `language`, `query` |
| `cn.wechat` / wechat-download-api | **`path`**, `method` (default `GET`), `body` string |
| `watch.changedetection` / changedetection.io | **`path`**, `method` (default `GET`), `body` string |
| `archive.archivebox` / ArchiveBox CLI | **`action`** (`add`, `list`, `status`); `url` required for `add` |
| `media.ytdlp` / yt-dlp CLI | **`url`**, `mode` (`info` default or `subs`; both skip download) |
| `download.aria2` / aria2 JSON-RPC | **`method`**, `params_json` JSON-encoded string (default `[]`) |
| `download.gallery_dl` / gallery-dl CLI | **`url`**, `mode` (`dump_json` default or `download`) |

Required strings must be nonempty. Unknown enum values such as SearXNG `engines`, `categories`, `time_range`, Perq `sort`/`audience`, Jina `accept`, RSSHub `format`, OpenSERP `engine` and aria2 `method` return structured `INVALID_ARGUMENT` with the argument name and allowed values. WeChat and changedetection require GET/POST and a path starting with `/`. `params_json` is parsed JSON, not an MCP array parameter. Archive `action` is required despite its description mentioning a default. `fetch.firecrawl` and `fetch.crawl4ai` can start crawl jobs, and these control tools can mutate upstream state: `cn.wechat`, `watch.changedetection`, `archive.archivebox`, `download.aria2`, and `download.gallery_dl`. Their annotations are not read-only. Obtain authorization before writes, downloads or other external effects. Failure `raw_body` values longer than 1500 characters are clipped and marked `truncated`.

## Apify Free

Use one dedicated [Free account](https://apify.com/pricing) with no other API consumers, schedules or Console runs. The JOONS ceiling applies to this integration. Outside activity is visible only once reported by Apify. The client never changes the account, plan or payment settings. Grant the minimum access to read the private plan and limits, read and run the two approved Actors, read their runs and read their datasets. Do not grant unrelated write access. Keep the token on the Seattle Linux service account only, outside logs, backups, repositories and MCP payloads. Run the reviewed [interactive installer](deploy/install-apify-key.py) as that account with its own home directory. It creates `~/.config/joons-search/apify.key` privately and refuses replacement. The next call reads the file without restarting. No generic environment key or paid fallback is used.

Seattle requires `JOONS_SEARCH_LOCAL_HOST=seattle`, a private Linux directory and system curl. The client disables inherited proxy configuration and redirects. It sends a Bearer header over HTTPS via curl stdin. Review [user](https://docs.apify.com/api/v2/users-me-get), [limits](https://docs.apify.com/api/v2/users-me-limits-get), [Actor run](https://docs.apify.com/api/v2/actors-runs-post) and [event pricing](https://docs.apify.com/actors/monetize/pay-per-event) before changing the allowlist. The verified Apify-owned Actors are [Instagram Scraper](https://apify.com/apify/instagram-scraper) and [Google Search Scraper](https://apify.com/apify/google-search-scraper). The client pins the checked build per start, requires restricted permissions, rejects extra platform billing and stops on an unrecognized plan, price or active job. No new run starts in the final ten minutes of the provider cycle.

Amounts use integer millionths of a dollar. Charges round up and allowances round down. A private directory lock serializes requests across processes. A synced, atomically replaced `apify-budget-v1.json` next to the key stores the account binding, billing cycle, high-water usage, request IDs, run IDs and charge reservations. No queries or results are persisted there. Keep both this file and `apify-budget-v1.initialized` across updates, restarts, key rotation and rollback. Missing initialized state, unexpected cycle changes, inconsistent charges, or a leftover temporary file require operator review. Never clear a reservation by deleting state. Check the Apify Console ledger privately before recovery. Only the current billing cycle allows result lookup. A run with an unknown outcome consumes the entire booked amount for that cycle. A later successful final result lookup settles a known run once. Usage figures may lag, so the protected balance can temporarily be lower than the account balance.

Run `cargo test --locked` and `python3 -B tests/apify.py target/debug/joons-search` on Linux. The tests use synthetic account, job and dataset replies and a temporary home. Keep live key verification separate. Use the [MCP guide](docs/routing.md#apify-free-on-joons-seattle) for real calls.

## Configuration

Use the process environment for service locations. The academic and Apify clients also support private credential files. [src/tools.rs](src/tools.rs) `call_tool` and `configured_base` are decisive:

* `SEARXNG_CN_URL` defaults to `http://127.0.0.1:8080`; Seattle chooses `SEARXNG_GLOBAL_SEATTLE_URL`, then `SEARXNG_GLOBAL_URL`, then `http://127.0.0.1:8081`; Frankfurt chooses `SEARXNG_GLOBAL_FRANKFURT_URL`, then `http://127.0.0.1:8082`. The legacy global variable is Seattle-only. For Tokyo, explicitly supply the local host marker and the loopback origin as documented in [Tokyo search](docs/routing.md#tokyo-search). Verify both paths with `python3 tests/tokyo.py target/release/joons-search`.
* `OPENSERP_URL`, `FIRECRAWL_URL`, `JINA_READER_URL`, `CRAWL4AI_URL`, and `RSSHUB_URL` must be nonblank. Suggested addresses in errors are not active defaults. Jina has no public fallback.
* `WECHAT_API_URL` requires an explicitly provisioned API. Public articles do not need it. `CHANGEDETECTION_URL` and `ARIA2_RPC_URL` must be nonblank; unset returns `NOT_CONFIGURED`. Suggested addresses are `http://127.0.0.1:5000` and `http://127.0.0.1:6800/jsonrpc`.
* `ONE_SEARCH_BIN`, `TRAFILATURA_BIN`, `SCRAPLING_BIN`, `ARCHIVEBOX_BIN`, `YTDLP_BIN`, `GALLERY_DL_BIN` override executable names; defaults are respectively `one-search-mcp`, `trafilatura`, `scrapling`, `archivebox`, `yt-dlp`, `gallery-dl`.
* `JOONS_SEARCH_TIMEOUT_SECS` accepts unsigned seconds and defaults to 30 for missing or invalid input. It bounds direct HTTP requests, Perq curl (minimum one second), and each Trafilatura, Scrapling or one-search CLI call. The three CLI wrappers share one deadline per invocation across stdout, stderr and exit. On expiry they return `TIMEOUT` and stop and reap the directly launched process. A zero budget skips launch. ArchiveBox, yt-dlp and gallery-dl keep their existing behaviour.
* For a fixed-length HTTP response, count the body bytes before decoding text. A premature close fails the call. Keep chunked responses, bodyless responses and responses delimited by connection close separate, following [RFC 9112 §6.3](https://www.rfc-editor.org/rfc/rfc9112.html#section-6.3).
* `JOONS_CONTRACT_PROBE=1` returns a synthetic response before normal dispatch. Use a separate live request to verify an upstream program.

The internal HTTP transport accepts `http://` endpoints only, has no hidden redirects or retries, and applies connect/read/write timeouts. A target URL passed to an extractor is distinct from the service endpoint. Do not copy private service settings into documentation or reports.

### Environment and requirements matrix

This matrix covers the environment variables read by this module's runtime, rather than variables that an independently installed upstream may itself consume. Source: `call_tool` and `configured_base` in [src/tools.rs](src/tools.rs). The listed loopback addresses are source defaults or suggestions, not evidence of any running service.

| Variable | Consumer | If unset | Requirement / precedence |
| --- | --- | --- | --- |
| `SEARXNG_CN_URL` | China SearXNG | `http://127.0.0.1:8080` | HTTP endpoint |
| `SEARXNG_GLOBAL_SEATTLE_URL` | Seattle SearXNG | next row, then `http://127.0.0.1:8081` | wins over legacy value when present |
| `SEARXNG_GLOBAL_URL` | Seattle SearXNG only | Seattle default | legacy fallback; not used for Frankfurt |
| `SEARXNG_GLOBAL_TOKYO_URL` | Tokyo SearXNG | required on the Tokyo worker | loopback only, with `JOONS_SEARCH_LOCAL_HOST=tokyo` |
| `SEARXNG_GLOBAL_FRANKFURT_URL` | Frankfurt SearXNG | `http://127.0.0.1:8082` | independent of Seattle |
| `OPENSERP_URL` | OpenSERP | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:7000` |
| `FIRECRAWL_URL` | Firecrawl | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:3002` |
| `JINA_READER_URL` | Jina Reader | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:8083` |
| `CRAWL4AI_URL` | Crawl4AI | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:11235` |
| `RSSHUB_URL` | RSSHub | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:1200` |
| `WECHAT_API_URL` | WeChat API | unset | HTTP endpoint |
| `CHANGEDETECTION_URL` | changedetection.io | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:5000` |
| `ARIA2_RPC_URL` | aria2 JSON-RPC | `NOT_CONFIGURED` | nonblank; suggested `http://127.0.0.1:6800/jsonrpc` |
| `ONE_SEARCH_BIN` | one-search CLI | `one-search-mcp` | executable name or path |
| `TRAFILATURA_BIN` | Trafilatura CLI | `trafilatura` | executable name or path |
| `SCRAPLING_BIN` | Scrapling CLI | `scrapling` | executable name or path |
| `ARCHIVEBOX_BIN` | ArchiveBox CLI | `archivebox` | executable name or path |
| `YTDLP_BIN` | yt-dlp CLI | `yt-dlp` | executable name or path |
| `GALLERY_DL_BIN` | gallery-dl CLI | `gallery-dl` | executable name or path |
| `JOONS_SEARCH_TIMEOUT_SECS` | direct HTTP client and Perq curl | 30 seconds | unsigned integer; invalid uses default; Perq minimum one second |
| `JOONS_CONTRACT_PROBE` | dispatch | normal execution | exactly `1` returns a synthetic probe, bypassing normal dispatch |

The five explicitly configured services reject whitespace-only values. The other URL and binary overrides use `env::var` fallback on lookup failure, not blank-value validation: an empty value does not activate their documented default. `PATH` and executable permissions affect normal OS command lookup; `PATH` is not read as a module-specific setting. Upstream processes can have their own settings and requirements, outside this table.

| Context | Requirements and evidence |
| --- | --- |
| Build | [Cargo.toml](Cargo.toml) declares Rust edition 2024, `serde_json` and `urlencoding`. Use Cargo with the committed lockfile. |
| Transport | [src/main.rs](src/main.rs) uses newline-delimited stdio; reserve stdout for protocol. [src/http.rs](src/http.rs) supports direct HTTP only; Perq uses system curl for HTTPS. |
| HTTP tools | Each selected upstream must already be reachable at its chosen endpoint; optional explicitly configured services are not presumed installed. Timeout is per HTTP socket operation, not a total wall-clock or CLI limit. |
| CLI tools | The selected upstream executable and its own dependencies must already be available to the server process; `Command::new(...).output()` captures output and reports spawn errors. No shell is invoked by this wrapper. |
| Targets and deployment | [module.json](module.json) lists Windows and Linux x86_64; [README.md](README.md) documents the Windows build target. [deploy/docker-compose.phase1.yml](deploy/docker-compose.phase1.yml) and [deploy/docker-compose.phase2.yml](deploy/docker-compose.phase2.yml) are example service definitions, not proof of availability. |
| Contract probe | `JOONS_CONTRACT_PROBE=1` returns `ok`, `probe`, `tool`, and `note` without a live upstream. It cannot verify transport, credentials, binaries, or result quality. |

## Examples and interpreting responses

The executable is a stdio MCP server, not a search subcommand CLI. A client starts `joons-search`; each input line is a JSON-RPC object. After MCP initialization, send each line one at a time as a separate message, not as one JSON object. These synthetic requests are illustrative; only run calls with appropriate authorization and a controlled upstream:

```jsonl
{"jsonrpc":"2.0","id":1,"method":"tools/list"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search.guide","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search.searxng_global","arguments":{"query":"example query","region":"seattle"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"fetch.trafilatura","arguments":{"url":"https://example.invalid/article"}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"search.perq","arguments":{"q":"GPU","limit":1}}}
```

Each `tools/call` success wraps a JSON-encoded payload in `result.content[0].text`; parse that text and inspect its `ok`. Live `fetch.extract` calls, error payloads and isolated contract probes also return the same object in `result.structuredContent`. Invalid tool arguments produce JSON-RPC errors, not an `ok:false` payload. HTTP payloads include `http_status`, `raw_body`, `endpoint`, `elapsed_ms`; CLI payloads include `exit_code`, `stdout`, `stderr`, and elapsed time when launched. A successful envelope does not prove useful content or upstream semantic success, particularly raw aria2 JSON-RPC error bodies.

Perq runs `curl -q --get --data-urlencode` without a shell against the fixed `https://perq.sh/api/search`; it sends no configured credentials and does not follow redirects. It exposes only offer search, not pack lookup, trends, changes, claims or subscriptions. Queries are sent to Perq. It returns `raw_body`, `http_status`, `exit_code`, `stderr` and `elapsed_ms`; `CURL_UNAVAILABLE`, `CURL_FAILED`, `INVALID_HTTP_STATUS`, `UPSTREAM_HTTP_ERROR` and `EMPTY_RESPONSE` identify failures. The probe contract exercises no network or executable.

## Failure tree

* `NOT_CONFIGURED`: required service variable missing/blank. Confirm intended service and configuration; do not guess a port. `CONNECTION_FAILED`, `DNS_FAILED`, `UNSUPPORTED_URL_SCHEME`, and `UPSTREAM_ERROR` are different transport paths. See `configured_base` and `http_result`.
* `UPSTREAM_HTTP_ERROR`: inspect sanitized status and raw body; HTTP 2xx alone does not prove useful extraction. `EMPTY_RESPONSE` or `EMPTY_OUTPUT` applies only to wrappers using `expect_body` or `expect_stdout`. Missing CLI binaries return `ok:false` and an error; nonzero exits retain stderr. CLI execution has no wrapper timeout.
* `ACCESS_RESTRICTED`: `mark_access_restricted` labels recognized markers in successful outputs of at most 4,000 characters; it is not a complete gate detector. Never bypass login, captcha or paywalls; report unresolved restrictions.
* `annotate_searxng`: results plus failed engines give `partial:true` and `ok:true`; zero plus failed engines gives `SEARXNG_ENGINES_UNRESPONSIVE`; zero without reported failures is not automatically a transport failure. Invalid nonempty JSON is not necessarily labeled empty: inspect raw content.
* Unsupported region or mode, missing required string, invalid `params_json`, or a feed route without `/` produces an argument error. Inspect exact request and dispatch, rather than retrying unchanged.

## Worked synthetic failure dialogues and repairs

These are illustrative, source-derived exchanges, not observed service results. `example.invalid` is deliberately non-routable; do not execute these examples against a real service. Object key order is immaterial.

### Invalid region: repair the request, not routing code

Client input:

```json
{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"search.searxng_global","arguments":{"query":"example","region":"invalid"}}}
```

Server output:

```json
{"jsonrpc":"2.0","id":11,"error":{"code":-32602,"message":"unsupported region 'invalid': expected seattle, frankfurt or tokyo (no auto-fallback)"}}
```

Trace: `main::handle_request` calls `call_tool`; region selection rejects the value before any upstream request. Repair the caller to select an explicitly intended supported region, for example replace `"region":"invalid"` with `"region":"seattle"`; do not add automatic selection. Regression: `rejects_invalid_global_region_without_fallback` in [src/main.rs](src/main.rs); add coverage for the corrected argument against a synthetic endpoint and assert no other endpoint is contacted.

### Missing service versus failed engines

Client input with `FIRECRAWL_URL` absent:

```json
{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"fetch.firecrawl","arguments":{"url":"https://example.invalid/article"}}}
```

The JSON-RPC response is successful at the protocol level, but `result.content[0].text` is a JSON string whose decoded object is:

```json
{"upstream":"firecrawl","ok":false,"configured":false,"error_code":"NOT_CONFIGURED","env_var":"FIRECRAWL_URL","suggested_base_url":"http://127.0.0.1:3002","error":"firecrawl is not configured on this host: set FIRECRAWL_URL to the self-hosted service address (suggested http://127.0.0.1:3002 when installed via deploy compose). No default is guessed and no public fallback is used."}
```

Trace: `configured_base` exits before HTTP. Repair: if an authorized service actually exists, the operator supplies its verified HTTP endpoint to the server process; otherwise report unavailable. A suggested URL is not evidence of a running service. Check `unconfigured_self_hosted_upstreams_report_not_configured` and `configured_but_unreachable_is_connection_failed_not_not_configured` in [src/tools.rs](src/tools.rs): blank/missing and unreachable configurations must remain distinct.

For a different synthetic case, `search.searxng_cn` receives `{"query":"example"}` and a controlled mock returns HTTP 200 with body `{"results":[],"unresponsive_engines":[["engine","parsing error"]]}`. The decoded tool payload contains exactly the fields `upstream`, `endpoint`, `http_status`, `elapsed_ms`, `ok`, `raw_body`, `result_count`, `unresponsive_engines`, `partial`, and `error_code`; the decisive values are `ok:false`, `result_count:0`, `partial:true`, and `error_code:"SEARXNG_ENGINES_UNRESPONSIVE"`. Endpoint and elapsed time depend on the mock.

Trace: `call_searxng` → `http_result` → `annotate_searxng`; a 200 did not mean that the engine responded. Repair the underlying upstream/engine configuration only after identifying its cause, or have the client explicitly choose another route as the guide permits. Regression-check all three cases in [src/tools.rs](src/tools.rs): `searxng_zero_results_with_failed_engines_is_not_ok`, `searxng_results_with_failed_engines_is_partial_ok`, and `searxng_true_zero_results_stays_ok`; verify raw body preservation and no server-side retries. For empty or gated extraction also check `jina_http_error_and_empty_body_are_not_ok`, `wechat_access_page_is_not_ok`, and `long_article_mentioning_captcha_stays_ok`. These test names describe existing tests, not tests run by this document.

## Change, verification and rollback

Seattle: Horizon `746636a825e737408178eb0a34d0ce55a13e160c` lives in `/opt/joons-horizon/app` (`uv sync --frozen --no-dev`). Install [the CLI](deploy/horizon-brief) beside `app` as `horizon-brief`, mode 755. Use the installation owner for runs; keep `data` writable only by that user. The CLI calls the native MCP pipeline service, using Horizon's OpenAI-compatible Ollama client with the SOUL URL only. If several model IDs are advertised, set `HORIZON_MODEL` explicitly. No daemon or gateway edit. Run is synchronous; allow time for inference. Stop new calls and move `/opt/joons-horizon` aside to disable it, retaining history.

### Historical baseline discrepancies at `fe22377`

With JOONS Developer `d193347`, the following check on Windows returned `MANIFEST_MISMATCH` even though the Rust tests passed. Use the Windows `.exe` suffix where applicable:

```sh
joons-developer check --server target/release/joons-search --module module.json --contract search.contract.json
```

At that revision, `search.guide` was in [module.json](module.json) but missing from [search.contract.json](search.contract.json); the probe contract now includes it. The checker's `Suite::bind` validates the inventory before this can be treated as an upstream network error. Compare complete tool sets, launch arguments, metadata flags and schemas with the running server, and retest without enabling live network probes for metadata-only tools. Do not drop a tool from the public manifest to satisfy the fixture.

`cargo fmt --all --check` also reported existing formatting differences, including in [src/tools.rs](src/tools.rs). Keep formatter-only work distinct from changes to the search routing policy. These observations apply to the pinned revision, not all future builds.

Before changes, record the baseline revision, intended contract, sanitized reproduction, upstream availability and applicable approval boundary. Read [AGENTS.md](AGENTS.md): feature branch, draft PR, no direct main commits; add a failing regression first when changing behavior, including missing-program coverage for wrappers. Review schema and wire compatibility, actual subprocess arguments, side effects, privacy and all routes.

After changes, authorized maintainers run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`, and JOONS Developer contract checks; the README also lists a locked release build and Windows target build. Use local mocks or synthetic inputs for isolated regressions; separately perform an authorized real MCP call on the deployed target as required by AGENTS. Record commands, exit codes, full relevant output, tested revision and unverified targets. Never claim deployment from a local build.

For an approved update, compare the new revision and contracts with the recorded baseline, retain a known-good release and configuration, and let the authorized operator deploy. If a regression appears, restore the approved known-good release and configuration through the operator's normal change process; verify the same sanitized reproduction and MCP call afterward. Rollback does not undo upstream writes or downloads; assess those separately, and do not erase evidence.

## GitHub-only handoff

1. In the repository, locate the failing symbol: start with `call_tool`, `routed`, `configured_base`, or `annotate_searxng` in [src/tools.rs](src/tools.rs), then follow [src/http.rs](src/http.rs) as needed. Preserve explicit constraints.
2. With authorization, edit on a new feature branch or fork, not `main`, and open a Draft PR. Attach the sanitized reproduction, expected and actual fields, root-cause hypothesis, affected revision, and proposed regression; omit private queries, endpoints, credentials and raw sensitive content.
3. Inspect the complete PR diff and any available GitHub checks; record their actual outcomes or absence. Do not treat browser-visible checks as proof of native or deployed behavior. Hand off the commands and target checks in [Change, verification and rollback](#change-verification-and-rollback) to an authorized maintainer with native access, including the real MCP verification; report anything unrun.
4. If an approved change must be reversed, have an authorized maintainer use a reviewed revert PR targeting the specific change, preserving unrelated work. Deployment rollback is a separate operator action. Re-run the relevant regression and authorized MCP verification on the restored revision, and report the evidence; do not assume a revert undoes upstream side effects.
