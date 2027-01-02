//! Pinned SearXNG engines stay single-shot; fetch.extract and search.web route by exit.

use serde_json::json;
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod academic;
mod apify;
mod local_extract;
mod provider;
mod result_hints;
use provider::{BingWindow, mark_crawl_failure};
mod validate;
mod web_results;
use academic::Source::{Crossref, OpenAlex, SemanticScholar};

use crate::http;
use crate::json::{self, Json, obj};

const MAX_PAGENO: u64 = 50;
const MAX_TRAFILATURA_URL_CHARS: usize = 2048;
const PAGENO_ERROR: &str = "pageno must be an integer from 1 to 50";

pub fn list_tools() -> Json {
    Json::Array(vec![
        tool_def(
            "search.guide",
            "Use fetch.extract for known URLs (Shanghai first for China) and search.web for routed SearXNG. Read measured exits and attempts; explicit SearXNG engines stay pinned. Without a pinned engine inspect engine_attempts, even when engine_fallback_used is false.",
            obj([
                ("type", Json::String("object".into())),
                ("properties", obj([])),
            ]),
        ),
        route_tool(false),
        route_tool(true),
        SemanticScholar.definition(),
        OpenAlex.definition(),
        Crossref.definition(),
        apify::definition("search.apify_credits"),
        apify::definition("search.apify"),
        apify::definition("search.apify_result"),
        tool_def(
            "search.perq",
            "Search Perq's public offers API using system curl. Read-only; no claims, signup, credentials, or arbitrary URLs. For newest offers use sort=newest. Require ok=true and HTTP 2xx before using any rows. On failure raw_body is diagnostic only.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    serde_json::json!({
                        "q": {
                            "type": "string",
                            "description": "Required non-empty public search query.",
                            "minLength": 1
                        },
                        "limit": {"type": "integer", "minimum": 1, "maximum": 50},
                        "category": str_prop("Optional Perq category: agents-automation, dev-tools, llm-api, cloud-gpu, voice-audio, observability, database-backend, image-video, vector-db, perk-marketplace, productivity, or accelerator."),
                        "type": str_prop("Optional Perq offer type: free-tier, startup-program, signup-credit, student-education, marketplace-perk, promo-code, or accelerator-perk."),
                        "audience": str_prop("Optional Perq audience: startup, student, anyone, or members."),
                        "status": str_prop("Optional Perq status: live, closed, or all."),
                        "sort": str_prop("Optional Perq sort: relevance, popular, votes, newest, verified, value, or az.")
                    }),
                ),
                ("required", Json::Array(vec![Json::String("q".into())])),
                ("additionalProperties", Json::Bool(false)),
            ]),
        ),
        tool_def(
            "search.searxng_cn",
            "Query Shanghai SearXNG for Chinese domestic sources (Baidu, Sogou, Quark/Shenma, 360search). Returns filtered JSON excluding bare homepages, result_count and partial:true for exclusions or unresponsive engines. On success, parsed results are returned and raw_body is omitted unless include_raw=true. time_range is a request to the engine. Check each publishedDate before citing a date range. A missing date is unverified. Zero results with failed engines is ok:false. Single region; use search.web for automatic fallback.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "query",
                            str_prop("Raw search query string passed verbatim to SearXNG."),
                        ),
                        (
                            "language",
                            str_prop("Optional language code (e.g. zh-CN, ko, en)."),
                        ),
                        (
                            "categories",
                            str_prop(
                                "Optional comma-separated categories: general, news, images, videos, music, files, it, science, social media, map. Unknown values are rejected.",
                            ),
                        ),
                        (
                            "engines",
                            str_prop(
                                "Optional comma-separated engines: baidu, sogou, quark, 360search, bing, google, duckduckgo, naver, yandex, sogou wechat, baidu kaifa. Unknown values are rejected.",
                            ),
                        ),
                        (
                            "time_range",
                            str_prop(
                                "Optional time_range: day, week, month, or year. Unknown values are rejected.",
                            ),
                        ),
                        (
                            "pageno",
                            json!({
                                "type": "integer",
                                "minimum": 1,
                                "maximum": MAX_PAGENO,
                                "default": 1,
                                "description": "Optional page number from 1 to 50 (default 1)."
                            }),
                        ),
                        (
                            "include_raw",
                            json!({
                                "type": "boolean",
                                "default": false,
                                "description": "Set true to include raw_body on a successful parsed result. Default false returns parsed results and omits raw_body. Errors and unparsable replies keep raw_body."
                            }),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("query".into())])),
            ]),
        ),
        tool_def(
            "search.searxng_global",
            "Query Seattle, Frankfurt or Tokyo SearXNG for international sources (Google, Bing, DuckDuckGo). target_pc selects the executor. region selects the instance. Tokyo requires target_pc=JOONS-TOKYO and region=tokyo. Check measured egress separately. Returns filtered JSON, result_count and partial:true for exclusions or unresponsive engines. On success, parsed results are returned and raw_body is omitted unless include_raw=true. pageno must be from 1 to 50. time_range is a request to the engine. Check each publishedDate before citing a date range. A missing date is unverified. Zero results with failed engines is ok:false. Single region; use search.web for automatic fallback.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "query",
                            str_prop("Raw search query string passed verbatim to SearXNG."),
                        ),
                        (
                            "region",
                            str_prop(
                                "Choose seattle (default), frankfurt or tokyo. Tokyo requires an explicitly configured local endpoint.",
                            ),
                        ),
                        (
                            "language",
                            str_prop("Optional language code (e.g. en, ko, zh)."),
                        ),
                        (
                            "categories",
                            str_prop(
                                "Optional comma-separated categories: general, news, images, videos, music, files, it, science, social media, map. Unknown values are rejected.",
                            ),
                        ),
                        (
                            "engines",
                            str_prop(
                                "Optional comma-separated engines: google, bing, duckduckgo, google cse, yahoo, wikipedia, baidu, sogou, quark, 360search, naver, yandex. Unknown values are rejected.",
                            ),
                        ),
                        (
                            "time_range",
                            str_prop(
                                "Optional time_range: day, week, month, or year. Unknown values are rejected.",
                            ),
                        ),
                        (
                            "pageno",
                            json!({
                                "type": "integer",
                                "minimum": 1,
                                "maximum": MAX_PAGENO,
                                "default": 1,
                                "description": "Optional page number from 1 to 50 (default 1)."
                            }),
                        ),
                        (
                            "include_raw",
                            json!({
                                "type": "boolean",
                                "default": false,
                                "description": "Set true to include raw_body on a successful parsed result. Default false returns parsed results and omits raw_body. Errors and unparsable replies keep raw_body."
                            }),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("query".into())])),
            ]),
        ),
        tool_def(
            "search.openserp",
            "Purpose: Query self-hosted karust/openserp browser-backed SERP API (Google, Bing, Yandex, Baidu, DuckDuckGo, Ecosia). Returns engine-specific browser results and ranks independently of SearXNG. Requires OPENSERP_URL on the executing host (self-hosted, e.g. http://127.0.0.1:7000); unset returns error_code NOT_CONFIGURED instead of guessing a default. The search argument is text, not query. engine must be google, bing, yandex, baidu, duckduckgo, ecosia, or mega.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "engine",
                            str_prop(
                                "Explicit engine name: google, bing, yandex, baidu, duckduckgo, ecosia, or mega. Unknown values are rejected.",
                            ),
                        ),
                        ("text", str_prop("Search query string passed verbatim.")),
                        (
                            "lang",
                            str_prop("Optional language code (e.g. EN, KO, ZH)."),
                        ),
                        (
                            "region",
                            str_prop("Optional region hint (e.g. US, DE, CN)."),
                        ),
                        ("limit", int_prop("Optional result limit (1-100).")),
                        (
                            "start",
                            int_prop(
                                "Optional start offset. Baidu pagination.next_start comes from upstream. When limit_truncated=true, following it can skip omitted results.",
                            ),
                        ),
                        (
                            "extract",
                            json!({
                                "type": "integer",
                                "minimum": 0,
                                "maximum": 5,
                                "description": "Optional extract count (0-5) for page Markdown."
                            }),
                        ),
                    ]),
                ),
                (
                    "required",
                    Json::Array(vec![
                        Json::String("engine".into()),
                        Json::String("text".into()),
                    ]),
                ),
            ]),
        ),
        tool_def(
            "search.one_search",
            "Purpose: Invoke yokingma/one-search-mcp local Chromium search (Bing, Google, Baidu, Sogou) without API keys. Use when browser-rendered local search results are needed. Separate from SearXNG and openserp. Available only where the one-search-mcp program is installed; a missing program returns PROGRAM_NOT_FOUND.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "query",
                            str_prop(
                                "Search query string passed directly to the configured command.",
                            ),
                        ),
                        (
                            "engine",
                            str_prop("Optional engine hint (bing, google, baidu, sogou)."),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("query".into())])),
            ]),
        ),
        tool_def(
            "fetch.trafilatura",
            "Purpose: Extract clean main-body Markdown from static HTML articles and docs using upstream Trafilatura CLI (Apache-2.0). No JS rendering. For public JS-rendered tables use fetch.jina and verify column boundaries. Empty extraction returns ok:false with empty:true and error_code EMPTY_OUTPUT. Access pages (WeChat environment-check, captcha, login) return ACCESS_RESTRICTED.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target URL to fetch and extract.")),
                        (
                            "output_format",
                            str_prop(
                                "Optional format: markdown (default), json, txt, csv, xml. Read stdout for the document and check the exit code separately from stderr warnings.",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "fetch.firecrawl",
            "Default scrape reads one page. Explicit crawl submits a job. A job ID is not a finished result. Scrape or crawl a URL, including dynamically rendered content, via internal self-hosted Firecrawl API (AGPL-3.0). Returns raw upstream JSON verbatim. Requires FIRECRAWL_URL on the executing host (e.g. http://127.0.0.1:3002); unset returns error_code NOT_CONFIGURED. A blocked target, HTTP metadata status >= 400, or empty markdown is ok:false. Empty response body returns ok:false with empty:true.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target URL to scrape or crawl.")),
                        (
                            "mode",
                            str_prop("Endpoint mode: 'scrape' (default) or 'crawl'."),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "fetch.jina",
            "Purpose: Convert a URL to LLM-friendly Markdown via self-hosted jina-ai/reader:oss Docker service. Requires JINA_READER_URL on the executing host, set to the host-mapped address (deploy compose maps host 127.0.0.1:8083 to container 8081; host port 8081 is the Seattle SearXNG instance, never Jina). Unset returns error_code NOT_CONFIGURED; there is no public r.jina.ai fallback. accept must be text/plain or application/json. Use when fetching JS-rendered or CJK pages needing bundled Chromium and CJK fonts. Difference: lighter single-container alternative to Firecrawl/Crawl4AI and supports JS unlike Trafilatura. Empty body returns ok:false with empty:true.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target URL to convert to Markdown.")),
                        (
                            "accept",
                            str_prop(
                                "Optional Accept header: text/plain (default) or application/json. Unknown values are rejected.",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "fetch.crawl4ai",
            "Purpose: Crawl dynamic or session-based pages via self-hosted Crawl4AI API (Apache-2.0). Use when persistent browser profiles, JS hooks, or raw Crawl4AI Markdown output are needed. Requires CRAWL4AI_URL on the executing host (e.g. http://127.0.0.1:11235); unset returns error_code NOT_CONFIGURED. Empty response body returns ok:false with empty:true.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target URL to crawl.")),
                        (
                            "endpoint",
                            str_prop("Optional API path (default '/crawl')."),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "fetch.scrapling",
            "Purpose: Fetch and parse a URL via upstream Scrapling CLI (BSD-3-Clause) in the requested mode. Writes extracted output to a temporary .html file per upstream Scrapling CLI contract and returns the extracted content verbatim. Available only where the scrapling program is installed; a missing program returns PROGRAM_NOT_FOUND. Failure stderr is shortened to the last error line.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target URL to fetch via Scrapling.")),
                        (
                            "mode",
                            str_prop(
                                "Optional fetch mode: get (default), stealthy-fetch, or dynamic-fetch.",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "feed.horizon",
            "Purpose: Run a Seattle Horizon news briefing, fetch Markdown, search past briefings or list profiles and local model status. Run writes a new briefing and requires approval.",
            json!({"type":"object","required":["action"],"properties":{
                "action":{"type":"string","enum":["status","run","fetch","search"]},
                "profile":{"type":"string","enum":["ai","joons","petro","china","business"],"default":"ai"},
                "language":{"type":"string","enum":["ko","en","zh"],"default":"ko"},
                "query":{"type":"string","description":"Required text for search; optional run ID for fetch (latest by default)."}
            }}),
        ),
        tool_def(
            "feed.rsshub",
            "Purpose: Fetch raw RSS/Atom/JSON feed XML from internal self-hosted RSSHub (AGPL-3.0). Use when polling Chinese and global platform updates (Bilibili, Zhihu, Weibo, GitHub). Difference: retrieves structured feeds rather than web search results or single-page HTML. Use a relative route such as /github/trending/daily/rust. Specify format once, either in the route query or in the format argument. format must be rss, atom, or json. Requires RSSHUB_URL on the executing host (e.g. http://127.0.0.1:1200); unset returns error_code NOT_CONFIGURED. Failure bodies are clipped and marked truncated.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "route",
                            str_prop(
                                "RSSHub route path starting with '/', e.g. '/bilibili/user/video/...' or '/github/trending/daily/rust'.",
                            ),
                        ),
                        (
                            "format",
                            str_prop(
                                "Optional query format: rss, atom, or json. Omit for default RSS/XML. Unknown values are rejected.",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("route".into())])),
            ]),
        ),
        tool_def(
            "cn.wechat",
            "Purpose: Fetch WeChat Official Account articles/feeds via self-hosted tmwgsicp/wechat-download-api (AGPL-3.0). Requires WECHAT_API_URL on the executing host; unset returns NOT_CONFIGURED and no default address is guessed. path must start with '/'. The caller decides whether to use another available source.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "path",
                            str_prop(
                                "API path starting with '/' (passed verbatim to WECHAT_API_URL).",
                            ),
                        ),
                        (
                            "method",
                            str_prop("Optional HTTP method: GET (default) or POST."),
                        ),
                        ("body", str_prop("Optional raw JSON request body for POST.")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("path".into())])),
            ]),
        ),
        tool_def(
            "watch.changedetection",
            "Purpose: Call internal self-hosted changedetection.io REST API to list, inspect, or register page-change watches. Use for ongoing URL monitoring rather than one-off searches. Requires CHANGEDETECTION_URL on the executing host (suggested http://127.0.0.1:5000); unset returns NOT_CONFIGURED. A guessed default is not treated as configured.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "path",
                            str_prop("API path starting with '/', e.g. '/api/v1/watch'."),
                        ),
                        (
                            "method",
                            str_prop("Optional HTTP method: GET (default) or POST."),
                        ),
                        ("body", str_prop("Optional raw JSON payload for POST.")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("path".into())])),
            ]),
        ),
        tool_def(
            "archive.archivebox",
            "Purpose: Snapshot and archive URLs via self-hosted ArchiveBox CLI (default server port 5797). Use when permanent local webpage preservation is requested. Available only where the archivebox program is installed; a missing program returns PROGRAM_NOT_FOUND.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "action",
                            str_prop(
                                "Required CLI action. Use 'add' with a URL, 'list', or 'status'.",
                            ),
                        ),
                        ("url", str_prop("Target URL when action is 'add'.")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("action".into())])),
            ]),
        ),
        tool_def(
            "media.ytdlp",
            "Purpose: Retrieve video metadata or subtitle info via upstream yt-dlp CLI. Allowed mode values are 'info' (default) or 'subs'; any other value is rejected. Use for YouTube/Bilibili/video pages instead of HTML scraping.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target video or playlist URL.")),
                        (
                            "mode",
                            str_prop(
                                "Mode: 'info' (default, --dump-single-json --skip-download) or 'subs' (--list-subs --skip-download).",
                            ),
                        ),
                        (
                            "scope",
                            str_prop(
                                "Optional: 'single' (--no-playlist) or 'playlist' (--yes-playlist).",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "download.aria2",
            "Purpose: Forward allowed aria2 JSON-RPC methods to the internal aria2 daemon. Use when managing large file downloads or checking download queues. Requires ARIA2_RPC_URL on the executing host (suggested http://127.0.0.1:6800/jsonrpc); unset returns NOT_CONFIGURED. A guessed default is not treated as configured. Unknown methods are rejected. Difference: handles direct file transfers rather than web scraping, media metadata (yt-dlp), or image galleries (gallery-dl).",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "method",
                            str_prop(
                                "Allowed aria2 JSON-RPC method, e.g. 'aria2.addUri', 'aria2.getGlobalStat', 'aria2.tellActive'. Unknown methods are rejected.",
                            ),
                        ),
                        (
                            "params_json",
                            str_prop(
                                "Optional raw JSON array string for RPC params (default '[]').",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("method".into())])),
            ]),
        ),
        tool_def(
            "download.gallery_dl",
            "Purpose: Run upstream gallery-dl CLI to inspect metadata JSON or download image galleries. Use when extracting collections from image-hosting sites. Available only where the gallery-dl program is installed; a missing program returns PROGRAM_NOT_FOUND. Difference: targets image galleries rather than video streams/subtitles (yt-dlp) or generic file downloads (aria2).",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target gallery URL.")),
                        (
                            "mode",
                            str_prop("Mode: 'dump_json' (default, --dump-json) or 'download'."),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "download.bolttorrent",
            "Purpose: Control a local BoltTorrent instance through its qBittorrent-compatible WebAPI v2 (/api/v2/). Supports status, list, add (magnet/torrent, paused by default so auto-download and seeding stay off unless paused=false), pause, resume, delete (task removal only by default; delete_files=true requires approve_delete_files=true), set_limits, preferences, set_save_path, and RSS management (rss_list, rss_add_feed, rss_remove, rss_rules). Requires BOLTTORRENT_URL on the executing host (loopback only unless BOLTTORRENT_ALLOW_REMOTE=1); unset returns NOT_CONFIGURED without fallback to another PC. Difference: handles BitTorrent downloads rather than direct HTTP/FTP transfers (aria2), media streams (yt-dlp), or image galleries (gallery-dl).",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "action",
                            str_prop("Allowed action: status, list, add, pause, resume, delete, set_limits, preferences, set_save_path, rss_list, rss_add_feed, rss_remove, rss_rules."),
                        ),
                        ("urls", str_prop("Magnet URI or torrent URL(s) (newline-separated) for action='add'.")),
                        ("torrent_path", str_prop("Local .torrent file path for action='add'.")),
                        ("savepath", str_prop("Save directory for action='add' or action='set_save_path'.")),
                        ("category", str_prop("Optional category for action='add' or action='list'.")),
                        ("filter", str_prop("Optional state filter for action='list' (all, downloading, seeding, completed, paused, stopped, active, inactive).")),
                        ("hashes", str_prop("Torrent hash(es) separated by '|' (or 'all') for pause, resume, delete, or per-torrent set_limits.")),
                        ("paused", obj([("type", Json::String("boolean".into())), ("description", Json::String("For action='add': start paused (default true; disables auto-download/seeding).".into()))])),
                        ("delete_files", obj([("type", Json::String("boolean".into())), ("description", Json::String("For action='delete': also delete downloaded files on disk (default false). Requires approve_delete_files=true.".into()))])),
                        ("approve_delete_files", obj([("type", Json::String("boolean".into())), ("description", Json::String("Explicit user approval required when delete_files=true.".into()))])),
                        ("dl_limit", int_prop("Download speed limit in bytes/sec (0 = unlimited) for action='set_limits'.")),
                        ("up_limit", int_prop("Upload speed limit in bytes/sec (0 = unlimited) for action='set_limits'.")),
                        ("feed_url", str_prop("RSS feed URL for action='rss_add_feed'.")),
                        ("feed_path", str_prop("RSS feed/folder path for action='rss_add_feed' or action='rss_remove'.")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("action".into())])),
            ]),
        ),
    ])
}

pub fn call_tool(name: &str, args: &Json) -> Result<Json, String> {
    let result = match dispatch_tool(name, args) {
        Ok(result) => result,
        Err(err) if err.starts_with("unknown tool:") || name.starts_with("search.apify") => {
            return Err(err);
        }
        Err(err) => validate::argument_failure(name, &err),
    };
    // Filter routed results after cache lookup and link recovery.
    let result = if name == "search.web" {
        web_results::present(args, result)
    } else {
        result
    };
    Ok(finalize_search_result(name, args, result))
}

fn finalize_search_result(name: &str, args: &Json, mut result: Json) -> Json {
    if !matches!(
        name,
        "search.web" | "search.searxng_cn" | "search.searxng_global"
    ) || result["ok"] != true
        || !result.get("results").is_some_and(Json::is_array)
    {
        return result;
    }
    let include_raw = args
        .get("include_raw")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    result["include_raw"] = Json::Bool(include_raw);
    let regular_fallback =
        result["fallback_used"] == true && result["engine_fallback_used"] != true;
    if !include_raw
        && !regular_fallback
        && let Some(map) = result.as_object_mut()
    {
        map.remove("raw_body");
    }
    if name == "search.web"
        && result["lexical_match"]["weak"] == true
        && result["lexical_match"]["matching_count"].as_u64() == Some(0)
    {
        result["valid_result_count"] = json!(0);
        result["low_relevance"] = json!(true);
    }
    result
}

fn dispatch_tool(name: &str, args: &Json) -> Result<Json, String> {
    if matches!(
        name,
        "search.web" | "search.searxng_cn" | "search.searxng_global"
    ) {
        optional_bool(args, "include_raw")?;
    }
    if env::var("JOONS_CONTRACT_PROBE").as_deref() == Ok("1") {
        return Ok(obj([
            ("ok", Json::Bool(true)),
            ("probe", Json::Bool(true)),
            ("tool", Json::String(name.into())),
            (
                "note",
                Json::String("isolated contract probe; no live program executed".into()),
            ),
        ]));
    }
    let timeout = env::var("JOONS_SEARCH_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30);

    if matches!(name, "fetch.jina" | "fetch.scrapling")
        && web_results::direct(req_str(args, "url")?).is_none()
    {
        return Ok(json!({
            "ok": false,
            "error_code": "BLOCKED_URL",
            "error": "url must be an absolute HTTP or HTTPS URL with a public domain"
        }));
    }

    match name {
        "search.guide" => {
            let guide = include_str!("../docs/routing.md");
            Ok(obj([
                ("ok", Json::Bool(true)),
                ("guide", Json::String(guide.into())),
                ("guide_revision", Json::String("search-horizon-1".into())),
                ("guide_chars", Json::from(guide.chars().count())),
            ]))
        }
        "search.web"
            if args["route"].as_str().unwrap_or("auto") == "auto"
                && args["target_region"] != "china"
                && env::home_dir().is_some_and(|p| {
                    p.join(".config/joons-search/local.json")
                        .try_exists()
                        .unwrap_or(true)
                }) =>
        {
            routed_with_budget(
                name,
                args,
                Duration::from_secs(45),
                true,
                |host, engine, remaining| {
                    dispatch_route(host, engine, args, timeout.min(remaining))
                },
            )
        }
        "search.web" => default_web(args, || {
            let mut page = routed(name, args, |host, engine, remaining| {
                dispatch_route(host, engine, args, timeout.min(remaining))
            })?;
            let begin = Instant::now();
            domestic_retry(args, &mut page, |a| {
                let base =
                    env::var("SEARXNG_GLOBAL_SEATTLE_URL").map_err(|_| "NO_ENGINE".to_owned())?;
                searx_once(&base, "searxng:seattle", a, 3)
            });
            page["elapsed_ms"] = json!(
                page["elapsed_ms"].as_u64().unwrap_or(0) + begin.elapsed().as_millis() as u64
            );
            Ok(page)
        }),
        "fetch.extract" => routed_with_budget(
            name,
            args,
            Duration::from_secs(45),
            true,
            |host, engine, remaining| dispatch_route(host, engine, args, timeout.min(remaining)),
        ),
        "search.semantic_scholar" => academic::call(SemanticScholar, args, timeout),
        "search.openalex" => academic::call(OpenAlex, args, timeout),
        "search.crossref" => academic::call(Crossref, args, timeout),
        "search.apify" | "search.apify_credits" | "search.apify_result" => {
            apify::call(name, args, timeout)
        }
        "search.perq" => {
            if let Err(payload) = validate::check_perq_filters(args) {
                return Ok(payload);
            }
            call_perq(args, timeout, "curl")
        }
        "search.searxng_cn" => {
            if let Err(payload) = validate::check_searx_filters(args, validate::SEARX_CN_ENGINES) {
                return Ok(payload);
            }
            let base =
                env::var("SEARXNG_CN_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
            call_searxng(&base, "searxng_cn", args, timeout)
        }
        "search.searxng_global" => {
            if let Err(payload) =
                validate::check_searx_filters(args, validate::SEARX_GLOBAL_ENGINES)
            {
                return Ok(payload);
            }
            let region = if args.get("region").is_some() {
                req_str(args, "region")?
            } else {
                "seattle"
            };
            let base = match region {
                "seattle" => env::var("SEARXNG_GLOBAL_SEATTLE_URL")
                    .or_else(|_| env::var("SEARXNG_GLOBAL_URL"))
                    .unwrap_or_else(|_| "http://127.0.0.1:8081".into()),
                "frankfurt" => env::var("SEARXNG_GLOBAL_FRANKFURT_URL")
                    .unwrap_or_else(|_| "http://127.0.0.1:8082".into()),
                "tokyo" => {
                    return match tokyo_endpoint() {
                        Ok(base) => searx_once(&base, "searxng_global:tokyo", args, timeout),
                        Err(code) => Ok(validate::argument_failure("search.searxng_global", code)),
                    };
                }
                other => {
                    return Ok(validate::invalid(
                        "region",
                        other,
                        &["seattle", "frankfurt", "tokyo"],
                    ));
                }
            };
            call_searxng(&base, &format!("searxng_global:{region}"), args, timeout)
        }
        "search.openserp" => {
            let engine = req_str(args, "engine")?;
            if let Err(payload) =
                validate::require_allowed("engine", engine, validate::OPENSERP_ENGINES)
            {
                return Ok(payload);
            }
            let text = optional_str(args, "text")?.ok_or("missing required argument 'text'")?;
            if args
                .get("limit")
                .is_some_and(|v| !matches!(v.as_u64(), Some(1..=100)))
            {
                return Err("limit must be an integer from 1 to 100".into());
            }
            if args.get("start").is_some_and(|v| v.as_u64().is_none()) {
                return Err("start must be a non-negative integer".into());
            }
            if args
                .get("extract")
                .is_some_and(|v| !matches!(v.as_u64(), Some(0..=5)))
            {
                return Err("extract must be an integer from 0 to 5".into());
            }
            if text.trim().is_empty() {
                return Err("empty query".into());
            }
            let lang = optional_str(args, "lang")?;
            let region = optional_str(args, "region")?;
            let base = match configured_base("OPENSERP_URL", "openserp", "http://127.0.0.1:7000") {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let recover = engine == "baidu"
                && ["lang", "region", "start", "extract"]
                    .iter()
                    .all(|k| args.get(k).is_none())
                && args["limit"].as_u64().unwrap_or(10) > 0;
            let mut qs = format!("text={}", json::url_encode(text));
            if recover {
                qs.push_str("&lang=zh-CN&region=cn");
            }
            append_opt_param(&mut qs, "lang", lang);
            append_opt_param(&mut qs, "region", region);
            let window = BingWindow::new(engine, args);
            if let Some(limit) = window.and_then(|p| p.prefix) {
                qs.push_str(&format!("&limit={limit}&start=0"));
            } else {
                append_opt_raw(&mut qs, "limit", args.get("limit"));
                append_opt_raw(&mut qs, "start", args.get("start"));
            }
            append_opt_raw(&mut qs, "extract", args.get("extract"));
            let url = format!(
                "{}/{}/search?{}",
                base.trim_end_matches('/'),
                json::url_encode(engine),
                qs
            );
            let start = Instant::now();
            let mut first = expect_body(http_result(
                "openserp",
                &url,
                "GET",
                &[],
                None,
                if recover { timeout.min(12) } else { timeout },
            )?)?;
            mark_openserp_results(&mut first);
            if !recover {
                if engine == "baidu" && args.get("limit").is_some() {
                    return Ok(filter_baidu(first, args, false));
                }
                return Ok(if let Some(window) = window {
                    window.present(first)
                } else {
                    first
                });
            }
            let mut out = recover_baidu(
                first,
                args,
                timeout
                    .saturating_sub(start.elapsed().as_secs() + 1)
                    .min(12),
            )?;
            out["elapsed_ms"] = json!(start.elapsed().as_millis());
            Ok(out)
        }
        "search.one_search" => {
            let bin = env::var("ONE_SEARCH_BIN").unwrap_or_else(|_| "one-search-mcp".into());
            let query = req_str(args, "query")?;
            let mut cmd_args = vec![query.to_string()];
            if let Some(engine) = optional_str(args, "engine")? {
                cmd_args.push("--engine".to_string());
                cmd_args.push(engine.to_string());
            }
            one_search_output(cli_result(
                "one-search-mcp",
                &bin,
                &cmd_args,
                Some(timeout),
            )?)
        }
        "fetch.trafilatura" => {
            let url = req_str(args, "url")?;
            if url.chars().count() > MAX_TRAFILATURA_URL_CHARS {
                return Err(format!(
                    "url must be at most {MAX_TRAFILATURA_URL_CHARS} characters"
                ));
            }
            let bin = env::var("TRAFILATURA_BIN").unwrap_or_else(|_| "trafilatura".into());
            let fmt = optional_str(args, "output_format")?.unwrap_or("markdown");
            let cmd_args = vec![
                "-u".to_string(),
                url.to_string(),
                "--output-format".to_string(),
                fmt.to_string(),
            ];
            let mut out = cli_result("trafilatura", &bin, &cmd_args, Some(timeout))?;
            bound_url_echo(&mut out, url);
            expect_stdout(out)
        }
        "fetch.firecrawl" => {
            let target_url = req_str(args, "url")?;
            let mode = match args.get("mode") {
                None => "scrape",
                Some(value) => value.as_str().ok_or("mode must be scrape or crawl")?,
            };
            let endpoint = match mode {
                "scrape" => "/v1/scrape",
                "crawl" => "/v1/crawl",
                other => {
                    return Err(format!(
                        "unsupported mode '{other}': use 'scrape' or 'crawl'"
                    ));
                }
            };
            let base = match configured_base("FIRECRAWL_URL", "firecrawl", "http://127.0.0.1:3002")
            {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let url = format!("{}{endpoint}", base.trim_end_matches('/'));
            let payload = obj([("url", Json::String(target_url.into()))]).to_string();
            let mut out = expect_body(http_result(
                "firecrawl",
                &url,
                "POST",
                &[("Content-Type", "application/json")],
                Some(&payload),
                timeout,
            )?)?;
            mark_firecrawl_target(&mut out);
            mark_submission(&mut out, mode);
            Ok(out)
        }
        "fetch.jina" => {
            let target_url = req_str(args, "url")?;
            let accept = if args.get("accept").is_some() {
                req_str(args, "accept")?
            } else {
                "text/plain"
            };
            if let Err(payload) = validate::require_allowed("accept", accept, validate::JINA_ACCEPT)
            {
                return Ok(payload);
            }
            // Host 8083 -> container 8081 in deploy/docker-compose.phase2.yml.
            // Host 8081 is Seattle SearXNG; defaulting there returned its 404.
            let base = match configured_base(
                "JINA_READER_URL",
                "jina-reader-oss",
                "http://127.0.0.1:8083",
            ) {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let url = format!("{}/{target_url}", base.trim_end_matches('/'));
            let mut out = expect_body(http_result(
                "jina-reader-oss",
                &url,
                "GET",
                &[("Accept", accept)],
                None,
                timeout,
            )?)?;
            mark_jina_target_error(&mut out);
            if accept == "application/json"
                && out["ok"] == true
                && out["raw_body"]
                    .as_str()
                    .and_then(|body| json::parse(body).ok())
                    .is_none()
            {
                out["ok"] = json!(false);
                out["error_code"] = json!("INVALID_RESPONSE");
                out["message"] = json!(
                    "jina-reader-oss returned a non-JSON response to an application/json request."
                );
            }
            Ok(out)
        }
        "fetch.crawl4ai" => {
            let target_url = req_str(args, "url")?;
            let endpoint = optional_str(args, "endpoint")?.unwrap_or("/crawl");
            if endpoint.bytes().any(|b| b.is_ascii_whitespace()) {
                return Ok(invalid_ascii_whitespace("endpoint"));
            }
            check_path(endpoint, "endpoint")?;
            let base = match configured_base("CRAWL4AI_URL", "crawl4ai", "http://127.0.0.1:11235") {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let url = format!("{}{endpoint}", base.trim_end_matches('/'));
            let payload = serde_json::json!({"urls": [target_url]}).to_string();
            let mut out = expect_body(http_result(
                "crawl4ai",
                &url,
                "POST",
                &[("Content-Type", "application/json")],
                Some(&payload),
                timeout,
            )?)?;
            mark_crawl_failure(&mut out);
            Ok(out)
        }
        "fetch.scrapling" => {
            let bin = env::var("SCRAPLING_BIN").unwrap_or_else(|_| "scrapling".into());
            let url = req_str(args, "url")?;
            let mode = optional_str(args, "mode")?.unwrap_or("get");
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let out_path = env::temp_dir().join(format!(
                "joons-scrapling-{}-{}.html",
                std::process::id(),
                stamp
            ));
            let cmd_args = vec![
                "extract".to_string(),
                mode.to_string(),
                url.to_string(),
                out_path.to_string_lossy().into_owned(),
            ];
            let mut res = cli_result("scrapling", &bin, &cmd_args, Some(timeout))?;
            if res["error_code"] == "TIMEOUT" {
                let _ = std::fs::remove_file(&out_path);
                return expect_stdout(res);
            }
            let file_content = std::fs::read_to_string(&out_path).ok();
            let _ = std::fs::remove_file(&out_path);
            if let Some(body) = file_content.filter(|s| !s.trim().is_empty()) {
                set_field(&mut res, "stdout", Json::String(body));
            }
            clip_cli_failure(&mut res);
            expect_stdout(res)
        }
        "feed.horizon" => {
            let action = req_str(args, "action")?;
            let profile = optional_str(args, "profile")?.unwrap_or("ai");
            let language = optional_str(args, "language")?.unwrap_or("ko");
            for (key, value, allowed) in [
                ("action", action, &["status", "run", "fetch", "search"][..]),
                (
                    "profile",
                    profile,
                    &["ai", "joons", "petro", "china", "business"],
                ),
                ("language", language, &["ko", "en", "zh"]),
            ] {
                if let Err(error) = validate::require_allowed(key, value, allowed) {
                    return Ok(error);
                }
            }
            let query = match action {
                "search" => req_str(args, "query")?,
                "fetch" => optional_str(args, "query")?.unwrap_or(""),
                _ if args.get("query").is_some() => {
                    return Err("query requires fetch or search".into());
                }
                _ => "",
            };
            let bin = env::var("HORIZON_BIN")
                .unwrap_or_else(|_| "/opt/joons-horizon/horizon-brief".into());
            let argv = [action, profile, language, query].map(String::from);
            let mut out = cli_result("horizon", &bin, &argv, (action != "run").then_some(timeout))?;
            if action == "fetch" && out["ok"] != true {
                let detail = format!(
                    "{} {}",
                    out["stderr"].as_str().unwrap_or(""),
                    out["stdout"].as_str().unwrap_or("")
                )
                .to_lowercase();
                let no_briefings = detail.contains("no_briefings_yet")
                    || detail.contains("briefing not found")
                        && !detail.contains("briefing_not_found");
                if no_briefings && query.trim().is_empty() {
                    out["ok"] = json!(true);
                    out["empty"] = json!(true);
                    out["items"] = json!([]);
                    out["message"] = json!(
                        "No Horizon briefing has been generated for this profile/language yet."
                    );
                    out["hint"] = json!(
                        "Generate the first briefing with feed.horizon action=run on JOONS-SEATTLE (requires approval)."
                    );
                } else if no_briefings || detail.contains("briefing_not_found") {
                    out["error_code"] = json!("BRIEFING_NOT_FOUND");
                    out["message"] = json!("Requested Horizon briefing run ID was not found.");
                }
            }
            if out["ok"] == false && out.get("error_code").is_none() {
                out["error_code"] = json!("PROGRAM_FAILED");
            }
            Ok(out)
        }
        "feed.rsshub" => {
            let route = req_str(args, "route")?;
            if route.bytes().any(|b| b.is_ascii_whitespace()) {
                return Ok(invalid_ascii_whitespace("route"));
            }
            check_path(route, "route")?;
            let format = optional_str(args, "format")?;
            if let Some(fmt) = format
                && let Err(payload) =
                    validate::require_allowed("format", fmt, validate::RSSHUB_FORMATS)
            {
                return Ok(payload);
            }
            let query = route.split_once('?').map_or("", |(_, q)| q);
            let mut formats =
                url::form_urlencoded::parse(query.as_bytes()).filter(|(key, _)| key == "format");
            let route_format = formats.next().map(|(_, value)| value);
            if route_format.is_some() && (format.is_some() || formats.next().is_some()) {
                return Err("format specified more than once; pass it in only one place".into());
            }
            if let Some(fmt) = route_format.as_deref()
                && let Err(payload) =
                    validate::require_allowed("format", fmt, validate::RSSHUB_FORMATS)
            {
                return Ok(payload);
            }
            let base = match configured_base("RSSHUB_URL", "rsshub", "http://127.0.0.1:1200") {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let mut url = format!("{}{route}", base.trim_end_matches('/'));
            if let Some(fmt) = format {
                let sep = if url.contains('?') { '&' } else { '?' };
                url.push(sep);
                url.push_str(&format!("format={}", json::url_encode(fmt)));
            }
            let mut out = expect_body(http_result("rsshub", &url, "GET", &[], None, timeout)?)?;
            if out["ok"] == true
                && !matches_feed_format(
                    out["raw_body"].as_str().unwrap_or_default(),
                    format.or(route_format.as_deref()),
                )
            {
                out["ok"] = json!(false);
                out["error_code"] = json!("INVALID_FEED");
            }
            Ok(out)
        }
        "cn.wechat" | "watch.changedetection" => {
            let path = req_str(args, "path")?;
            check_path(path, "path")?;
            let method = optional_str(args, "method")?.unwrap_or("GET");
            if !matches!(method, "GET" | "POST") {
                return Err("method must be GET or POST".into());
            }
            let body = optional_str(args, "body")?;
            if let Some(raw) = body {
                if method != "POST" {
                    return Err("body is only supported for POST".into());
                }
                json::parse(raw).map_err(|_| "body must be valid JSON")?;
            }
            let (service, base) = if name == "cn.wechat" {
                match configured_base(
                    "WECHAT_API_URL",
                    "wechat-download-api",
                    "http://127.0.0.1:8090",
                ) {
                    Ok(base) => ("wechat-download-api", base),
                    Err(payload) => return Ok(payload),
                }
            } else {
                match configured_base(
                    "CHANGEDETECTION_URL",
                    "changedetection.io",
                    "http://127.0.0.1:5000",
                ) {
                    Ok(base) => ("changedetection.io", base),
                    Err(payload) => return Ok(payload),
                }
            };
            let url = format!("{}{path}", base.trim_end_matches('/'));
            let headers: &[(&str, &str)] = if body.is_some() {
                &[("Content-Type", "application/json")]
            } else {
                &[]
            };
            http_result(service, &url, method, headers, body, timeout)
        }
        "archive.archivebox" => {
            let bin = env::var("ARCHIVEBOX_BIN").unwrap_or_else(|_| "archivebox".into());
            let action = req_str(args, "action")?;
            let cmd_args = match action {
                "add" => {
                    let url = req_str(args, "url")?;
                    // Do not let URL normalization turn a missing authority into a host.
                    if url.chars().any(|c| c.is_whitespace() || c.is_control())
                        || url.contains('\\')
                        || !url.split_once("://").is_some_and(|(scheme, rest)| {
                            (scheme.eq_ignore_ascii_case("http")
                                || scheme.eq_ignore_ascii_case("https"))
                                && !rest.starts_with('/')
                        })
                        || !url::Url::parse(url).is_ok_and(|u| u.has_host())
                    {
                        return Err("url must be an absolute HTTP or HTTPS URL with a host".into());
                    }
                    vec!["add".to_string(), url.to_string()]
                }
                "list" | "status" if args.get("url").is_some() => {
                    return Err("url is only supported for action add".into());
                }
                "list" => vec!["list".to_string()],
                "status" => vec!["status".to_string()],
                other => {
                    return Ok(validate::invalid(
                        "action",
                        other,
                        &["add", "list", "status"],
                    ));
                }
            };
            let deadline = matches!(action, "list" | "status").then_some(timeout);
            cli_result("archivebox", &bin, &cmd_args, deadline)
        }
        "media.ytdlp" => {
            let bin = env::var("YTDLP_BIN").unwrap_or_else(|_| "yt-dlp".into());
            let url = req_str(args, "url")?;
            let mode = optional_str(args, "mode")?.unwrap_or("info");
            let mut cmd_args = match mode {
                "info" => vec![
                    "--dump-single-json".to_string(),
                    "--skip-download".to_string(),
                ],
                "subs" => vec!["--list-subs".to_string(), "--skip-download".to_string()],
                other => return Err(format!("unsupported mode '{other}': use 'info' or 'subs'")),
            };
            match optional_str(args, "scope")? {
                Some("single") => cmd_args.push("--no-playlist".to_string()),
                Some("playlist") => cmd_args.push("--yes-playlist".to_string()),
                Some(other) => {
                    return Err(format!(
                        "unsupported scope '{other}': use 'single' or 'playlist'"
                    ));
                }
                None => {}
            }
            cmd_args.push(url.to_string());
            let mut out = cli_result("yt-dlp", &bin, &cmd_args, Some(timeout))?;
            clip_cli_failure(&mut out);
            Ok(out)
        }
        "download.aria2" => {
            let method = req_str(args, "method")?;
            if let Err(payload) =
                validate::require_allowed("method", method, validate::ARIA2_METHODS)
            {
                return Ok(payload);
            }
            let params_raw = optional_str(args, "params_json")?.unwrap_or("[]");
            let params =
                json::parse(params_raw).map_err(|e| format!("invalid params_json: {e}"))?;
            if !params.is_array() {
                return Err("params_json must encode an array".into());
            }
            let base =
                match configured_base("ARIA2_RPC_URL", "aria2", "http://127.0.0.1:6800/jsonrpc") {
                    Ok(base) => base,
                    Err(payload) => return Ok(payload),
                };
            let payload = obj([
                ("jsonrpc", Json::String("2.0".into())),
                ("id", Json::String("joons-search".into())),
                ("method", Json::String(method.into())),
                ("params", params),
            ])
            .to_string();
            let mut out = http_result(
                "aria2",
                &base,
                "POST",
                &[("Content-Type", "application/json")],
                Some(&payload),
                timeout,
            )?;
            check_rpc_reply(&mut out);
            Ok(out)
        }
        "download.gallery_dl" => {
            let bin = env::var("GALLERY_DL_BIN").unwrap_or_else(|_| "gallery-dl".into());
            let url = req_str(args, "url")?;
            let mode = optional_str(args, "mode")?.unwrap_or("dump_json");
            let cmd_args = match mode {
                "dump_json" => vec!["--dump-json".to_string(), url.to_string()],
                "download" => vec![url.to_string()],
                other => {
                    return Err(format!(
                        "unsupported mode '{other}': use 'dump_json' or 'download'"
                    ));
                }
            };
            let deadline = (mode == "dump_json").then_some(timeout);
            let mut out = cli_result("gallery-dl", &bin, &cmd_args, deadline)?;
            if mode == "dump_json" {
                check_gallery_dl_dump(&mut out);
            }
            Ok(out)
        }
        "download.bolttorrent" => bolttorrent_call(args, timeout),
        other => Err(format!("unknown tool: {other}")),
    }
}

fn route_tool(search: bool) -> Json {
    let (name, key, desc) = if search {
        (
            "search.web",
            "query",
            "Routed SearXNG search. On success, parsed results are returned and raw_body is omitted unless include_raw=true. Set target_region=china for Chinese sources. Use site: for host restrictions. Check valid_result_count against upstream_result_count and inspect result_quality for exclusions, repaired URLs and original indices, including route=tokyo. Each attempt reports unresponsive_engines. Check engine_status for contributing and suspended engines. source_checks.github_title_conflicts lists zero-based GitHub title and URL mismatches omitted from the preview. result_sources follows raw result order with representative engine and upstream engines array (multiple engines for one URL are not independent sources); publishedDate is the source publication date or null, not the market date. Never merges results.",
        )
    } else {
        (
            "fetch.extract",
            "url",
            "Preferred public article extractor. WeChat and Chinese domains go to Shanghai's checked direct worker first. Read structuredContent or its text JSON mirror. Check ok, partial and raw_body. Compressed .xml.gz files are unsupported. Global sitemap XML returns one loc per line in raw_body with loc_count. Direct PDF links may use Poppler or OCR. Check ocr_used. Unsupported raw PDF responses include source_url. Photo posts return captions only, without image text verification. See coverage for length units.",
        )
    };
    let mut schema = json!({
        "type":"object", "required":[key], "additionalProperties":false,
        "properties":{
            (key):{"type":"string","minLength":1},
            "target_region":{"type":"string","enum":["auto","china","global"]},
            "route":{
                "type":"string",
                "description":if search {
                    "Choose the first host and use fallback=deny to pin it. tokyo requires target_pc=JOONS-TOKYO and always stays local. Omit fallback or use deny."
                } else {
                    "Choose the first checked host and use fallback=deny to pin it. local selects workstation HTML extraction with no SSH, fallback or exit attestation. Requires a configured Node executable and Trafilatura. See search.guide."
                },
                "enum":["auto","cn_shanghai","shanghai","seattle","frankfurt",if search { "tokyo" } else { "local" }]
            },
            "egress_require":{"type":"string","enum":if search { json!(["auto","global"]) } else { json!(["auto","cn_direct","global"]) }},
            "fallback":{"type":"string","enum":["allow","deny"]}
        }
    });
    if search {
        schema["properties"]["min_results"] = json!({"type":"integer","minimum":1,"description":"Sufficiency threshold (default 1). Falling short may trigger allowed fallback. It neither caps nor guarantees the count. Check result_count and partial. Routes are never merged."});
        schema["properties"]["include_raw"] = json!({"type":"boolean","default":false,"description":"Set true to include raw_body on a successful parsed result. Default false omits raw_body; errors and unparsable replies retain it."});
    }
    tool_def(name, desc, schema)
}

fn china_domain(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    [
        "cn",
        "xn--fiqs8s",
        "xn--fiqz9s",
        "qq.com",
        "weixin.com",
        "wechat.com",
        "baidu.com",
        "sogou.com",
        "360.com",
        "so.com",
        "163.com",
        "100ppi.com",
        "sohu.com",
        "sina.com",
        "weibo.com",
        "zhihu.com",
        "bilibili.com",
        "taobao.com",
        "jd.com",
        "xinhuanet.com",
        "chinanews.com",
        "thepaper.cn",
        "toutiao.com",
        "ifeng.com",
        "cctv.com",
        "caixin.com",
        "yicai.com",
        "guancha.cn",
    ]
    .iter()
    .any(|suffix| host == *suffix || host.strip_suffix(suffix).is_some_and(|p| p.ends_with('.')))
}

fn routed(
    name: &str,
    args: &Json,
    dispatch: impl FnMut(&'static str, &'static str, u64) -> Json,
) -> Result<Json, String> {
    routed_with_budget(name, args, Duration::from_secs(45), false, dispatch)
}

// Lexical hint only. Do not rewrite queries, filter results, or imply factual accuracy.
fn link_matches(query: &str, output: &Json) -> Option<Json> {
    let lower = query.to_lowercase();
    let terms = lower
        .split_whitespace()
        .filter(|t| !t.contains(':'))
        .flat_map(|t| t.split(|c: char| !c.is_alphanumeric()))
        .filter(|t| t.len() >= 3 && t.chars().any(char::is_alphabetic))
        .take(32)
        .collect::<std::collections::BTreeSet<_>>();
    if terms.is_empty() || (terms.len() == 1 && terms.first()?.chars().count() == 1) {
        return None;
    }
    let raw: Json = serde_json::from_str(output["raw_body"].as_str()?).ok()?;
    let rows = raw["results"].as_array()?;
    if rows.is_empty() {
        return None;
    }
    let years = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() == 4 && t.parse::<u16>().is_ok_and(|n| (1900..=2099).contains(&n)))
        .take(8)
        .collect::<Vec<_>>();
    let quoted = result_hints::phrases(&lower);
    let mut year_hits = 0;
    let mut scores = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let title = row["title"].as_str().unwrap_or("").to_lowercase();
        let text = format!("{} {}", title, row["content"].as_str().unwrap_or("")).to_lowercase();
        let tokenize = |s: &str| {
            s.split(|c: char| !c.is_alphanumeric())
                .map(str::to_owned)
                .collect::<std::collections::HashSet<_>>()
        };
        let words = tokenize(&text);
        let titles = tokenize(&title);
        let mut matches = 0;
        let mut title_matches = 0;
        for &term in &terms {
            let unsegmented = term
                .chars()
                .any(|c| matches!(c,'一'..='鿿'|'ぁ'..='ヿ'|'가'..='힣'));
            if words.contains(term) || (unsegmented && text.contains(term)) {
                matches += 1;
            }
            if titles.contains(term) || (unsegmented && title.contains(term)) {
                title_matches += 1;
            }
        }
        if matches >= terms.len().min(2) {
            let in_title = years.iter().any(|y| titles.contains(*y));
            let dated = years.iter().any(|y| words.contains(*y));
            year_hits += usize::from(dated);
            scores.push((
                std::cmp::Reverse((
                    in_title,
                    dated,
                    result_hints::phrase_hits(&quoted, &title),
                    matches + title_matches,
                )),
                i,
            ));
        }
    }
    scores.sort_unstable();
    let indices: Vec<_> = scores.iter().map(|(_, i)| *i).collect();
    // Lexical counts and grade remain comparable across routes. Exclude
    // conflicting source identities only from the recommendation preview.
    let preview: Vec<_> = indices
        .iter()
        .filter(|&&i| result_hints::github_agrees(&rows[i]) != Some(false))
        .take(5)
        .map(|&i| {
            let title: String = rows[i]["title"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(160)
                .collect();
            json!({"index":i,"title":title,"engine":rows[i]["engine"]})
        })
        .collect();
    Some(
        json!({"year_missing":!years.is_empty() && year_hits==0,"year_match_count":year_hits,"query_years":years,"matching_count":indices.len(),"indices":indices,"top_matches":preview,"term_count":terms.len(),"weak":indices.is_empty()}),
    )
}

fn local_route(route: &str, china: bool) -> bool {
    route == "auto" && !china
}

fn browser_error(data: &Json) -> &'static str {
    match data["failures"][0][1].as_str() {
        Some("TIMEOUT") => "LOCAL_BROWSER_TIMEOUT",
        Some("HTTP_403" | "HTTP_429") => "LOCAL_PROVIDER_RESTRICTED",
        Some("BROWSER_ERROR") => "LOCAL_BROWSER_FAILED",
        Some("NO_VERIFIED_LINKS") => "NO_LOCAL_RESULTS",
        _ => "LOCAL_PROVIDER_FAILED",
    }
}
#[test]
fn browser_failure_is_not_an_empty_search() {
    for (code, expected) in [
        ("TIMEOUT", "LOCAL_BROWSER_TIMEOUT"),
        ("HTTP_429", "LOCAL_PROVIDER_RESTRICTED"),
        ("NO_VERIFIED_LINKS", "NO_LOCAL_RESULTS"),
    ] {
        assert_eq!(
            browser_error(&json!({"failures":[["naver",code]]})),
            expected
        );
    }
}

fn browser_search(config: &Json, query: &str, minimum: u64) -> Json {
    let started = Instant::now();
    let err = |code: &str| json!({"ok":false,"error_code":code,"transport_stage":"LOCAL_BROWSER","elapsed_ms":started.elapsed().as_millis()});
    let path = |key: &str| {
        config[key]
            .as_str()
            .map(std::path::Path::new)
            .filter(|p| p.is_absolute())
    };
    let (Some(node), Some(pw)) = (path("node"), path("playwright")) else {
        return err("LOCAL_BROWSER_CONFIG");
    };
    if query.len() > 4096 {
        return err("QUERY_TOO_LONG");
    }
    let Ok(mut child) = background_sync(node)
        .args(["-e", include_str!("local-browser.cjs")])
        .arg(pw)
        .arg(if config["korean_engine"] == "naver" {
            "naver"
        } else {
            "bing"
        })
        .env_clear()
        .envs(
            [
                "HOME",
                "PATH",
                "TMP",
                "TEMP",
                "TMPDIR",
                "SystemRoot",
                "WINDIR",
                "USERPROFILE",
                "APPDATA",
                "LOCALAPPDATA",
                "LANG",
                "XDG_CACHE_HOME",
            ]
            .into_iter()
            .filter_map(|k| env::var_os(k).map(|v| (k, v))),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return err("LOCAL_BROWSER_UNAVAILABLE");
    };
    if child
        .stdin
        .take()
        .unwrap()
        .write_all(query.as_bytes())
        .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return err("BROWSER_INPUT_FAILED");
    }
    let Ok(out) = child.wait_with_output() else {
        return err("LOCAL_BROWSER_FAILED");
    };
    let Ok(data) = serde_json::from_slice::<Json>(&out.stdout) else {
        return err("LOCAL_BROWSER_FAILED");
    };
    let count = data["results"].as_array().map_or(0, Vec::len);
    if !out.status.success() || count == 0 {
        let mut r = err(browser_error(&data));
        r["actual_host"] = json!("local");
        r["actual_engine"] = data["failures"][0][0].clone();
        r["failures"] = data["failures"].clone();
        return r;
    }
    let urls: Vec<_> = data["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| &x["url"])
        .collect();
    json!({"ok":true,"actual_host":"local","engine":data["engine"],"actual_engine":data["engine"],"provider":"playwright","transport_stage":"LOCAL_BROWSER","target_region":"global","partial":(count as u64)<minimum,"result_count":count,"raw_body":data.to_string(),"destination_urls":urls,"fallback_used":false,"elapsed_ms":started.elapsed().as_millis()})
}

fn routed_with_budget(
    name: &str,
    args: &Json,
    budget: Duration,
    use_local: bool,
    mut dispatch: impl FnMut(&'static str, &'static str, u64) -> Json,
) -> Result<Json, String> {
    let search = name == "search.web";
    let schema = route_tool(search);
    let fields = &schema["inputSchema"]["properties"];
    for (key, value) in args.as_object().ok_or("expected arguments")? {
        if fields.get(key).is_none()
            || fields[key]["enum"]
                .as_array()
                .is_some_and(|v| !v.contains(value))
        {
            return Err(format!("invalid routing argument: {key}"));
        }
    }
    let minimum = match args.get("min_results") {
        None => 1,
        Some(n) => n.as_u64().filter(|v| *v > 0).ok_or("invalid min_results")?,
    };
    let china = if search {
        let q = req_str(args, "query")?;
        q.split_whitespace().any(|part| {
            let site = part.strip_prefix("site:").map(|h| format!("https://{h}"));
            url::Url::parse(site.as_deref().unwrap_or(part))
                .ok()
                .is_some_and(|u| u.domain().is_some_and(china_domain))
        })
    } else {
        let u = url::Url::parse(req_str(args, "url")?).map_err(|_| "invalid URL")?;
        if !matches!(u.scheme(), "http" | "https")
            || !u.username().is_empty()
            || u.password().is_some()
            || u.port().is_some()
            || u.domain()
                .is_none_or(|h| !h.contains('.') || h.ends_with(".localhost"))
        {
            return Err(
                "expected a public HTTP(S) domain without credentials or a custom port".into(),
            );
        }
        china_domain(u.domain().unwrap())
    };
    let route = args["route"].as_str().unwrap_or("auto");
    let exit = args["egress_require"].as_str().unwrap_or("auto");
    let region = args["target_region"].as_str().unwrap_or("auto");
    if !search
        && (use_local || route == "local")
        && let Some(out) = local_extract::select(args, route, china, budget)?
    {
        return Ok(out);
    }
    let prefer_cn = region == "china" || (region == "auto" && china);
    let first = match route {
        "cn_shanghai" | "shanghai" => "shanghai",
        "frankfurt" => "frankfurt",
        "tokyo" if args["fallback"] == "allow" || region == "china" => {
            return Ok(validate::argument_failure(
                "search.web",
                "tokyo requires a global search without fallback",
            ));
        }
        "tokyo" => "tokyo",
        "seattle" => "seattle",
        _ if exit == "cn_direct" || (exit == "auto" && prefer_cn) => "shanghai",
        _ => "seattle",
    };
    if (exit == "cn_direct" && first != "shanghai") || (exit == "global" && first == "shanghai") {
        return Err("route conflicts with egress_require".into());
    }
    if search && exit == "cn_direct" {
        return Err(
            "SearXNG cannot attest a direct connection; cn_direct requires fetch.extract".into(),
        );
    }
    if use_local
        && search
        && local_route(route, first == "shanghai")
        && let Some(home) = env::home_dir()
    {
        let cfg = home.join(".config/joons-search/local.json");
        match std::fs::read(cfg) {
            Ok(bytes) => {
                return Ok(browser_search(
                    &serde_json::from_slice(&bytes).unwrap_or(Json::Null),
                    req_str(args, "query")?,
                    minimum,
                ));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Ok(json!({"ok":false,"error_code":"LOCAL_BROWSER_CONFIG"}));
            }
            _ => return Ok(json!({"ok":false,"error_code":"LOCAL_BROWSER_CONFIG"})),
        }
    }
    let deny = first == "tokyo" || args["fallback"] == "deny" || exit == "cn_direct";
    let mut hosts = vec![first];
    if !deny {
        for host in ["seattle", "frankfurt"] {
            if host != first {
                hosts.push(host);
            }
        }
    }
    let start = Instant::now();
    let pdf_hosts = env::var("JOONS_POPPLER_HOSTS").unwrap_or_default();
    let pdf = !search
        && args["url"]
            .as_str()
            .and_then(|s| url::Url::parse(s).ok())
            .is_some_and(|u| u.path().to_ascii_lowercase().ends_with(".pdf"));
    if !search
        && args["url"]
            .as_str()
            .and_then(|s| url::Url::parse(s).ok())
            .is_some_and(|u| u.path().to_ascii_lowercase().ends_with(".xml.gz"))
    {
        return Ok(
            json!({"ok":false,"error_code":"UNSUPPORTED_MEDIA_TYPE","error":"Compressed XML is not supported. Supply uncompressed sitemap XML.","attempts":[],"fallback_used":false}),
        );
    }
    let sitemap = !search
        && args["url"]
            .as_str()
            .and_then(|s| url::Url::parse(s).ok())
            .is_some_and(|u| {
                let path = u.path().to_ascii_lowercase();
                path.ends_with(".xml") && path.contains("sitemap")
            });
    let mut attempts = Vec::new();
    let mut selected = Json::Null;
    let mut selected_score = (0, 0, 0);
    let total = hosts.len();
    for (index, host) in hosts.into_iter().enumerate() {
        let engine = if search {
            "searxng"
        } else if pdf && host != "shanghai" && pdf_hosts.split(',').any(|h| h.trim() == host) {
            "poppler"
        } else if sitemap && host != "shanghai" {
            "sitemap"
        } else if index == 1 {
            "trafilatura"
        } else {
            "direct_extract"
        };
        let remaining_dur = budget.checked_sub(start.elapsed());
        let remaining = remaining_dur
            .filter(|d| !d.is_zero())
            .map(|d| d.as_secs().max(1))
            .unwrap_or(0);
        if remaining == 0 {
            attempts.push(json!({
                "requested_host": host,
                "actual_host": Json::Null,
                "exit": Json::Null,
                "host_state": Json::Null,
                "engine": engine,
                "error_code": "BUDGET_EXHAUSTED",
                "skipped": true,
                "skip_reason": "total_time_budget_exhausted",
                "elapsed_ms": 0,
                "ok": false,
                "partial": false,
                "fallback": !attempts.is_empty(),
                "attempt": attempts.len() + 1
            }));
            continue;
        }
        let begin = Instant::now();
        let mut output = dispatch(host, engine, remaining.div_ceil((total - index) as u64));
        if !search
            && output["raw_body"].as_str().is_some_and(|body| {
                body.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                    .starts_with("%PDF-")
            })
        {
            output["raw_body"] = Json::Null;
            output["ok"] = json!(false);
            output["body_status"] = json!("unsupported_media_type");
            output["error_code"] = json!("UNSUPPORTED_MEDIA_TYPE");
            output["media_type"] = json!("application/pdf");
            output["source_url"] = args["url"].clone();
            output["returned_chars"] = json!(0);
            output["partial"] = json!(false);
        }
        if output["engine"].is_null() {
            output["engine"] = json!(engine);
        }
        let ok = output["ok"] == true;
        let count = output["result_count"].as_u64().unwrap_or(0);
        if search
            && ok
            && let Some(hint) = link_matches(args["query"].as_str().unwrap_or_default(), &output)
        {
            output["lexical_match"] = hint;
        }
        let measured = if search && !deny {
            web_results::route_score(args, &output, first == "shanghai" || region == "china")
        } else {
            None
        };
        let score = measured.unwrap_or_else(|| {
            (
                output["lexical_match"]["year_match_count"]
                    .as_u64()
                    .unwrap_or(0),
                output["lexical_match"]["matching_count"]
                    .as_u64()
                    .unwrap_or(0),
                count,
            )
        });
        let undated = output["lexical_match"]["year_missing"] == true
            || measured.is_some()
                && score.0 == 0
                && output["lexical_match"]["year_match_count"]
                    .as_u64()
                    .unwrap_or(0)
                    > 0;
        let weak = output["lexical_match"]["weak"] == true
            || undated
            || measured.is_some() && score.1 == 0 && output["lexical_match"].is_object();
        let short = search && ok && (score.2 < minimum || measured.is_some() && score.2 == 0);
        let partial = weak || short || output["partial"] == true;
        let code = if short {
            json!("INSUFFICIENT_RESULTS")
        } else if undated {
            json!("QUERY_YEAR_UNCONFIRMED")
        } else if weak {
            json!("LOW_KEYWORD_OVERLAP")
        } else if partial && ok {
            json!("PARTIAL")
        } else {
            output["error_code"].clone()
        };
        let complete = ok && !partial;
        // An engine warning need not send a full page of results to another region.
        let enough_links = search
            && ok
            && !short
            && !weak
            && score.2 >= 10
            && output["unresponsive_engines"]
                .as_array()
                .is_some_and(|a| !a.is_empty());
        let mut attempt = json!({
            "requested_host":host,"actual_host":output["actual_host"],"exit":output["exit"],
            "host_state":output["host_state"],"engine":output["engine"],"error_code":code,
            "extraction":output["extraction"],
            "result_count":output["result_count"],"body_status":output["body_status"],
            "transport_stage":output["transport_stage"],"deadline_s":remaining.div_ceil((total-index) as u64),
            "worker_egress":output["worker_egress"],"detail":output["detail"],
            "elapsed_ms":begin.elapsed().as_millis(),"upstream_elapsed_ms":output["elapsed_ms"].clone(),"ok":ok,"partial":partial,
            "fallback":!attempts.is_empty(),"attempt":attempts.len()+1
        });
        if search {
            attempt["matching_count"] = output["lexical_match"]["matching_count"].clone();
            if let Some((years, matches, visible)) = measured {
                attempt["valid_result_count"] = json!(visible);
                attempt["valid_matching_count"] = json!(matches);
                attempt["valid_year_match_count"] = json!(years);
            }
            attempt["unresponsive_engines"] = output["unresponsive_engines"].clone();
            if let Some(ac) = output.get("answer_count") {
                attempt["answer_count"] = ac.clone();
                attempt["has_answers"] = json!(ac.as_u64().unwrap_or(0) > 0);
            }
            if let Some(ans) = output
                .get("answers")
                .filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
            {
                attempt["answers"] = ans.clone();
            }
        }
        if let Some(ups) = output.get("upstream_body_status") {
            attempt["upstream_body_status"] = ups.clone();
        }
        if let Some(pcs) = output.get("post_check_status") {
            attempt["post_check_status"] = pcs.clone();
        }
        if let Some(conflict) = output.get("upstream_status_conflict") {
            attempt["upstream_status_conflict"] = conflict.clone();
        }
        if !search && !ok && code == "HTTP_410" && output["http_status"].is_null() {
            output["http_status"] = json!(410);
        }
        let origin_gone = !search && output["http_status"] == 410;
        attempts.push(attempt);
        if complete || selected["ok"] != true || (search && ok && score > selected_score) {
            selected_score = score;
            output["partial"] = json!(partial);
            selected = output;
        }
        if complete
            || code == "UNSUPPORTED_MEDIA_TYPE"
            || (!search && code == "UNSUPPORTED_CONTENT_TYPE")
            || enough_links
            || origin_gone
            || matches!(
                code.as_str(),
                Some(
                    "LOGIN"
                        | "LOGIN_REQUIRED"
                        | "CAPTCHA"
                        | "WECHAT_WALL"
                        | "ACCESS_RESTRICTED"
                        | "PAYWALL"
                        | "BLOCKED_URL"
                        | "BUDGET_REST"
                )
            )
        {
            break;
        }
    }
    if selected.is_null() {
        selected = json!({"ok": false, "error_code": "TIMEOUT", "partial": false});
    }
    selected["requested_target_region"] = json!(region);
    selected["requested_route"] = json!(route);
    selected["target_region"] = json!(if first == "shanghai" {
        "china"
    } else {
        "global"
    });
    selected["fallback_used"] = json!(
        attempts
            .iter()
            .filter(|a| a["skipped"] != true)
            .nth(1)
            .is_some()
            || selected["engine_fallback_used"] == true
    );
    selected["attempts"] = Json::Array(attempts);
    if let Some(upstream_ms) = selected.get("elapsed_ms").cloned() {
        selected["upstream_elapsed_ms"] = upstream_ms;
    }
    selected["elapsed_ms"] = json!(start.elapsed().as_millis());
    Ok(selected)
}

fn transport_preload() -> &'static str {
    use std::fmt::Write;
    static ENCODED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ENCODED.get_or_init(|| {
        let source = include_str!("transport.mjs");
        let mut data = String::with_capacity(source.len() * 3);
        for byte in source.bytes() {
            write!(data, "%{byte:02X}").expect("writing to String");
        }
        data
    })
}

#[test]
fn transport_preload_preserves_every_source_byte() {
    let preload = transport_preload();
    assert_eq!(preload.len(), include_bytes!("transport.mjs").len() * 3);
    for (encoded, byte) in preload
        .as_bytes()
        .as_chunks::<3>()
        .0
        .iter()
        .zip(include_bytes!("transport.mjs"))
    {
        assert_eq!(encoded, format!("%{byte:02X}").as_bytes());
    }
}

// A Tokyo query belongs to this worker. Never inherit the global URL or use an SSH alias.
fn tokyo_endpoint() -> Result<String, &'static str> {
    if env::var("JOONS_SEARCH_LOCAL_HOST").as_deref() != Ok("tokyo") {
        return Err("TOKYO_LOCAL_WORKER_REQUIRED");
    }
    let base = env::var("SEARXNG_GLOBAL_TOKYO_URL").map_err(|_| "TOKYO_NOT_CONFIGURED")?;
    let port = base
        .trim_end_matches('/')
        .strip_prefix("http://127.0.0.1:")
        .and_then(|port| port.parse::<std::num::NonZeroU16>().ok())
        .ok_or("TOKYO_LOOPBACK_REQUIRED")?;
    Ok(format!("http://127.0.0.1:{port}"))
}

fn dispatch_route(host: &str, engine: &str, args: &Json, seconds: u64) -> Json {
    let search = engine == "searxng";
    let cn = host == "shanghai";
    let tokyo = if host == "tokyo" {
        match tokyo_endpoint() {
            Ok(base) => Some(base),
            Err(code) => return json!({"ok":false,"engine":engine,"error_code":code}),
        }
    } else {
        None
    };
    // A route needs its own configured endpoint. Do not open an SSH session
    // to check egress for a request that cannot run on this worker.
    let endpoint = if search && tokyo.is_none() {
        let key = match host {
            "shanghai" => "SEARXNG_CN_URL",
            "seattle" => "SEARXNG_GLOBAL_SEATTLE_URL",
            "frankfurt" => "SEARXNG_GLOBAL_FRANKFURT_URL",
            _ => return json!({"ok":false,"engine":engine,"error_code":"NOT_CONFIGURED"}),
        };
        let Some(base) = env::var(key).ok().filter(|s| !s.trim().is_empty()) else {
            return json!({"ok":false,"engine":engine,"error_code":"NOT_CONFIGURED",
                "transport_stage":"CONFIGURATION","detail":format!("{key} is not configured on this worker.")});
        };
        Some(base)
    } else {
        None
    };
    let mut report = json!({"engine":engine});
    let started = Instant::now();
    let time_left = || Duration::from_secs(seconds).saturating_sub(started.elapsed());
    let mut command = "joons-check local --json && joons-check ip --json".to_owned();
    if matches!(engine, "sitemap" | "poppler") {
        command.push_str(" && exec node --max-old-space-size=200 --input-type=module -e '");
        let worker = if engine == "poppler" {
            include_str!("pdf.mjs")
        } else {
            include_str!("sitemap.mjs")
        };
        command.push_str(&worker.replace(char::from(39), "'\\''"));
        command.push('\'');
    } else if engine == "trafilatura" {
        command.push_str(
            r#" && exec node --input-type=module -e '
import {fetchText} from "/opt/joons-search/node/src/core/http.mjs";
import {externalForwardBlock} from "/opt/joons-search/node/src/core/netpolicy.mjs";
import {spawnSync} from "node:child_process";
import {createInterface} from "node:readline";
for await (const line of createInterface({input:process.stdin})) {
    const {url,timeoutMs}=JSON.parse(line);
    const page=externalForwardBlock(url) ? {reason:"BLOCKED_URL"} :
        await fetchText(url,{publicOnly:true,retries:0,timeoutMs});
    if (!page.ok) console.log(JSON.stringify({ok:false,error_code:page.reason || "FETCH_FAILED"}));
    else {
        const r=spawnSync("trafilatura",["--markdown"],{input:page.text,encoding:"utf8"});
        console.log(JSON.stringify(r.status===0 ? {ok:true,raw_body:r.stdout} :
            {ok:false,error_code:"EXTRACT_FAILED"}));
    }
    break;
}
'"#,
        );
    } else if !search {
        let profile = if cn { "JS_EGRESS_ID=cn_shanghai" } else { "" };
        let worker = if cn {
            "/opt/joons-search/releases/j3-wechat-261221"
        } else {
            "/opt/joons-search/node"
        };
        command.push_str(&format!(" && exec env JS_LOCAL=off {profile} node --max-old-space-size=200 {worker}/src/remote/node-stdio.mjs"));
    }
    // Shanghai permits only the fixed direct-worker command. An inline preload
    // is rejected before the worker starts, even when the worker is executable.
    let fixed_worker = cn && engine == "direct_extract";
    if !search && !fixed_worker && !matches!(engine, "poppler" | "sitemap") {
        let preload = transport_preload();
        command = command.replacen(
            " node ",
            &format!(" node --import=data:text/javascript,{preload} "),
            1,
        );
    }
    let command = format!(
        "timeout {}s sh -c '{}'",
        seconds.max(1),
        command.replace('\'', "'\\''")
    );
    let mut cmd = if tokyo.is_some() || env::var("JOONS_SEARCH_LOCAL_HOST").as_deref() == Ok(host) {
        let mut c = background_sync("sh");
        c.args(["-c", &command]);
        c
    } else {
        let (key, alias) = match host {
            "shanghai" => ("JOONS_SHANGHAI_SSH", "aliyun-sh"),
            "seattle" => ("JOONS_SEATTLE_SSH", "contabo-us"),
            "frankfurt" => ("JOONS_FRANKFURT_SSH", "prepaid-fra"),
            _ => return json!({"ok": false, "error_code": "NOT_CONFIGURED", "engine": engine}),
        };
        let mut c = background_sync("ssh");
        c.args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "ConnectTimeout=5",
            "-o",
            "ServerAliveInterval=5",
            "-o",
            "ServerAliveCountMax=2",
            "--",
            &env::var(key).unwrap_or_else(|_| alias.into()),
            &command,
        ]);
        c
    };
    let Ok(mut child) = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        report["ok"] = json!(false);
        report["error_code"] = json!("RUNNER_UNAVAILABLE");
        return report;
    };
    // The remote timeout only starts after SSH connects. A local deadline
    // also covers a stalled handshake, partial lines and a delayed exit.
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    let (tx, lines) = sync_channel(1);
    let pipe = child.stdout.take().unwrap();
    if std::thread::Builder::new()
        .spawn(move || {
            for line in BufReader::new(pipe).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        })
        .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return json!({"ok":false,"engine":engine,"error_code":"RUNNER_UNAVAILABLE"});
    }
    let mut stage = String::from("REMOTE_STATUS");
    // Keep stdin open for interactive workers until the final response.
    // A peer can stop reading after its ready message.
    let send = |child: &mut std::process::Child, request: Json| -> Result<(), &'static str> {
        let mut pipe = child.stdin.take().ok_or("TRANSPORT_ERROR")?;
        let (sent, wait) = sync_channel(1);
        std::thread::Builder::new()
            .spawn(move || {
                let _ = sent.send(writeln!(pipe, "{request}").map(|_| pipe));
            })
            .map_err(|_| "RUNNER_UNAVAILABLE")?;
        child.stdin = Some(
            wait.recv_timeout(time_left())
                .map_err(|err| match err {
                    RecvTimeoutError::Timeout => "TIMEOUT",
                    RecvTimeoutError::Disconnected => "TRANSPORT_ERROR",
                })?
                .map_err(|_| "TRANSPORT_ERROR")?,
        );
        Ok(())
    };
    let next = |stage: &mut String, step: &str| -> Result<Json, &'static str> {
        *stage = step.to_owned();
        loop {
            if time_left().is_zero() {
                return Err("TIMEOUT");
            }
            let line = lines
                .recv_timeout(time_left())
                .map_err(|err| match err {
                    RecvTimeoutError::Timeout => "TIMEOUT",
                    RecvTimeoutError::Disconnected => "NO_RESPONSE",
                })?
                .map_err(|_| "TRANSPORT_ERROR")?;
            let row = json::parse(&line).map_err(|_| "INVALID_RESPONSE")?;
            if let Some(label) = row["joons_transport"]
                .as_str()
                .filter(|x| x.len() <= 32 && x.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
            {
                *stage = label.to_owned();
                continue;
            }
            return Ok(row);
        }
    };
    let mut response = (|| -> Result<Json, &'static str> {
        let status = next(&mut stage, "REMOTE_STATUS")?;
        report["host_state"] = status["results"][0]["state"].clone();
        if report["host_state"] != "ok" && report["host_state"] != "partial" {
            return Err("STATUS_UNAVAILABLE");
        }
        let ip = next(&mut stage, "EGRESS_CHECK")
            .map_err(|e| if e == "TIMEOUT" { e } else { "IP_CHECK_FAILED" })?;
        let ip = &ip["results"][0];
        report["exit"] = json!({"state":ip["state"],"country":ip["country_code"],"zone":ip["zone"],"ip":ip["public_ip"],"error":ip["error"]});
        if ip["state"] != "ok"
            || ip["public_ip"].as_str().is_none()
            || ip["zone"] != if cn { "china" } else { "global" }
            || ip["country_code"]
                .as_str()
                .is_none_or(|c| c.is_empty() || (c == "CN") != cn)
        {
            return Err("EGRESS_UNVERIFIED");
        }
        let remaining = seconds.saturating_sub(started.elapsed().as_secs());
        if remaining == 0 {
            return Err("TIMEOUT");
        }
        if search {
            let out = if let Some(base) = &tokyo {
                searx_once(base, "searxng:tokyo", args, remaining)
            } else {
                let base = endpoint.as_deref().ok_or("NOT_CONFIGURED")?;
                call_searxng(base, &format!("searxng:{host}"), args, remaining)
            }
            .map_err(|_| "SEARCH_FAILED")?;
            if out.get("http_status").is_some() {
                report["actual_host"] = json!(host);
            }
            return Ok(out);
        }
        if matches!(engine, "trafilatura" | "sitemap" | "poppler") {
            let request = json!({"url":args["url"],"timeoutMs":remaining*1000});
            stage = "REQUEST_WRITE".to_owned();
            send(&mut child, request)?;
            drop(child.stdin.take());
            let out = next(&mut stage, "FETCH_WORKER")?;
            report["actual_host"] = json!(host);
            if matches!(engine, "sitemap" | "poppler") {
                return Ok(out);
            }
            return expect_body(out).map_err(|_| "EXTRACT_FAILED");
        }
        let ready = next(&mut stage, "WORKER_START")?;
        if ready["ready"] != true || ready["extract_options"] != 1 {
            return Err("REMOTE_EXTRACT_UNSUPPORTED");
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "CLOCK_ERROR")?;
        let id = format!("extract-{}-{}", std::process::id(), now.as_nanos());
        let request = json!({"id":id,"adapter":if cn {"cn_direct:direct_extract_once"} else {"direct_extract"},
            "remainingMs":remaining*1000,"args":{"urls":[args["url"]],"full":true}});
        stage = "REQUEST_WRITE".to_owned();
        send(&mut child, request)?;
        let reply = next(&mut stage, "EXTRACT_WORKER")?;
        if reply["id"] != id {
            return Err("INVALID_RESPONSE");
        }
        let r = &reply["result"];
        report["worker_egress"] = r["egress"].clone();
        if r["ok"] != true {
            return Ok(
                json!({"ok":false,"error_code":r["reason"].as_str().unwrap_or("EXTRACT_FAILED"),"detail":r["egress_reason"]}),
            );
        }
        if cn && (r["egress"]["country"] != "CN" || r["egress"]["connection"] != "DIRECT") {
            return Err("EGRESS_UNVERIFIED");
        }
        let row = &r["row"];
        if row["via"].is_string() {
            report["engine"] = row["via"].clone();
        }
        if r["source_pc"].is_string() {
            report["actual_host"] = json!(host);
        }
        let mut out = json!({"ok":row["ok"]==true,"raw_body":row["text"],"title":row["title"],
            "body_status":row["body_status"],"source_pc":r["source_pc"],"http_trace":row["http_trace"],
            "extraction":row["extraction"],
            "url":row["url"],"final_url":row["final_url"],"author":row["author"],
            "published_at":row["published_at"],"publish_text":row["publish_text"],"returned_chars":row["returned_chars"],
            "partial":row["source_truncated"]==true || row["truncated"]==true || row["body_verified"]==false
                || row["body_status"].as_str().is_some_and(|v|v.eq_ignore_ascii_case("partial"))});
        if out["ok"] != true {
            out["error_code"] = json!(row["reason"].as_str().unwrap_or("EXTRACT_FAILED"));
        }
        expect_body(out).map_err(|_| "EXTRACT_FAILED")
    })();
    drop(child.stdin.take());
    if response.is_err() && !matches!(response, Err("NO_RESPONSE" | "IP_CHECK_FAILED")) {
        let _ = child.kill();
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if !time_left().is_zero() => {
                std::thread::sleep(time_left().min(Duration::from_millis(5)));
            }
            result => {
                if response.is_ok() || matches!(response, Err("NO_RESPONSE" | "IP_CHECK_FAILED")) {
                    response = Err(if result.is_err() {
                        "TRANSPORT_ERROR"
                    } else {
                        "TIMEOUT"
                    });
                }
                let _ = child.kill();
                break child.wait();
            }
        }
    };
    report["transport_stage"] = json!(stage);
    match response {
        Ok(Json::Object(out)) => {
            report.as_object_mut().unwrap().extend(out);
            report
        }
        Ok(_) => unreachable!(),
        Err(reason) => {
            let exit_code = status.ok().and_then(|s| s.code());
            report["ok"] = json!(false);
            report["exit_code"] = json!(exit_code);
            report["error_code"] = json!(if exit_code == Some(124)
                || started.elapsed().as_secs() >= seconds
            {
                "TIMEOUT"
            } else if exit_code == Some(255) {
                "SSH_FAILED"
            } else if exit_code == Some(126) {
                "COMMAND_NOT_EXECUTABLE"
            } else {
                reason
            });
            report
        }
    }
}

fn perq_args(args: &Json, timeout: u64) -> Result<Vec<String>, String> {
    let fields = args.as_object().ok_or("arguments must be an object")?;
    let q = optional_str(args, "q")?
        .filter(|q| !q.is_empty())
        .ok_or("missing required non-empty string argument 'q'")?;
    if q.contains('\0') {
        return Err("q cannot contain a NUL character".into());
    }
    let mut command = vec![
        "-q".into(),
        "--silent".into(),
        "--show-error".into(),
        "--get".into(),
        "--proto".into(),
        "=https".into(),
        "--max-time".into(),
        timeout.max(1).to_string(),
        "--write-out".into(),
        "\n%{http_code}".into(),
        "--data-urlencode".into(),
        format!("q={q}"),
    ];
    for (key, value) in fields {
        match key.as_str() {
            "q" => {}
            "limit" => {
                let Some(n @ 1..=50) = value.as_u64() else {
                    return Err("limit must be an integer between 1 and 50".into());
                };
                command.extend(["--data-urlencode".into(), format!("limit={n}")]);
            }
            "category" | "type" | "audience" | "status" | "sort" => {
                let value = value
                    .as_str()
                    .ok_or_else(|| format!("{key} must be a string"))?;
                command.extend(["--data-urlencode".into(), format!("{key}={value}")]);
            }
            _ => return Err(format!("unsupported argument '{key}'")),
        }
    }
    command.extend(["--".into(), "https://perq.sh/api/search".into()]);
    Ok(command)
}

fn perq_response(exit_code: Option<i32>, stdout: &str, stderr: &str, elapsed_ms: u128) -> Json {
    let (body, status) = stdout.rsplit_once('\n').unwrap_or((stdout, ""));
    let original_body = body;
    let status = status
        .parse::<u16>()
        .ok()
        .filter(|s| (100..=599).contains(s));
    let parsed_body = if exit_code == Some(0)
        && status.is_some_and(|s| (200..300).contains(&s))
        && !body.trim().is_empty()
    {
        json::parse(original_body).ok()
    } else {
        None
    };
    let has_error_field = parsed_body
        .as_ref()
        .is_some_and(|p| p.get("errors").is_some() || p.get("error").is_some());
    let has_results_array = parsed_body
        .as_ref()
        .and_then(|p| p.get("results"))
        .is_some_and(Json::is_array);
    let ok = exit_code == Some(0)
        && status.is_some_and(|s| (200..300).contains(&s))
        && !body.trim().is_empty()
        && has_results_array
        && !has_error_field;
    let mut result = serde_json::json!({
        "upstream": "perq",
        "endpoint": "https://perq.sh/api/search",
        "ok": ok,
        "exit_code": exit_code,
        "http_status": status,
        "raw_body": body,
        "stderr": stderr,
        "elapsed_ms": elapsed_ms
    });
    if !ok {
        result["diagnostic_only"] = Json::Bool(true);
        let code = if exit_code != Some(0) {
            "CURL_FAILED"
        } else if status.is_none() {
            "INVALID_HTTP_STATUS"
        } else if status.is_some_and(|s| (300..400).contains(&s)) {
            "UPSTREAM_REDIRECT_UNSUPPORTED"
        } else if !status.is_some_and(|s| (200..300).contains(&s)) {
            "UPSTREAM_HTTP_ERROR"
        } else if body.trim().is_empty() {
            "EMPTY_RESPONSE"
        } else if has_error_field {
            "UPSTREAM_ERROR"
        } else {
            "INVALID_RESPONSE"
        };
        set_field(&mut result, "error_code", Json::String(code.into()));
        if let Ok(parsed) = json::parse(original_body)
            && let Some(errors) = parsed.get("errors").or_else(|| parsed.get("error"))
        {
            result["error"] = json!(errors.to_string());
        }
        clip_failed_body(&mut result);
    }
    result
}

fn call_perq(args: &Json, timeout: u64, bin: &str) -> Result<Json, String> {
    let command = perq_args(args, timeout)?;
    let start = Instant::now();
    let mut process = background_sync(bin);
    process.args(command);

    match process.output() {
        Ok(output) => Ok(perq_response(
            output.status.code(),
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
            start.elapsed().as_millis(),
        )),
        Err(err) => Ok(obj([
            ("upstream", Json::String("perq".into())),
            ("ok", Json::Bool(false)),
            ("error_code", Json::String("CURL_UNAVAILABLE".into())),
            ("error", Json::String(err.to_string())),
        ])),
    }
}

fn mark_firecrawl_target(out: &mut Json) {
    if out.get("ok").and_then(Json::as_bool) != Some(true) {
        return;
    }
    let Some(body) = out.get("raw_body").and_then(Json::as_str) else {
        return;
    };
    let Ok(parsed) = json::parse(body) else {
        return;
    };
    let data = parsed.get("data").unwrap_or(&parsed);
    let metadata = data.get("metadata").unwrap_or(data);
    let status = metadata
        .get("statusCode")
        .or_else(|| parsed.get("statusCode"))
        .and_then(Json::as_u64);
    let error = metadata
        .get("error")
        .or_else(|| parsed.get("error"))
        .and_then(Json::as_str)
        .filter(|s| !s.trim().is_empty());
    let markdown = data
        .get("markdown")
        .or_else(|| parsed.get("markdown"))
        .and_then(Json::as_str);
    let blocked = status.is_some_and(|s| s >= 400) || error.is_some();
    let empty_markdown = markdown.is_some_and(|s| s.trim().is_empty());
    if blocked || empty_markdown {
        out["ok"] = json!(false);
        if empty_markdown {
            out["empty"] = json!(true);
        }
        if let Some(status) = status {
            out["target_http_status"] = json!(status);
        }
        out["error_code"] = json!(if blocked {
            "TARGET_HTTP_ERROR"
        } else {
            "EMPTY_RESPONSE"
        });
        if let Some(error) = error {
            out["error"] = json!(error);
        }
        clip_failed_body(out);
    }
}

fn clip_failed_body(payload: &mut Json) {
    if payload.get("ok") != Some(&Json::Bool(false)) {
        return;
    }
    let Some(body) = payload.get("raw_body").and_then(Json::as_str) else {
        return;
    };
    const LIMIT: usize = 1500;
    let chars = body.chars().count();
    if chars <= LIMIT {
        return;
    }
    let clipped: String = body.chars().take(LIMIT).collect();
    payload["raw_body"] = json!(clipped);
    payload["truncated"] = json!(true);
    payload["raw_body_chars"] = json!(chars);
}

fn clip_cli_failure(payload: &mut Json) {
    if payload.get("ok") != Some(&Json::Bool(false)) {
        return;
    }
    let Some(stderr) = payload.get("stderr").and_then(Json::as_str) else {
        return;
    };
    if payload["upstream"] == "yt-dlp" {
        if let Some(error) = stderr
            .lines()
            .map(str::trim)
            .find(|s| s.starts_with("ERROR:"))
        {
            let summary = json!(error);
            payload["message"] = summary.clone();
            payload["display_error"] = summary;
        }
        return;
    }
    if stderr.chars().count() <= 400 && !stderr.contains("Traceback") {
        return;
    }
    let last = stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(stderr)
        .to_string();
    payload["stderr"] = json!(last);
    payload["truncated"] = json!(true);
}

fn mark_submission(out: &mut Json, mode: &str) {
    if mode == "crawl"
        && out.get("ok").and_then(Json::as_bool) == Some(true)
        && let Some(body) = out.get("raw_body").and_then(Json::as_str)
        && let Ok(parsed) = serde_json::from_str::<Json>(body)
        && parsed
            .get("id")
            .and_then(Json::as_str)
            .is_some_and(|id| !id.trim().is_empty())
        && parsed.get("success") != Some(&Json::Bool(false))
        && parsed.get("data").is_none()
    {
        out["crawl_state"] = Json::String("submitted".into());
    }
}
static CACHE: std::sync::Mutex<Vec<(String, Instant, Json)>> = std::sync::Mutex::new(Vec::new());
// At most one active job plus two waiting. Never overwrite a refreshed query.
type RecoveryJob = (String, Instant, Json);
static RECOVERY: std::sync::LazyLock<std::sync::mpsc::SyncSender<RecoveryJob>> =
    std::sync::LazyLock::new(|| {
        let (sender, receiver) = std::sync::mpsc::sync_channel::<RecoveryJob>(2);
        let _ = std::thread::Builder::new()
            .name("search-links".into())
            .spawn(move || {
                for (key, stamp, mut next) in receiver {
                    std::thread::sleep(Duration::from_secs(3));
                    if stamp.elapsed() >= Duration::from_secs(110)
                        || !CACHE
                            .lock()
                            .is_ok_and(|c| c.iter().any(|(k, t, _)| k == &key && *t == stamp))
                    {
                        continue;
                    }
                    attach_links(&mut next, true);
                    next["link_recovery"]["pending"] = json!(false);
                    if let Ok(mut entries) = CACHE.lock()
                        && let Some((_, _, entry)) = entries
                            .iter_mut()
                            .find(|(k, t, _)| k == &key && *t == stamp)
                    {
                        entry["link_recovery"] = next["link_recovery"].take();
                    }
                }
            });
        sender
    });
fn domestic_retry(args: &Json, out: &mut Json, run: impl FnOnce(&Json) -> Result<Json, String>) {
    let Some(query) = args["query"].as_str() else {
        return;
    };
    if out["target_region"] != "global"
        || args["fallback"] == "deny"
        || ["engines", "categories", "time_range", "language"]
            .iter()
            .any(|k| args.get(k).is_some())
        || args["pageno"].as_u64().unwrap_or(1) != 1
        || args["route"].as_str().is_some_and(|r| r != "auto")
        || query.contains(':')
        || query.len() > 2048
        || out["elapsed_ms"].as_u64().unwrap_or(0) > 24000
    {
        return;
    }
    let terms: Vec<_> = query
        .split(|c: char| !('가'..='힣').contains(&c))
        .filter(|s| s.chars().count() > 1)
        .take(12)
        .collect();
    if terms.len() < 2 {
        return;
    }
    let court = terms
        .iter()
        .find(|s| s.ends_with("법원") || s.ends_with("지원"));
    let entity = query
        .split(['"', '“', '”'])
        .nth(1)
        .filter(|x| x.chars().count() > 1);
    let compact = |s: &str| {
        s.replace("주식회사", "")
            .replace("(주)", "")
            .replace(['㈜', ' '], "")
            .to_lowercase()
    };
    let score = |row: &Json| {
        let text = compact(&format!(
            "{} {}",
            row["title"].as_str().unwrap_or_default(),
            row["content"].as_str().unwrap_or_default()
        ));
        let hits = terms.iter().filter(|s| text.contains(**s)).count();
        let matched = hits >= 2
            && court.is_none_or(|x| text.contains(*x))
            && entity.is_none_or(|x| text.contains(&compact(x)));
        (matched, hits)
    };
    let rows = |v: &Json| -> Vec<Json> {
        serde_json::from_str::<Json>(v["raw_body"].as_str().unwrap_or_default())
            .ok()
            .and_then(|mut d| d["results"].as_array_mut().map(std::mem::take))
            .unwrap_or_default()
    };
    let original = rows(out);
    if original.first().is_some_and(|r| {
        let (ok, hits) = score(r);
        ok && hits >= terms.len().min(3)
    }) || original.iter().any(|r| r["engine"] == "naver")
    {
        return;
    }
    let start = Instant::now();
    let result = run(&json!({"query":query,"engines":"naver"}));
    let mut candidates = Vec::new();
    if let Ok(page) = &result
        && page["ok"] == true
    {
        for row in rows(page) {
            let (matched, hits) = score(&row);
            if row["engine"] != "naver"
                || !matched
                || !row["url"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("https://") && u.len() < 4096)
            {
                continue;
            }
            candidates.push(json!({"title":row["title"].as_str().unwrap_or_default().chars().take(180).collect::<String>(),"url":row["url"],"engine":"naver","keyword_hits":hits}));
        }
    }
    candidates.sort_by_key(|r| std::cmp::Reverse(r["keyword_hits"].as_u64()));
    candidates.truncate(5);
    let status = if !candidates.is_empty() {
        "MATCHED"
    } else if result.is_ok_and(|r| r["ok"] == true) {
        "NO_MATCH"
    } else {
        "UNAVAILABLE"
    };
    out["domestic_retry"] = json!({"engine":"naver","status":status,"results":candidates,"elapsed_ms":start.elapsed().as_millis()});
}
#[test]
fn respects_korean_fallback_boundaries() {
    let mut page = json!({"target_region":"global"});
    let a = json!({"query":"수원회생법원 매각 공고"});
    domestic_retry(&a, &mut page, |args| {
        assert_eq!(args["engines"], "naver");
        Ok(
            json!({"ok":true,"raw_body":json!({"results":[{"engine":"naver","title":"수원회생법원 매각","url":"https://example.org/"},{"engine":"naver","title":"미국 보험","url":"https://example.com/"}]}).to_string()}),
        )
    });
    assert_eq!(
        page["domestic_retry"]["results"].as_array().unwrap().len(),
        1
    );
    for k in ["fallback", "engines", "time_range", "categories", "route"] {
        let mut b = a.clone();
        b[k] = json!("deny");
        domestic_retry(&b, &mut page, |_| panic!("unexpected retry"));
    }
}

fn fits_web_cache(value: &Json) -> bool {
    const LIMIT: usize = 256 * 1024;
    // JSON escaping and the surrounding object can only add bytes.
    value["raw_body"]
        .as_str()
        .is_none_or(|body| body.len() <= LIMIT)
        && value.to_string().len() <= LIMIT
}

#[test]
fn web_cache_size_keeps_exact_byte_and_escaping_boundaries() {
    let overhead = json!({"raw_body":""}).to_string().len();
    let limit = 256 * 1024;
    assert!(fits_web_cache(
        &json!({"raw_body":"a".repeat(limit-overhead)})
    ));
    for body in [
        "a".repeat(limit - overhead + 1),
        "🦀".repeat(limit / 4 + 1),
        "\n".repeat(limit / 2),
        "x".repeat(limit + 1),
    ] {
        assert!(!fits_web_cache(&json!({"raw_body":body})));
    }
    assert!(!fits_web_cache(&json!({"other":"a".repeat(limit)})));
    assert!(fits_web_cache(&json!({"other":42})));
}

fn default_web(args: &Json, run: impl FnOnce() -> Result<Json, String>) -> Result<Json, String> {
    let Some(q) = args["query"]
        .as_str()
        .filter(|q| q.len() <= 2048 && args.as_object().is_some_and(|o| o.len() == 1))
    else {
        return run();
    };
    let now = Instant::now();
    if let Ok(mut cache) = CACHE.lock() {
        cache.retain(|(_, t, hit)| {
            t.elapsed()
                < Duration::from_secs(
                    if hit["link_recovery"]["candidates"]
                        .as_u64()
                        .unwrap_or_default()
                        > 2
                    {
                        120
                    } else {
                        60
                    },
                )
        });
        if let Some((_, time, value)) = cache.iter().find(|(key, _, _)| key == q) {
            let mut v = value.clone();
            v["search_cached"] = json!(true);
            v["cache_age_ms"] = json!(time.elapsed().as_millis());
            v["original_elapsed_ms"] = v["elapsed_ms"].clone();
            v["elapsed_ms"] = json!(now.elapsed().as_millis());
            return Ok(v);
        }
    }
    let mut v = run()?;
    if v["ok"] != true
        || v["result_count"].as_u64().unwrap_or_default() == 0
        || v["target_region"] != "global"
    {
        return Ok(v);
    }
    v["search_cached"] = json!(false);
    if now.elapsed() < Duration::from_secs(25) {
        attach_links(&mut v, false);
    }
    v["elapsed_ms"] = json!(now.elapsed().as_millis());
    let fits = fits_web_cache(&v);
    let mut cache = if fits { CACHE.lock().ok() } else { None };
    let stamp = Instant::now();
    schedule_recovery(&mut v, fits, cache.is_some(), |value| {
        RECOVERY
            .try_send((q.to_owned(), stamp, value.clone()))
            .is_ok()
    });
    if let Some(cache) = cache.as_mut() {
        cache.retain(|(key, _, _)| key != q);
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push((q.to_owned(), stamp, v.clone()));
    }
    Ok(v)
}

fn schedule_recovery(
    value: &mut Json,
    fits: bool,
    available: bool,
    enqueue: impl FnOnce(&Json) -> bool,
) {
    if value["link_recovery"]["pending"] != true {
        return;
    }
    if fits && available {
        if enqueue(value) {
            return;
        }
        value["link_recovery"]["queue_full"] = json!(true);
    }
    value["link_recovery"]["pending"] = json!(false);
}
#[test]
fn pending_requires_actual_enqueue() {
    for (fits, lock, success) in [
        (true, true, true),
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        let mut v = json!({"link_recovery":{"pending":true}});
        schedule_recovery(&mut v, fits, lock, |_| {
            assert!(fits && lock);
            success
        });
        assert_eq!(v["link_recovery"]["pending"], fits && lock && success);
        assert_eq!(v["link_recovery"]["queue_full"] == true, !success);
    }
}

fn attach_links(v: &mut Json, background: bool) {
    let Ok(raw) = serde_json::from_str::<Json>(v["raw_body"].as_str().unwrap_or_default()) else {
        return;
    };
    let Some(rows) = raw["results"].as_array() else {
        return;
    };
    let mut indices = Vec::new();
    let mut paths = Vec::new();
    for i in v["lexical_match"]["indices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Json::as_u64)
        .map(|i| i as usize)
        .chain(0..rows.len())
    {
        let Some(row) = rows.get(i) else { continue };
        let url = row["url"].as_str().unwrap_or_default();
        if row["engine"] == "google"
            && url.starts_with("http:///url?")
            && url.len() <= 8192
            && !indices.contains(&i)
        {
            paths.push(url);
            indices.push(i);
            if indices.len() == 10 {
                break;
            }
        }
    }
    if paths.is_empty() {
        return;
    }
    let total = paths.len();
    let mut links = v["link_recovery"]["links"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut request = Vec::new();
    for (i, path) in indices.iter().zip(paths) {
        if !links.iter().any(|item| item["index"] == *i) {
            request.push((*i, path));
        }
    }
    if !background {
        request.truncate(2);
    }
    let nodes = if cfg!(windows) {
        [
            r"C:\Program Files\nodejs\node.exe",
            r"C:\Program Files (x86)\nodejs\node.exe",
        ]
    } else {
        ["/usr/local/bin/node", "/usr/bin/node"]
    };
    let Some(node) = nodes
        .into_iter()
        .find(|p| std::path::Path::new(p).is_file())
    else {
        return;
    };
    let code = concat!(
        include_str!("destinations.mjs"),
        "\nconst aBudget=process.argv[1]==='slow'?34000:1800;const timer=setTimeout(()=>process.exit(1),aBudget);let input='';for await(const chunk of process.stdin)input+=chunk;const a=JSON.parse(input);let meta={};const urls=await recover(a.paths,fetch,a.background,meta);console.log(JSON.stringify({urls,stopped:!!meta.stopped}));clearTimeout(timer);"
    );
    let mut cmd = background_sync(node);
    cmd.env_clear();
    #[cfg(windows)]
    if let Some(system) = env::var_os("SystemRoot") {
        cmd.env("SystemRoot", system);
    }
    let Ok(mut child) = cmd
        .args([
            "--input-type=module",
            "-e",
            code,
            if background { "slow" } else { "fast" },
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let paths =
        json!({"paths":request.iter().map(|p|p.1).collect::<Vec<_>>(),"background":background});
    if let Some(mut stdin) = child.stdin.take() {
        let _ = serde_json::to_writer(&mut stdin, &paths);
    }
    let Ok(out) = child.wait_with_output() else {
        return;
    };
    let Ok(report) = serde_json::from_slice::<Json>(&out.stdout) else {
        return;
    };
    let Some(urls) = report["urls"].as_array() else {
        return;
    };
    for ((index, _), url) in request.iter().zip(urls) {
        if let Some(address) = url.as_str() {
            links.push(json!({"index":index,"url":address}));
        }
    }
    let pending = !background && report["stopped"] != true && links.len() < total;
    v["link_recovery"] = json!({"resolver":"local-google-redirect","candidates":total,"recovered":links.len(),"links":links,"pending":pending,"rechecked":background});
    result_hints::attach_sources(v, rows);
}

fn auto_pool(
    args: &Json,
    china: bool,
    budget: u64,
    mut run: impl FnMut(&Json, u64) -> Result<Json, String>,
) -> Result<Json, String> {
    if ["engines", "categories", "time_range"]
        .iter()
        .any(|k| args.get(k).is_some())
        || args["fallback"] == "deny"
        || args["pageno"].as_u64().unwrap_or(1) != 1
        || budget < 3
    {
        return run(args, budget);
    }
    let started = Instant::now();
    let first = run(args, budget * 2 / 3)?;
    let count = |v: &Json| v["result_count"].as_u64().unwrap_or(0);
    let need = args["min_results"].as_u64().unwrap_or(1);
    let left = budget.saturating_sub(started.elapsed().as_secs().saturating_add(1));
    if left == 0
        || (first["ok"] == true && first["partial"] != true && count(&first) >= need)
        || matches!(first["http_status"].as_u64(), Some(400..=499))
        || matches!(
            first["error_code"].as_str(),
            Some("ACCESS_RESTRICTED" | "CAPTCHA" | "BLOCKED_CHALLENGE")
        )
    {
        return Ok(first);
    }
    if !china
        && first["ok"] == true
        && count(&first) >= need
        && args["query"]
            .as_str()
            .and_then(|q| link_matches(q, &first))
            .is_some_and(|m| {
                m["matching_count"].as_u64().unwrap_or(0) >= 5 && m["year_missing"] == false
            })
    {
        return Ok(first);
    }
    let mut other = args.clone();
    other["engines"] = json!(if china {
        "baidu,naver,yandex,sogou wechat"
    } else {
        "bing,google cse"
    });
    let second = run(&other, left)?;
    // Compare whole responses, without changing the query or splicing engines.
    let grade = |v: &Json| -> Option<(u64, u64)> {
        let h = link_matches(args["query"].as_str()?, v)?;
        Some((
            h["year_match_count"].as_u64()?,
            h["matching_count"].as_u64()?,
        ))
    };
    let primary = grade(&first);
    let alternate = grade(&second);
    let original_choice = second["ok"] == true
        && count(&second) > 0
        && (first["ok"] != true
            || count(&first) == 0
            || ((second["partial"] != true || first["partial"] == true)
                && count(&second) >= need.min(count(&first))
                && (second["partial"] != true || count(&second) > count(&first))));
    let use_second = match (primary, alternate) {
        (Some(a), Some(b)) if first["ok"] == true && second["ok"] == true && a != b => b > a,
        _ => original_choice,
    };
    let summary = |v: &Json| {
        let mut attempt = json!({"ok":v["ok"],"count":count(v),"partial":v["partial"],"errors":v["unresponsive_engines"],"code":v["error_code"]});
        if let Some(ms) = v["elapsed_ms"].as_u64() {
            attempt["elapsed_ms"] = json!(ms);
        }
        attempt
    };
    let mut attempts = json!([summary(&first), summary(&second)]);
    attempts[0]["matching_count"] = json!(primary.map(|v| v.1));
    attempts[1]["matching_count"] = json!(alternate.map(|v| v.1));
    let mut chosen = if use_second { second } else { first };
    chosen["engine_attempts"] = attempts;
    chosen["alternate_engines"] = other["engines"].clone();
    chosen["engine_fallback_used"] = json!(use_second);
    chosen["elapsed_ms"] = json!(started.elapsed().as_millis());
    Ok(chosen)
}

fn valid_baidu_row(r: &Json) -> bool {
    r["engine"] == "baidu"
        && r["title"].as_str().is_some_and(|s| !s.trim().is_empty())
        && r["url"]
            .as_str()
            .and_then(|s| url::Url::parse(s).ok())
            .is_some_and(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.host_str().is_some_and(|h| h != "kaifa.baidu.com")
            })
}

fn baidu_rows(body: &Json, limit: usize) -> Vec<Json> {
    body["results"].as_array().into_iter().flatten().filter(|r|valid_baidu_row(r)).take(limit).enumerate().map(|(i,r)|json!({"rank":i+1,"title":r["title"],"url":r["url"],"snippet":r.get("content").unwrap_or(&r["snippet"]),"engine":"baidu"})).collect()
}

#[test]
fn primary_baidu_mixed_results() {
    let good = json!({"title":"ok","engine":"baidu","url":"https://example.org","extra":42});
    let bad = json!({"title":"bad","engine":"baidu","url":7});
    for items in [json!([good]), json!([good, bad]), json!([bad])] {
        let raw = json!({"results":items,"meta":{"source":"test"}}).to_string();
        let v = recover_baidu(json!({"ok":true,"raw_body":raw}), &json!({}), 0).unwrap();
        if items[0] == bad {
            assert_eq!(v["error_code"], "NO_VALID_BAIDU_ROWS");
            continue;
        }
        assert_eq!(v["ok"], true);
        let body: Json = serde_json::from_str(v["raw_body"].as_str().unwrap()).unwrap();
        assert_eq!(body["results"], json!([good]));
        assert_eq!(body["meta"]["source"], "test");
        if items.as_array().unwrap().len() == 1 {
            assert_eq!(v["raw_body"], raw);
        }
    }
}
#[test]
fn primary_baidu_limits_valid_rows_in_order() {
    let good: Vec<_> = (1..=6).map(|i| json!({"title":format!("row {i}"),"engine":"baidu","url":format!("https://example.org/{i}")})).collect();
    for invalid in [false, true] {
        let mut rows = good.clone();
        if invalid {
            rows.insert(1, json!({"engine":"baidu","url":7}));
        }
        let raw = json!({"results":rows,"meta":{"version":"2.1"}}).to_string();
        let out = recover_baidu(json!({"ok":true,"raw_body":raw}), &json!({"limit":4}), 0).unwrap();
        let body = json::parse(out["raw_body"].as_str().unwrap()).unwrap();
        assert_eq!(body["results"].as_array().unwrap().len(), 4);
        assert_eq!(body["results"], json!(good[..4]));
        assert_eq!(body["meta"]["version"], "2.1");
        assert_eq!(out["result_count"], 4);
        assert_eq!(
            out.get("filtered_invalid_rows"),
            invalid.then_some(&json!(1))
        );
    }
}

#[test]
fn baidu_limit_preserves_upstream_pagination() {
    let row = json!({"title":"ok","engine":"baidu","url":"https://example.org"});
    for (rows, cursor, truncated) in [
        (json!([row, row]), json!(2), false),
        (json!([row, row, row]), json!(3), true),
        (json!([{}, row, row]), json!("opaque"), false),
        (json!([{}, row, row, row]), json!("opaque"), true),
    ] {
        let raw = json!({"results":rows,"pagination":{"next_start":cursor}}).to_string();
        let out = filter_baidu(json!({"ok":true,"raw_body":raw}), &json!({"limit":2}), true);
        let body = json::parse(out["raw_body"].as_str().unwrap()).unwrap();
        assert_eq!(body["pagination"]["next_start"], cursor);
        assert_eq!(
            out.get("limit_truncated"),
            truncated.then_some(&json!(true))
        );
    }
}

fn filter_baidu(mut first: Json, args: &Json, validate_rows: bool) -> Json {
    let mut parsed = first["raw_body"]
        .as_str()
        .and_then(|s| json::parse(s).ok())
        .unwrap_or(Json::Null);
    let limit = args["limit"].as_u64().unwrap_or(10).min(100) as usize;
    if first["ok"] == true
        && limit > 0
        && let Some(rows) = parsed["results"].as_array_mut()
    {
        let before = rows.len();
        if validate_rows {
            rows.retain(valid_baidu_row);
        }
        let invalid = before - rows.len();
        if !rows.is_empty() {
            if invalid > 0 {
                first["filtered_invalid_rows"] = json!(invalid);
            }
            if args.get("limit").is_some() && rows.len() > limit {
                first["limit_truncated"] = json!(true);
                rows.truncate(limit);
            }
            if rows.len() != before {
                first["result_count"] = json!(rows.len());
                first["raw_body"] = json!(parsed.to_string());
            }
            return first;
        }
    }
    if validate_rows && first["ok"] == true {
        first["ok"] = json!(false);
        first["error_code"] = json!("NO_VALID_BAIDU_ROWS");
    }
    first
}

fn recover_baidu(first: Json, args: &Json, left: u64) -> Result<Json, String> {
    let mut first = filter_baidu(first, args, true);
    if first["ok"] == true {
        return Ok(first);
    }
    let limit = args["limit"].as_u64().unwrap_or(10).min(50) as usize;
    if left == 0
        || limit == 0
        || matches!(first["http_status"].as_u64(), Some(400..=499))
        || matches!(
            first["error_code"].as_str(),
            Some("ACCESS_RESTRICTED" | "CAPTCHA" | "BLOCKED_CHALLENGE")
        )
    {
        return Ok(first);
    }
    let Ok(base) = env::var("SEARXNG_CN_URL") else {
        return Ok(first);
    };
    let alt = call_searxng(
        &base,
        "searxng_cn",
        &json!({"query":args["text"],"engines":"baidu"}),
        left,
    )?;
    let rows = baidu_rows(
        &alt["raw_body"]
            .as_str()
            .and_then(|s| json::parse(s).ok())
            .unwrap_or(Json::Null),
        limit,
    );
    if alt["ok"] != true || rows.is_empty() {
        first["fallback_error"] = json!("NO_VALID_BAIDU_ROWS");
        return Ok(first);
    }
    let mut out = alt;
    out["fallback_used"] = json!(true);
    out["primary"] = json!({"engine":"openserp:baidu","http_status":first["http_status"],"error_code":first["error_code"]});
    out["engine"] = json!("baidu");
    out["result_count"] = json!(rows.len());
    out["result_sources"] = json!(vec![
        json!({"engine":"baidu","engines":["baidu"]});
        rows.len()
    ]);
    out["raw_body"]=json!(json!({"query":{"text":args["text"]},"results":rows,"meta":{"engine":"baidu","via":"searxng_cn"}}).to_string());
    Ok(out)
}

// Only a bare global web query can select this direct-link path.
// Keep a single source response, and fail open to the regular pool.
fn direct_page(args: &Json, page: &Json) -> bool {
    let Some(q) = args["query"].as_str() else {
        return false;
    };
    let Some(hint) = link_matches(q, page) else {
        return false;
    };
    if page["ok"] != true
        || page["partial"] == true
        || hint["year_missing"] == true
        || hint["matching_count"].as_u64().unwrap_or(0) == 0
    {
        return false;
    }
    let Ok(data) = serde_json::from_str::<Json>(page["raw_body"].as_str().unwrap_or_default())
    else {
        return false;
    };
    let Some(rows) = data["results"].as_array() else {
        return false;
    };
    let query = q.to_ascii_lowercase();
    let sites: Vec<_> = query
        .split_whitespace()
        .filter_map(|t| t.strip_prefix("site:"))
        .collect();
    let matches = hint["matching_count"].as_u64().unwrap_or(0);
    if matches < 3
        && !(hint["indices"]
            .as_array()
            .is_some_and(|indices| indices.contains(&json!(0)))
            && (matches >= 2 || !sites.is_empty()))
    {
        return false;
    }
    let mut urls = std::collections::HashSet::new();
    for row in rows {
        if row["engine"] != "yahoo" {
            return false;
        }
        let Ok(u) = url::Url::parse(row["url"].as_str().unwrap_or_default()) else {
            return false;
        };
        let Some(host) = u.domain() else { return false };
        if !matches!(u.scheme(), "http" | "https")
            || !u.username().is_empty()
            || u.password().is_some()
            || host == "r.search.yahoo.com"
            || !sites
                .iter()
                .all(|s| host == *s || host.ends_with(&format!(".{s}")))
        {
            return false;
        }
        urls.insert(u);
    }
    urls.len() >= 5
}
#[test]
fn direct_page_requires_relevant_originals() {
    let rows:Vec<_>=(0..6).map(|i|json!({"engine":"yahoo","title":"Rust ownership","url":format!("https://book.example.org/{i}")})).collect();
    let page = json!({"ok":true,"raw_body":json!({"results":rows}).to_string()});
    for (q, want) in [
        ("Rust ownership", true),
        ("Rust ownership site:example.org", true),
        ("ownership site:example.org", true),
        ("asyncio site:example.org", false),
        ("ownership site:incorrect.org", false),
        ("Rust ownership site:other.org", false),
        ("Rust ownership 2027", false),
        ("Python asyncio", false),
    ] {
        assert_eq!(direct_page(&json!({"query":q}), &page), want);
    }
}

fn call_searxng(base: &str, label: &str, args: &Json, timeout: u64) -> Result<Json, String> {
    let start = Instant::now();
    if label == "searxng:seattle"
        && timeout >= 5
        && args["query"].as_str().is_some_and(|q| {
            q.split_whitespace()
                .filter(|t| !t.contains(':') && t.len() >= 3 && t.chars().any(char::is_alphabetic))
                .take(2)
                .count()
                == 2
                || q.split_whitespace()
                    .any(|t| t.to_ascii_lowercase().starts_with("site:"))
        })
        && args
            .as_object()
            .is_some_and(|a| a.len() == 1 && a.contains_key("query"))
    {
        let mut direct = args.clone();
        direct["engines"] = json!("yahoo");
        if let Ok(mut page) = searx_once(base, label, &direct, 2)
            && direct_page(args, &page)
        {
            page["direct_link_engine"] = json!("yahoo");
            return Ok(page);
        }
    }
    let timeout = timeout.saturating_sub(start.elapsed().as_secs()).max(1);
    auto_pool(
        args,
        matches!(label, "searxng_cn" | "searxng:shanghai"),
        timeout,
        |args, timeout| searx_once(base, label, args, timeout),
    )
}
fn searx_once(base: &str, label: &str, args: &Json, timeout: u64) -> Result<Json, String> {
    let query = req_str(args, "query")?;
    if let Some(value) = args.get("pageno")
        && !matches!(value.as_u64(), Some(1..=MAX_PAGENO))
    {
        return Err(PAGENO_ERROR.into());
    }
    let mut qs = format!("q={}&format=json", json::url_encode(query));
    for key in ["language", "categories", "engines", "time_range"] {
        append_opt_param(&mut qs, key, optional_str(args, key)?);
    }
    append_opt_raw(&mut qs, "pageno", args.get("pageno"));
    let url = format!("{}/search?{qs}", base.trim_end_matches('/'));
    let page = annotate_searxng(http_result(
        label,
        &url,
        "GET",
        &[("Accept", "application/json")],
        None,
        timeout,
    )?);
    if page["ok"] == true && (label == "searxng_cn" || label.starts_with("searxng_global:")) {
        return Ok(web_results::present(args, page));
    }
    Ok(page)
}

/// Thin status labeling only: raw_body stays verbatim. A 200 with failed
/// engines is `partial:true`; zero results plus failed engines is not a
/// true empty result, so it is ok:false. Results plus failed engines stays
/// ok:true with partial:true.
fn annotate_searxng(mut payload: Json) -> Json {
    if payload.get("ok") != Some(&Json::Bool(true)) {
        return payload;
    }
    let Ok(parsed) = json::parse(payload.get("raw_body").and_then(Json::as_str).unwrap_or(""))
    else {
        mark_empty(&mut payload, "raw_body", "EMPTY_RESPONSE");
        if payload.get("ok") == Some(&Json::Bool(true)) {
            set_field(&mut payload, "ok", Json::Bool(false));
            set_field(
                &mut payload,
                "error_code",
                Json::String("SEARXNG_INVALID_JSON".into()),
            );
            set_field(&mut payload, "result_count", Json::from(0usize));
            set_field(&mut payload, "partial", Json::Bool(false));
        }
        return payload;
    };
    let has_error_field = parsed
        .get("error")
        .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| !s.trim().is_empty()));
    let Some(results) = parsed.get("results").and_then(Json::as_array) else {
        set_field(&mut payload, "ok", Json::Bool(false));
        set_field(
            &mut payload,
            "error_code",
            Json::String(
                if has_error_field {
                    "SEARXNG_UPSTREAM_ERROR"
                } else {
                    "SEARXNG_INVALID_RESPONSE"
                }
                .into(),
            ),
        );
        set_field(&mut payload, "result_count", Json::from(0usize));
        set_field(&mut payload, "partial", Json::Bool(false));
        set_field(
            &mut payload,
            "message",
            Json::String("SearXNG returned JSON without a results array.".into()),
        );
        return payload;
    };
    if has_error_field && results.is_empty() {
        set_field(&mut payload, "ok", Json::Bool(false));
        set_field(
            &mut payload,
            "error_code",
            Json::String("SEARXNG_UPSTREAM_ERROR".into()),
        );
        set_field(&mut payload, "result_count", Json::from(0usize));
        set_field(&mut payload, "partial", Json::Bool(false));
        set_field(
            &mut payload,
            "message",
            Json::String("SearXNG reported an upstream error and returned no results.".into()),
        );
        return payload;
    }
    // Keep result_sources aligned with raw_body even when a row cannot count.
    let result_count = results
        .iter()
        .filter(|row| row.as_object().is_some_and(|obj| !obj.is_empty()))
        .count();
    let invalid = results.len() - result_count;
    if invalid > 0 {
        set_field(&mut payload, "invalid_result_count", json!(invalid));
    }
    let answers = parsed
        .get("answers")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let answer_count = answers
        .iter()
        .filter(|a| match a {
            Json::String(s) => !s.trim().is_empty(),
            Json::Object(obj) => !obj.is_empty(),
            Json::Number(_) => true,
            _ => false,
        })
        .count();
    let sources = results
        .iter()
        .map(|row| json!({"engine":row["engine"],"engines":row["engines"],"publishedDate":row["publishedDate"]}))
        .collect();
    set_field(&mut payload, "result_sources", Json::Array(sources));
    let unresponsive = parsed
        .get("unresponsive_engines")
        .cloned()
        .unwrap_or(Json::Array(vec![]));
    result_hints::attach(&mut payload, results, &unresponsive);
    let partial = matches!(&unresponsive, Json::Array(items) if !items.is_empty());
    set_field(&mut payload, "result_count", Json::from(result_count));
    set_field(&mut payload, "answer_count", Json::from(answer_count));
    set_field(&mut payload, "has_answers", Json::Bool(answer_count > 0));
    if !answers.is_empty() {
        set_field(&mut payload, "answers", Json::Array(answers));
    }
    set_field(&mut payload, "unresponsive_engines", unresponsive);
    set_field(&mut payload, "partial", Json::Bool(partial));
    if invalid > 0 && result_count == 0 && answer_count == 0 {
        set_field(&mut payload, "ok", Json::Bool(false));
        set_field(
            &mut payload,
            "error_code",
            json!("SEARXNG_INVALID_RESPONSE"),
        );
    } else if partial && result_count == 0 && answer_count == 0 {
        set_field(&mut payload, "ok", Json::Bool(false));
        set_field(
            &mut payload,
            "error_code",
            Json::String("SEARXNG_ENGINES_UNRESPONSIVE".into()),
        );
        set_field(
            &mut payload,
            "message",
            Json::String(
                "SearXNG returned no results because the queried engines were unresponsive; the requested page may not exist. pageno must be an integer from 1 to 50."
                    .into(),
            ),
        );
    }
    if payload.get("ok") == Some(&Json::Bool(true)) {
        set_field(&mut payload, "results", Json::Array(results.clone()));
    }
    payload
}

/// Self-hosted upstreams that may not be installed must be configured
/// explicitly. Guessing a default port either hits a different service
/// (Jina 8081 = Seattle SearXNG) or reports a bare connection refusal that
/// looks like a transient failure instead of "not installed here".
fn configured_base(env_name: &str, upstream: &str, suggested: &str) -> Result<String, Json> {
    match env::var(env_name) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(obj([
            ("upstream", Json::String(upstream.into())),
            ("ok", Json::Bool(false)),
            ("configured", Json::Bool(false)),
            ("error_code", Json::String("NOT_CONFIGURED".into())),
            ("env_var", Json::String(env_name.into())),
            ("suggested_base_url", Json::String(suggested.into())),
            (
                "error",
                Json::String(format!(
                    "{upstream} is not configured on this host: set {env_name} to the self-hosted service address (suggested {suggested} when installed via deploy compose). No default is guessed and no public fallback is used."
                )),
            ),
        ])),
    }
}

fn set_field(payload: &mut Json, key: &str, value: Json) {
    if let Json::Object(map) = payload {
        map.insert(key.into(), value);
    }
}

/// Empty extraction/feed/search output is a failure, not ok:true.
fn mark_empty(payload: &mut Json, field: &str, error_code: &str) {
    let is_empty = payload
        .get(field)
        .and_then(Json::as_str)
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    set_field(payload, "empty", Json::Bool(is_empty));
    if is_empty && payload.get("ok") == Some(&Json::Bool(true)) {
        set_field(payload, "ok", Json::Bool(false));
        set_field(payload, "error_code", Json::String(error_code.into()));
    }
}

/// Known access-gate pages returned with HTTP 200 / exit 0. This is
/// honest labeling only (raw body stays verbatim): an access page is
/// not the article, so it must not read as ok:true. The AI re-routes
/// per search.guide; code never retries or bypasses the gate.
const ACCESS_MARKERS: &[&str] = &[
    "环境异常",
    "当前环境异常，完成验证后即可继续访问",
    "去验证",
    "complete the captcha",
    "enter the captcha",
    "solve the captcha",
    "captcha required",
    "captcha verification",
    "please verify you are a human",
    "verify you are human",
    "are you a robot",
];

fn mark_access_restricted(payload: &mut Json, field: &str) {
    if payload.get("ok") != Some(&Json::Bool(true)) {
        return;
    }
    let body = payload
        .get(field)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_lowercase();
    // Only short gate pages count; a long article that merely mentions
    // a marker word stays a success.
    let matched_marker = if body.trim() == "生意社 - 大宗商品数据商，大宗商品价格行情"
    {
        Some("title_only_100ppi_gate")
    } else if matches!(
        body.trim().trim_start_matches('#').trim(),
        "captcha" | "recaptcha" | "hcaptcha"
    ) {
        Some("captcha")
    } else if body.chars().count() <= 4000 {
        ACCESS_MARKERS
            .iter()
            .copied()
            .find(|m| body.contains(&m.to_lowercase()))
    } else {
        None
    };
    if let Some(marker) = matched_marker {
        if let Some(upstream_status) = payload.get("body_status").filter(|v| !v.is_null()).cloned()
        {
            let conflict = upstream_status.as_str().is_some_and(|s| {
                matches!(s.to_ascii_lowercase().as_str(), "complete" | "full" | "ok")
            });
            set_field(payload, "upstream_body_status", upstream_status);
            set_field(payload, "upstream_status_conflict", Json::Bool(conflict));
        }
        set_field(payload, "ok", Json::Bool(false));
        set_field(payload, "access_restricted", Json::Bool(true));
        set_field(
            payload,
            "post_check_status",
            Json::String("access_restricted".into()),
        );
        set_field(
            payload,
            "restriction_stage",
            Json::String("post_extract_marker_check".into()),
        );
        set_field(payload, "matched_marker", Json::String(marker.into()));
        set_field(
            payload,
            "error_code",
            Json::String("ACCESS_RESTRICTED".into()),
        );
    }
}

fn mark_jina_target_error(out: &mut Json) {
    if out["ok"] != true {
        return;
    }
    let body = out["raw_body"].as_str().unwrap_or_default();
    let parsed;
    let (warning, empty_content) = if body.trim_start().starts_with('{') {
        parsed = serde_json::from_str::<Json>(body).unwrap_or(Json::Null);
        let data = &parsed["data"];
        (
            data["warning"].as_str(),
            data["content"]
                .as_str()
                .is_some_and(|s| s.trim().is_empty()),
        )
    } else if body.starts_with("Title:") {
        let mut lines = body.lines();
        let mut warning = None;
        let mut empty = false;
        while let Some(line) = lines.next() {
            if line.trim_end() == "Markdown Content:" {
                empty = lines.all(|s| s.trim().is_empty());
                break;
            }
            if warning.is_none() {
                warning = line
                    .strip_prefix("Warning: ")
                    .filter(|w| w.starts_with("Target URL returned error "));
            }
        }
        (warning, empty)
    } else {
        (None, false)
    };
    if let Some(status) = warning
        .and_then(|w| w.strip_prefix("Target URL returned error "))
        .and_then(|w| w.split([':', ' ']).next())
        .and_then(|code| code.parse::<u16>().ok())
        .filter(|s| (400..=599).contains(s))
    {
        out["target_http_status"] = json!(status);
        out["error_code"] = json!("TARGET_HTTP_ERROR");
        out["ok"] = json!(false);
    } else if empty_content {
        out["empty"] = json!(true);
        out["error_code"] = json!("EMPTY_RESPONSE");
        out["ok"] = json!(false);
    }
}

fn matches_feed_format(body: &str, format: Option<&str>) -> bool {
    let mut body = body.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    match format {
        Some("json") => {
            return serde_json::from_str::<Json>(body).is_ok_and(|feed| {
                feed["version"]
                    .as_str()
                    .is_some_and(|v| v.starts_with("https://jsonfeed.org/version/"))
                    && feed["items"].is_array()
            });
        }
        None | Some("rss" | "rss2" | "atom" | "xml") => {}
        // Preserve upstream formats outside the RSS/Atom/JSON Feed contract.
        Some(_) => return true,
    }
    loop {
        let ending = if body.starts_with("<?") {
            "?>"
        } else if body.starts_with("<!--") {
            "-->"
        } else {
            break;
        };
        let Some((_, rest)) = body.split_once(ending) else {
            return false;
        };
        body = rest.trim_start();
    }
    let root = body
        .strip_prefix('<')
        .and_then(|b| b.split([' ', '\t', '\r', '\n', '/', '>']).next());
    matches!(
        root.and_then(|tag| tag.rsplit(':').next()),
        Some("rss" | "feed" | "RDF")
    )
}

fn expect_body(mut payload: Json) -> Result<Json, String> {
    mark_empty(&mut payload, "raw_body", "EMPTY_RESPONSE");
    mark_access_restricted(&mut payload, "raw_body");
    clip_failed_body(&mut payload);
    Ok(payload)
}

fn one_search_output(mut payload: Json) -> Result<Json, String> {
    // One Search can report failure in its JSON envelope independently of
    // the process exit code. Keep stdout and transport diagnostics intact.
    if payload.get("error_code").is_none()
        && let Some(stdout) = payload["stdout"].as_str()
        && let Ok(reply) = json::parse(stdout)
        && reply["ok"] == false
    {
        let code = reply["error_code"]
            .as_str()
            .filter(|s| {
                (2..=81).contains(&s.len())
                    && s.as_bytes()[0].is_ascii_uppercase()
                    && s.bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            })
            .unwrap_or("ONE_SEARCH_FAILED");
        payload["ok"] = json!(false);
        payload["error_code"] = json!(code);
    }
    let mut out = expect_stdout(payload)?;
    if out["error_code"] == "NO_RESULTS" {
        out["empty"] = json!(true);
    }
    Ok(out)
}

fn expect_stdout(mut payload: Json) -> Result<Json, String> {
    mark_empty(&mut payload, "stdout", "EMPTY_OUTPUT");
    mark_access_restricted(&mut payload, "stdout");
    Ok(payload)
}

fn http_result(
    upstream: &str,
    url: &str,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    timeout: u64,
) -> Result<Json, String> {
    match http::request(method, url, headers, body, timeout) {
        Ok(resp) => {
            let ok = (200..300).contains(&resp.status);
            let mut payload = obj([
                ("upstream", Json::String(upstream.into())),
                ("endpoint", Json::String(url.into())),
                ("http_status", Json::from(resp.status)),
                ("elapsed_ms", Json::from(resp.elapsed_ms)),
                ("ok", Json::Bool(ok)),
                ("raw_body_original_bytes", Json::from(resp.original_bytes)),
                ("raw_body", Json::String(resp.body)),
            ]);
            if !ok {
                let code = if (300..400).contains(&resp.status) {
                    "UPSTREAM_REDIRECT_UNSUPPORTED"
                } else {
                    "UPSTREAM_HTTP_ERROR"
                };
                set_field(&mut payload, "error_code", Json::String(code.into()));
                clip_failed_body(&mut payload);
            }
            Ok(payload)
        }
        Err(err) => {
            // Configured-but-unreachable is distinct from NOT_CONFIGURED.
            let error_code = if err.starts_with("connection failed") {
                "CONNECTION_FAILED"
            } else if err.starts_with("only internal http://") {
                "UNSUPPORTED_URL_SCHEME"
            } else if err.contains("DNS resolution") || err.contains("no socket address") {
                "DNS_FAILED"
            } else {
                "UPSTREAM_ERROR"
            };
            Ok(obj([
                ("upstream", Json::String(upstream.into())),
                ("endpoint", Json::String(url.into())),
                ("ok", Json::Bool(false)),
                ("configured", Json::Bool(true)),
                ("error_code", Json::String(error_code.into())),
                ("error", Json::String(err)),
            ]))
        }
    }
}

// Drain both pipes concurrently. Waiting for the process before reading
// its output can block either stream once its pipe fills.
fn cli_output(cmd: &mut Command, timeout: Duration) -> std::io::Result<std::process::Output> {
    cli_io(cmd, timeout, None)
}

fn cli_io(
    cmd: &mut Command,
    timeout: Duration,
    input: Option<Vec<u8>>,
) -> std::io::Result<std::process::Output> {
    use std::io::{self, ErrorKind, Read};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};

    type PipeOutput = Receiver<io::Result<Vec<u8>>>;
    fn drain(mut pipe: impl io::Read + Send + 'static) -> io::Result<PipeOutput> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let mut bytes = Vec::new();
            let result = pipe.read_to_end(&mut bytes).map(|_| bytes);
            let _ = tx.send(result);
        })?;
        Ok(rx)
    }

    let start = Instant::now();
    let remaining = || timeout.saturating_sub(start.elapsed());
    let deadline = || io::Error::new(ErrorKind::TimedOut, "CLI request timed out");
    if timeout.is_zero() {
        return Err(deadline());
    }
    let limit = if input.is_some() {
        13_000_001
    } else {
        u64::MAX
    };
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let result = (|| {
        let stdout = drain(child.stdout.take().expect("piped stdout").take(limit))?;
        let stderr = drain(child.stderr.take().expect("piped stderr").take(limit))?;
        // A large HTML page may fill stdin while the child is writing stdout.
        // The same deadline covers the three pipes and the process exit.
        let written = if let Some(bytes) = input {
            let mut stdin = child.stdin.take().expect("piped stdin");
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new().spawn(move || {
                let _ = tx.send(stdin.write_all(&bytes).map(|_| Vec::new()));
            })?;
            Some(rx)
        } else {
            None
        };
        let receive = |rx: PipeOutput| match rx.recv_timeout(remaining()) {
            Ok(data) => data,
            Err(RecvTimeoutError::Timeout) => Err(deadline()),
            Err(RecvTimeoutError::Disconnected) => {
                Err(io::Error::other("CLI output reader stopped"))
            }
        };
        let stdout = receive(stdout)?;
        let stderr = receive(stderr)?;
        if let Some(written) = written {
            receive(written)?;
        }
        if stdout.len() as u64 >= limit || stderr.len() as u64 >= limit {
            return Err(io::Error::other("CLI output limit exceeded"));
        }
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(std::process::Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            let left = remaining();
            if left.is_zero() {
                return Err(deadline());
            }
            std::thread::sleep(left.min(Duration::from_millis(5)));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn cli_result(
    upstream: &str,
    bin: &str,
    args: &[String],
    timeout: Option<u64>,
) -> Result<Json, String> {
    let start = Instant::now();
    let mut command = background_sync(bin);
    command.args(args);
    let output = match timeout {
        Some(seconds) => cli_output(&mut command, Duration::from_secs(seconds)),
        None => command.output(),
    };
    match output {
        Ok(output) => {
            let elapsed_ms = start.elapsed().as_millis();
            let exit_code = Json::from(output.status.code());
            Ok(obj([
                ("upstream", Json::String(upstream.into())),
                ("binary", Json::String(bin.into())),
                ("ok", Json::Bool(output.status.success())),
                ("exit_code", exit_code),
                ("elapsed_ms", Json::from(elapsed_ms)),
                (
                    "stdout",
                    Json::String(String::from_utf8_lossy(&output.stdout).into_owned()),
                ),
                (
                    "stderr",
                    Json::String(String::from_utf8_lossy(&output.stderr).into_owned()),
                ),
            ]))
        }
        Err(err) if err.kind() == std::io::ErrorKind::TimedOut => Ok(json!({
            "upstream": upstream, "binary": bin, "ok": false, "error_code": "TIMEOUT",
            "elapsed_ms": start.elapsed().as_millis(), "error": err.to_string()
        })),
        Err(err) => {
            let missing = err.kind() == std::io::ErrorKind::NotFound;
            Ok(obj([
                ("upstream", Json::String(upstream.into())),
                ("binary", Json::String(bin.into())),
                ("ok", Json::Bool(false)),
                ("configured", Json::Bool(!missing)),
                (
                    "error_code",
                    Json::String(if missing {
                        "PROGRAM_NOT_FOUND".into()
                    } else {
                        "PROGRAM_FAILED".into()
                    }),
                ),
                ("error", Json::String(err.to_string())),
            ]))
        }
    }
}

fn check_gallery_dl_dump(out: &mut Json) {
    if out["ok"] != true {
        return;
    }
    let raw = out["stdout"].as_str().unwrap_or_default();
    let Ok(Json::Array(rows)) = json::parse(raw) else {
        out["ok"] = json!(false);
        out["error_code"] = json!("INVALID_RESPONSE");
        out["message"] = json!("gallery-dl dump_json returned a non-JSON or non-array response.");
        return;
    };
    let mut valid_count = 0usize;
    let mut error_count = 0usize;
    let mut first_message: Option<String> = None;
    for row in &rows {
        let Some(arr) = row.as_array() else {
            valid_count += 1;
            continue;
        };
        let is_num_error = arr.first().and_then(Json::as_i64) == Some(-1);
        let is_http_error = arr.first().and_then(Json::as_str) == Some("HttpError");
        if is_num_error || is_http_error {
            error_count += 1;
            if first_message.is_none() {
                first_message = if is_num_error {
                    arr.get(1)
                        .and_then(|v| {
                            v.get("message")
                                .or_else(|| v.get("error"))
                                .and_then(Json::as_str)
                        })
                        .map(String::from)
                } else {
                    arr.get(1).and_then(|v| {
                        v.as_str()
                            .map(String::from)
                            .or_else(|| {
                                v.get("message")
                                    .or_else(|| v.get("error"))
                                    .and_then(Json::as_str)
                                    .map(String::from)
                            })
                    })
                };
            }
        } else {
            valid_count += 1;
        }
    }
    if error_count > 0 {
        out["ok"] = json!(false);
        out["error_code"] = json!("UPSTREAM_EXTRACTOR_ERROR");
        if valid_count > 0 {
            out["partial"] = json!(true);
        }
        if let Some(msg) = first_message {
            out["message"] = json!(msg);
        }
    }
}

fn check_rpc_reply(out: &mut Json) {
    if out["ok"] != true {
        return;
    }
    let code = match json::parse(out["raw_body"].as_str().unwrap_or_default()) {
        Ok(reply) if reply["jsonrpc"] == "2.0" && reply["id"] == "joons-search" => {
            // A present JSON null result is valid. A missing result is not.
            match (reply.get("result"), reply.get("error")) {
                (Some(_), None) => return,
                (None, Some(e)) if e.is_object() => "UPSTREAM_RPC_ERROR",
                _ => "INVALID_RPC_RESPONSE",
            }
        }
        _ => "INVALID_RPC_RESPONSE",
    };
    out["ok"] = json!(false);
    out["error_code"] = json!(code);
}

fn req_str<'a>(args: &'a Json, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing required non-empty string argument '{key}'"))
}

fn optional_str<'a>(args: &'a Json, key: &str) -> Result<Option<&'a str>, String> {
    args.get(key)
        .map(|v| v.as_str().ok_or_else(|| format!("{key} must be a string")))
        .transpose()
}

fn optional_bool(args: &Json, key: &str) -> Result<Option<bool>, String> {
    args.get(key)
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| format!("{key} must be a boolean"))
        })
        .transpose()
}

fn bound_url_echo(out: &mut Json, url: &str) {
    const MAX_ECHO_CHARS: usize = 160;
    if url.chars().count() <= MAX_ECHO_CHARS {
        return;
    }
    let short: String = url.chars().take(MAX_ECHO_CHARS).collect();
    let replacement = format!("{short}...(truncated)");
    let mut changed = false;
    for field in ["stderr", "stdout", "error", "message", "display_error"] {
        if field == "stdout" && out["ok"] == true {
            continue;
        }
        let Some(text) = out.get(field).and_then(Json::as_str) else {
            continue;
        };
        if text.contains(url) {
            out[field] = Json::String(text.replace(url, &replacement));
            changed = true;
        }
    }
    if changed {
        out["url_echo_truncated"] = Json::Bool(true);
        out["truncated"] = Json::Bool(true);
    }
}

fn invalid_ascii_whitespace(argument: &str) -> Json {
    json!({
        "ok": false,
        "error_code": "INVALID_ARGUMENTS",
        "argument": argument,
        "error": format!("{argument} must not contain ASCII whitespace")
    })
}

fn mark_openserp_results(out: &mut Json) {
    if out["ok"] != true {
        return;
    }
    let Some(parsed) = out["raw_body"].as_str().and_then(|s| json::parse(s).ok()) else {
        out["ok"] = json!(false);
        out["error_code"] = json!("INVALID_RESPONSE");
        out["message"] = json!("OpenSERP returned a non-JSON response.");
        return;
    };
    let count = if let Some(rows) = parsed.as_array() {
        rows.len()
    } else if let Some(rows) = parsed.get("results").and_then(Json::as_array) {
        rows.len()
    } else {
        return;
    };
    out["result_count"] = json!(count);
    out["empty"] = json!(count == 0);
}

fn check_path(path: &str, key: &str) -> Result<(), String> {
    if !path.starts_with('/') || path.contains(['\r', '\n', '#']) {
        return Err(format!(
            "{key} must start with '/' and contain no line breaks or fragment"
        ));
    }
    // Service paths are joined to a configured origin. Nested URLs are valid
    // query values, so only inspect path components for separators and parents.
    if key == "path" {
        let route = path.split('?').next().unwrap_or_default();
        if path.chars().any(|c| c.is_control() || c.is_whitespace())
            || route.contains("//")
            || route.contains('\\')
            || route.split('/').any(|s| {
                s == ".." || (s.contains('%') && s.replace("%2E", ".").replace("%2e", ".") == "..")
            })
        {
            return Err("path contains whitespace, a control character, a repeated or invalid separator, or a parent segment".into());
        }
    }
    Ok(())
}

fn append_opt_param(qs: &mut String, key: &str, val: Option<&str>) {
    if let Some(s) = val.filter(|s| !s.is_empty()) {
        qs.push('&');
        qs.push_str(key);
        qs.push('=');
        qs.push_str(&json::url_encode(s));
    }
}

fn append_opt_raw(qs: &mut String, key: &str, val: Option<&Json>) {
    if let Some(Json::Number(n)) = val {
        qs.push('&');
        qs.push_str(key);
        qs.push('=');
        qs.push_str(&n.to_string());
    }
}

fn bt_is_loopback(url: &str) -> bool {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .map(|h| format!("{h}]"))
            .unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "[::1]"
    )
}

fn bt_curl(
    url: &str,
    method: &str,
    cookie_jar: Option<&std::path::Path>,
    save_cookie: bool,
    form_fields: &[(&str, &str)],
    multipart_file: Option<(&str, &str)>,
    timeout_secs: u64,
) -> Result<(u16, String), String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-X")
        .arg(method)
        .arg("-w")
        .arg("\n%{http_code}");
    if let Some(jar) = cookie_jar {
        if save_cookie {
            cmd.arg("-c").arg(jar);
        } else if jar.is_file() {
            cmd.arg("-b").arg(jar);
        }
    }
    if let Some((field, path)) = multipart_file {
        for (k, v) in form_fields {
            cmd.arg("-F").arg(format!("{k}={v}"));
        }
        cmd.arg("-F").arg(format!("{field}=@{path}"));
    } else {
        for (k, v) in form_fields {
            cmd.arg("--data-urlencode").arg(format!("{k}={v}"));
        }
    }
    cmd.arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run curl for bolttorrent: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("curl exited with status {}", out.status)
        } else {
            err
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code_str) = match text.rsplit_once('\n') {
        Some((b, c)) => (b.to_string(), c.trim()),
        None => (String::new(), text.trim()),
    };
    let status = code_str.parse::<u16>().unwrap_or(0);
    Ok((status, body))
}

fn bt_parse_body(body: &str) -> Json {
    json::parse(body).unwrap_or_else(|_| Json::String(body.trim().to_string()))
}

fn bolttorrent_call(args: &Json, timeout_secs: u64) -> Result<Json, String> {
    let action = req_str(args, "action")?;
    if let Err(payload) =
        validate::require_allowed("action", action, validate::BOLTTORRENT_ACTIONS)
    {
        return Ok(payload);
    }

    // Enforce delete_files approval before touching network or config.
    if action == "delete" {
        let delete_files = optional_bool(args, "delete_files")?.unwrap_or(false);
        let approve = optional_bool(args, "approve_delete_files")?.unwrap_or(false);
        if delete_files && !approve {
            return Ok(obj([
                ("ok", Json::Bool(false)),
                ("upstream", Json::String("bolttorrent".into())),
                ("error_code", Json::String("APPROVAL_REQUIRED".into())),
                (
                    "message",
                    Json::String(
                        "delete_files=true deletes downloaded files on disk; pass approve_delete_files=true after explicit user approval"
                            .into(),
                    ),
                ),
            ]));
        }
    }

    let mut dl = None;
    let mut up = None;
    match action {
        "add" => {
            if args.get("urls").is_none() && args.get("torrent_path").is_none() {
                return Err("action='add' requires 'urls' or 'torrent_path'".into());
            }
            for key in ["urls", "torrent_path", "savepath"] {
                if args.get(key).is_some() {
                    req_str(args, key)?;
                }
            }
        }
        "set_limits" => {
            if args.get("hashes").is_some() {
                req_str(args, "hashes")?;
            }
            let limit = |key: &str| {
                args.get(key)
                    .map(|v| {
                        v.as_i64()
                            .filter(|&n| n >= 0)
                            .ok_or_else(|| format!("{key} must be an integer >= 0"))
                    })
                    .transpose()
            };
            dl = limit("dl_limit")?;
            up = limit("up_limit")?;
            if dl.is_none() && up.is_none() {
                return Err("action='set_limits' requires 'dl_limit' and/or 'up_limit'".into());
            }
        }
        _ => {}
    }
    let base_raw = match configured_base(
        "BOLTTORRENT_URL",
        "bolttorrent",
        "http://127.0.0.1:8080",
    ) {
        Ok(b) => b,
        Err(payload) => return Ok(payload),
    };
    let base = base_raw.trim_end_matches('/');

    let allow_remote = env::var("BOLTTORRENT_ALLOW_REMOTE").as_deref() == Ok("1");
    if !allow_remote && !bt_is_loopback(base) {
        return Ok(obj([
            ("ok", Json::Bool(false)),
            ("upstream", Json::String("bolttorrent".into())),
            ("error_code", Json::String("LOCALHOST_ONLY".into())),
            (
                "message",
                Json::String(
                    "BOLTTORRENT_URL must point to localhost/127.0.0.1 unless BOLTTORRENT_ALLOW_REMOTE=1 is explicitly set"
                        .into(),
                ),
            ),
        ]));
    }

    // Optional cookie auth when BOLTTORRENT_PASS is set.
    let mut jar_path: Option<std::path::PathBuf> = None;
    if let Ok(pass) = env::var("BOLTTORRENT_PASS")
        && !pass.is_empty()
    {
        let user = env::var("BOLTTORRENT_USER").unwrap_or_else(|_| "admin".into());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let jar = env::temp_dir().join(format!(
            "joons-bt-cookie-{}-{nanos}.txt",
            std::process::id()
        ));
        let login_res = bt_curl(
            &format!("{base}/api/v2/auth/login"),
            "POST",
            Some(&jar),
            true,
            &[("username", user.as_str()), ("password", pass.as_str())],
            None,
            timeout_secs,
        );
        match login_res {
            Ok((200, ref body)) if body.trim() == "Ok." => {
                jar_path = Some(jar);
            }
            Ok((status, body)) => {
                let _ = std::fs::remove_file(&jar);
                return Ok(obj([
                    ("ok", Json::Bool(false)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("error_code", Json::String("AUTH_FAILED".into())),
                    ("status", Json::from(status as i64)),
                    ("message", Json::String(body.trim().to_string())),
                ]));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&jar);
                return Ok(obj([
                    ("ok", Json::Bool(false)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("error_code", Json::String("UPSTREAM_ERROR".into())),
                    ("message", Json::String(e)),
                ]));
            }
        }
    }

    let result = (|| -> Result<Json, String> {
        let jar = jar_path.as_deref();
        match action {
            "status" => {
                let (s1, ver) = bt_curl(
                    &format!("{base}/api/v2/app/version"),
                    "GET",
                    jar,
                    false,
                    &[],
                    None,
                    timeout_secs,
                )?;
                if s1 != 200 {
                    return Ok(obj([
                        ("ok", Json::Bool(false)),
                        ("upstream", Json::String("bolttorrent".into())),
                        ("status", Json::from(s1 as i64)),
                        (
                            "error_code",
                            Json::String(if s1 == 403 { "AUTH_REQUIRED" } else { "UPSTREAM_ERROR" }.into()),
                        ),
                        ("body", Json::String(ver.trim().to_string())),
                    ]));
                }
                let (_, api_ver) = bt_curl(
                    &format!("{base}/api/v2/app/webapiVersion"),
                    "GET",
                    jar,
                    false,
                    &[],
                    None,
                    timeout_secs,
                )?;
                let (_, transfer) = bt_curl(
                    &format!("{base}/api/v2/transfer/info"),
                    "GET",
                    jar,
                    false,
                    &[],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(true)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("status".into())),
                    ("version", Json::String(ver.trim().to_string())),
                    ("webapi_version", Json::String(api_ver.trim().to_string())),
                    ("transfer", bt_parse_body(&transfer)),
                ]))
            }
            "list" => {
                let mut url = format!("{base}/api/v2/torrents/info");
                let mut qs = Vec::new();
                if let Some(f) = optional_str(args, "filter")? {
                    qs.push(format!("filter={}", json::url_encode(f)));
                }
                if let Some(c) = optional_str(args, "category")? {
                    qs.push(format!("category={}", json::url_encode(c)));
                }
                if !qs.is_empty() {
                    url.push('?');
                    url.push_str(&qs.join("&"));
                }
                let (st, body) = bt_curl(&url, "GET", jar, false, &[], None, timeout_secs)?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("list".into())),
                    ("status", Json::from(st as i64)),
                    ("data", bt_parse_body(&body)),
                ]))
            }
            "add" => {
                let urls = optional_str(args, "urls")?;
                let torrent_path = optional_str(args, "torrent_path")?;
                if let Some(tp) = torrent_path
                    && !std::path::Path::new(tp).is_file()
                {
                    return Err(format!("torrent_path does not exist: {tp}"));
                }
                // Auto-download and seeding stay paused by default unless explicitly opted in.
                let paused = optional_bool(args, "paused")?.unwrap_or(true);
                let paused_str = if paused { "true" } else { "false" };
                let mut fields: Vec<(&str, &str)> =
                    vec![("paused", paused_str), ("stopped", paused_str)];
                if let Some(u) = urls {
                    fields.push(("urls", u));
                }
                if let Some(sp) = optional_str(args, "savepath")? {
                    fields.push(("savepath", sp));
                }
                if let Some(cat) = optional_str(args, "category")? {
                    fields.push(("category", cat));
                }
                let mp = torrent_path.map(|p| ("torrents", p));
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/torrents/add"),
                    "POST",
                    jar,
                    false,
                    &fields,
                    mp,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool((200..300).contains(&st))),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("add".into())),
                    ("paused_default_applied", Json::Bool(paused)),
                    ("status", Json::from(st as i64)),
                    ("data", bt_parse_body(&body)),
                ]))
            }
            "pause" | "resume" => {
                let hashes = req_str(args, "hashes")?;
                let ep = if action == "pause" {
                    "torrents/stop"
                } else {
                    "torrents/start"
                };
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/{ep}"),
                    "POST",
                    jar,
                    false,
                    &[("hashes", hashes)],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String(action.into())),
                    ("status", Json::from(st as i64)),
                    ("body", Json::String(body.trim().to_string())),
                ]))
            }
            "delete" => {
                let hashes = req_str(args, "hashes")?;
                let delete_files = optional_bool(args, "delete_files")?.unwrap_or(false);
                let df = if delete_files { "true" } else { "false" };
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/torrents/delete"),
                    "POST",
                    jar,
                    false,
                    &[("hashes", hashes), ("deleteFiles", df)],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("delete".into())),
                    ("delete_files", Json::Bool(delete_files)),
                    ("status", Json::from(st as i64)),
                    ("body", Json::String(body.trim().to_string())),
                ]))
            }
            "set_limits" => {
                let hashes = optional_str(args, "hashes")?;
                let mut ok = true;
                let mut statuses = Vec::new();
                if let Some(v) = dl {
                    let vs = v.to_string();
                    let (ep, fields): (&str, Vec<(&str, &str)>) = match hashes {
                        Some(h) => ("torrents/setDownloadLimit", vec![("hashes", h), ("limit", &vs)]),
                        None => ("transfer/setDownloadLimit", vec![("limit", &vs)]),
                    };
                    let (st, _) = bt_curl(
                        &format!("{base}/api/v2/{ep}"),
                        "POST",
                        jar,
                        false,
                        &fields,
                        None,
                        timeout_secs,
                    )?;
                    ok = ok && st == 200;
                    statuses.push(("dl_status", Json::from(st as i64)));
                }
                if let Some(v) = up {
                    let vs = v.to_string();
                    let (ep, fields): (&str, Vec<(&str, &str)>) = match hashes {
                        Some(h) => ("torrents/setUploadLimit", vec![("hashes", h), ("limit", &vs)]),
                        None => ("transfer/setUploadLimit", vec![("limit", &vs)]),
                    };
                    let (st, _) = bt_curl(
                        &format!("{base}/api/v2/{ep}"),
                        "POST",
                        jar,
                        false,
                        &fields,
                        None,
                        timeout_secs,
                    )?;
                    ok = ok && st == 200;
                    statuses.push(("up_status", Json::from(st as i64)));
                }
                let mut map = serde_json::Map::new();
                map.insert("ok".into(), Json::Bool(ok));
                map.insert("upstream".into(), Json::String("bolttorrent".into()));
                map.insert("action".into(), Json::String("set_limits".into()));
                for (k, v) in statuses {
                    map.insert(k.into(), v);
                }
                Ok(Json::Object(map))
            }
            "preferences" => {
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/app/preferences"),
                    "GET",
                    jar,
                    false,
                    &[],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("preferences".into())),
                    ("status", Json::from(st as i64)),
                    ("data", bt_parse_body(&body)),
                ]))
            }
            "set_save_path" => {
                let savepath = req_str(args, "savepath")?;
                let payload = obj([("save_path", Json::String(savepath.into()))]).to_string();
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/app/setPreferences"),
                    "POST",
                    jar,
                    false,
                    &[("json", &payload)],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("set_save_path".into())),
                    ("status", Json::from(st as i64)),
                    ("body", Json::String(body.trim().to_string())),
                ]))
            }
            "rss_list" => {
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/rss/items?withData=true"),
                    "GET",
                    jar,
                    false,
                    &[],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("rss_list".into())),
                    ("status", Json::from(st as i64)),
                    ("data", bt_parse_body(&body)),
                ]))
            }
            "rss_add_feed" => {
                let feed_url = req_str(args, "feed_url")?;
                let mut fields = vec![("url", feed_url)];
                if let Some(fp) = optional_str(args, "feed_path")? {
                    fields.push(("path", fp));
                }
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/rss/addFeed"),
                    "POST",
                    jar,
                    false,
                    &fields,
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("rss_add_feed".into())),
                    ("status", Json::from(st as i64)),
                    ("body", Json::String(body.trim().to_string())),
                ]))
            }
            "rss_remove" => {
                let feed_path = req_str(args, "feed_path")?;
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/rss/removeItem"),
                    "POST",
                    jar,
                    false,
                    &[("path", feed_path)],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("rss_remove".into())),
                    ("status", Json::from(st as i64)),
                    ("body", Json::String(body.trim().to_string())),
                ]))
            }
            "rss_rules" => {
                let (st, body) = bt_curl(
                    &format!("{base}/api/v2/rss/rules"),
                    "GET",
                    jar,
                    false,
                    &[],
                    None,
                    timeout_secs,
                )?;
                Ok(obj([
                    ("ok", Json::Bool(st == 200)),
                    ("upstream", Json::String("bolttorrent".into())),
                    ("action", Json::String("rss_rules".into())),
                    ("status", Json::from(st as i64)),
                    ("data", bt_parse_body(&body)),
                ]))
            }
            _ => unreachable!("validated above"),
        }
    })();

    if let Some(jar) = jar_path {
        let _ = std::fs::remove_file(jar);
    }
    result
}

fn tool_def(name: &str, description: &str, input_schema: Json) -> Json {
    // Write/control tools keep approval; read tools are declared honestly.
    let read_only = !matches!(
        name,
        "search.apify"
            | "fetch.firecrawl"
            | "fetch.crawl4ai"
            | "cn.wechat"
            | "watch.changedetection"
            | "archive.archivebox"
            | "feed.horizon"
            | "download.aria2"
            | "download.gallery_dl"
            | "download.bolttorrent"
    );
    obj([
        ("name", Json::String(name.into())),
        ("description", Json::String(description.into())),
        ("inputSchema", input_schema),
        (
            "annotations",
            obj([
                ("readOnlyHint", Json::Bool(read_only)),
                ("destructiveHint", Json::Bool(!read_only)),
                ("idempotentHint", Json::Bool(read_only)),
                ("openWorldHint", Json::Bool(true)),
            ]),
        ),
    ])
}

fn str_prop(description: &str) -> Json {
    obj([
        ("type", Json::String("string".into())),
        ("description", Json::String(description.into())),
    ])
}

fn int_prop(description: &str) -> Json {
    obj([
        ("type", Json::String("integer".into())),
        ("description", Json::String(description.into())),
    ])
}

/// Keep CLI children off the interactive desktop, including redirected commands.
fn background_sync(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = command;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }
    #[cfg(not(windows))]
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn tokyo_only_accepts_explicit_single_region_search() {
        let mut args = json!({"query":"example","route":"tokyo"});
        for fallback in [None, Some("deny")] {
            if let Some(mode) = fallback {
                args["fallback"] = json!(mode);
            }
            let mut seen = vec![];
            let result = routed("search.web", &args, |host, engine, _| {
                seen.push((host, engine));
                json!({"ok":false,"error_code":"NOT_CONFIGURED"})
            })
            .expect("explicit Tokyo should be routable");
            assert_eq!(seen, [("tokyo", "searxng")]);
            assert_eq!(result["fallback_used"], false);
            assert_eq!(result["attempts"][0]["requested_host"], "tokyo");
        }
        for (name, args) in [
            (
                "search.web",
                json!({"route":"tokyo","query":"x","fallback":"allow"}),
            ),
            (
                "search.web",
                json!({"route":"tokyo","query":"x","egress_require":"cn_direct"}),
            ),
            (
                "fetch.extract",
                json!({"route":"tokyo","url":"https://example.org/"}),
            ),
        ] {
            let rejected = routed(name, &args, |_, _, _| panic!("must reject before dispatch"));
            assert!(
                rejected.is_err()
                    || rejected
                        .as_ref()
                        .is_ok_and(|v| v["ok"] == false && v["error_code"] == "INVALID_ARGUMENT"),
                "{name} {args}"
            );
        }
    }

    #[test]
    fn tokyo_never_enters_default_search_order() {
        for (first, expected) in [
            ("auto", vec!["seattle", "frankfurt"]),
            ("frankfurt", vec!["frankfurt", "seattle"]),
            ("shanghai", vec!["shanghai", "seattle", "frankfurt"]),
        ] {
            let mut seen = vec![];
            routed(
                "search.web",
                &json!({"query":"x","route":first}),
                |h, _, _| {
                    seen.push(h);
                    json!({"ok":false,"error_code":"TIMEOUT"})
                },
            )
            .unwrap();
            assert_eq!(seen, expected);
        }
    }

    #[test]
    fn explicit_filters_do_not_disappear_before_dispatch() {
        assert!(req_str(&json!({"query":" \t "}), "query").is_err());
        for key in ["language", "categories", "engines", "time_range"] {
            let args = json!({"query":"fixture", (key):false});
            assert!(
                searx_once("http://127.0.0.1:1", "test", &args, 0)
                    .unwrap_err()
                    .contains(key)
            );
        }
        for (tool, args, key) in [
            (
                "search.openserp",
                json!({"engine":"bing","text":"q","region":null}),
                "region",
            ),
            (
                "search.openserp",
                json!({"engine":"bing","text":"q","lang":3}),
                "lang",
            ),
            (
                "fetch.crawl4ai",
                json!({"url":"https://fixture.invalid","endpoint":true}),
                "endpoint",
            ),
            (
                "feed.rsshub",
                json!({"route":"/some","format":[]}),
                "format",
            ),
            (
                "cn.wechat",
                json!({"path":"/some","method":"OTHER"}),
                "method",
            ),
            ("cn.wechat", json!({"path":"/some","body":{}}), "body"),
            ("cn.wechat", json!({"path":"some"}), "path"),
            (
                "download.aria2",
                json!({"method":"aria2.getGlobalStat","params_json":"{}"}),
                "params_json",
            ),
        ] {
            let rejected = call_tool(tool, &args).unwrap();
            assert_eq!(rejected["ok"], false, "{tool} {key}");
            assert!(
                rejected["error"].as_str().unwrap_or("").contains(key)
                    || rejected["argument"] == key,
                "{tool} {key} {rejected}"
            );
        }
    }

    #[test]
    fn feed_accepts_the_format_only_once_including_encoded_names() {
        for args in [
            json!({"route":"/feed?format=rss&format=json"}),
            json!({"route":"/feed?x=1&%66ormat=json","format":"rss"}),
            json!({"route":"/feed?format","format":"json"}),
        ] {
            let rejected = call_tool("feed.rsshub", &args).unwrap();
            assert_eq!(rejected["ok"], false);
            assert!(
                rejected["error"].as_str().unwrap_or("").contains("format"),
                "{rejected}"
            );
        }
    }

    #[test]
    fn aria2_checks_the_reply_inside_an_http_success() {
        let mut unavailable = json!({"ok":false,"http_status":503,"error_code":"UPSTREAM_HTTP_ERROR","raw_body":"busy"});
        let original = unavailable.clone();
        check_rpc_reply(&mut unavailable);
        assert_eq!(unavailable, original);
        for (body, error) in [
            (r#"{"jsonrpc":"2.0","id":"joons-search","result":[]}"#, None),
            (
                r#"{"jsonrpc":"2.0","id":"joons-search","result":null}"#,
                None,
            ),
            (
                r#"{"jsonrpc":"2.0","id":"joons-search","error":{"code":1,"message":"fixture"}}"#,
                Some("UPSTREAM_RPC_ERROR"),
            ),
            (
                r#"{"jsonrpc":"2.0","id":"other","result":[]}"#,
                Some("INVALID_RPC_RESPONSE"),
            ),
            (
                r#"{"jsonrpc":"2.0","id":"joons-search","result":1,"error":null}"#,
                Some("INVALID_RPC_RESPONSE"),
            ),
            (
                r#"{"jsonrpc":"2.0","id":"joons-search"}"#,
                Some("INVALID_RPC_RESPONSE"),
            ),
            ("<html>maintenance</html>", Some("INVALID_RPC_RESPONSE")),
        ] {
            let mut response = json!({"ok":true,"http_status":200,"raw_body":body});
            check_rpc_reply(&mut response);
            assert_eq!(response["raw_body"], body);
            assert_eq!(response["ok"], error.is_none(), "{body}");
            assert_eq!(response["error_code"].as_str(), error);
        }
    }

    #[test]
    fn openserp_extract_is_optional_and_bounded() {
        // Empty text stops every accepted value before any upstream access.
        let mut args = json!({"engine": "bing", "text": " "});
        let call = |args: &Json| {
            call_tool("search.openserp", args).unwrap()["error"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(call(&args), "empty query");
        for bad in [
            json!(-1),
            json!(6),
            json!(1.25),
            json!("1"),
            json!(false),
            Json::Null,
        ] {
            args["extract"] = bad;
            assert_eq!(call(&args), "extract must be an integer from 0 to 5");
        }
        for n in [0, 5] {
            args["extract"] = json!(n);
            assert_eq!(call(&args), "empty query");
            let mut qs = String::new();
            append_opt_raw(&mut qs, "extract", args.get("extract"));
            assert_eq!(qs, format!("&extract={n}"));
        }
        let tools = list_tools();
        let tool = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "search.openserp")
            .unwrap();
        let prop = &tool["inputSchema"]["properties"]["extract"];
        assert_eq!(prop["type"], "integer");
        assert_eq!(prop["minimum"], 0);
        assert_eq!(prop["maximum"], 5);
    }

    #[test]
    fn explicit_invalid_options_never_select_defaults() {
        for (tool, input, field) in [
            (
                "search.searxng_global",
                r#"{"q":"q","region":false}"#,
                "region",
            ),
            (
                "fetch.jina",
                r#"{"url":"https://example.org","accept":false}"#,
                "accept",
            ),
            (
                "search.openserp",
                r#"{"engine":"bing","text":"q","limit":"1"}"#,
                "limit",
            ),
        ] {
            let rejected = call_tool(tool, &json::parse(input).unwrap()).unwrap();
            assert_eq!(rejected["ok"], false);
            assert!(
                rejected["error"].as_str().unwrap_or("").contains(field),
                "{rejected}"
            );
        }
    }
    #[test]
    fn routed_fetch_respects_origin_and_fixed_exit() {
        let mut a = serde_json::json!({"url":"https://mp.weixin.qq.com/s/article"});
        let mut seen = Vec::new();
        let out = routed("fetch.extract", &a, |host, _, _| {
            seen.push(host);
            if host == "shanghai" {
                serde_json::json!({"ok":false,"error_code":"TIMEOUT"})
            } else {
                serde_json::json!({"ok":true,"raw_body":"article"})
            }
        })
        .unwrap();
        assert_eq!(seen, ["shanghai", "seattle"]);
        assert_eq!(out["attempts"][0]["error_code"], "TIMEOUT");
        assert_eq!(out["fallback_used"], true);
        for (key, value) in [("egress_require", "cn_direct"), ("fallback", "deny")] {
            a[key] = s(value);
            let out = routed("fetch.extract", &a, |host, _, _| {
                assert_eq!(host, "shanghai");
                serde_json::json!({"ok":false,"error_code":"EGRESS_UNVERIFIED"})
            })
            .unwrap();
            assert_eq!(out["attempts"].as_array().unwrap().len(), 1);
            a.as_object_mut().unwrap().remove(key);
        }
        for (url, expected) in [
            ("https://news.qq.com/a", "shanghai"),
            ("https://www.news.cn/", "shanghai"),
            ("https://futures.100ppi.com/show-12.html", "shanghai"),
            ("https://not100ppi.com/", "seattle"),
            ("https://mp.weixin.qq.com.example.org/?qq.com", "seattle"),
        ] {
            a["url"] = s(url);
            let out = routed("fetch.extract", &a, |host, _, _| {
                assert_eq!(host, expected);
                serde_json::json!({"ok":true,"raw_body":"article"})
            })
            .unwrap();
            assert_eq!(out["fallback_used"], false);
        }
    }

    #[test]
    fn routed_fetch_changes_engine_after_first_failure() {
        let args = serde_json::json!({"url":"https://example.org/"});
        let out = routed("fetch.extract", &args, |host, engine, seconds| {
            if host == "seattle" {
                assert!(seconds < 45);
                serde_json::json!({"ok":false,"error_code":"TIMEOUT"})
            } else {
                assert_eq!(engine, "trafilatura");
                serde_json::json!({"ok":true,"raw_body":"alternate article"})
            }
        })
        .unwrap();
        assert_eq!(out["attempts"][1]["requested_host"], "frankfurt");
        assert_eq!(out["attempts"][1]["engine"], "trafilatura");
        assert_eq!(out["raw_body"], "alternate article");
    }

    #[test]
    fn preview_preserves_indices_and_handles_unsegmented_text() {
        let rows = json!({"results":[{"title":"2027 calendar"},{"title":"coating","content":"extrusion"},{"title":"TAPPI extrusion coating"},{"title":"挤出涂布技术指南"}]});
        let out = json!({"raw_body":rows.to_string()});
        let hit = link_matches("2027 TAPPI extrusion coating", &out).unwrap();
        assert_eq!(hit["indices"], json!([2, 1]));
        assert_eq!(hit["year_missing"], true);
        assert_eq!(hit["top_matches"][0]["index"], 2);
        assert_eq!(
            link_matches("挤出涂布 技术", &out).unwrap()["indices"],
            json!([3])
        );
    }

    #[test]
    fn web_results_weak_lexical_match_has_zero_valid_results_and_low_relevance() {
        let args = json!({"query":"zxqwvkj98765nonexistentterm12345","fallback":"deny"});
        let page = routed("search.web", &args, |_, _, _| {
            annotate_searxng(searxng_payload(
                r#"{"results":[{"title":"Oil prices","url":"https://example.org/oil"},{"title":"Gold prices","url":"https://example.org/gold"}]}"#,
            ))
        })
        .unwrap();
        let out = finalize_search_result("search.web", &args, web_results::present(&args, page));
        assert_eq!(out["lexical_match"]["weak"], true);
        assert_eq!(out["lexical_match"]["matching_count"], 0);
        assert_eq!(out["valid_result_count"], 0);
        assert_eq!(out["low_relevance"], true);
        assert_eq!(out["result_count"], 2);
        assert_eq!(out["results"][0]["title"], "Oil prices");

        let args = json!({"query":"oil prices","fallback":"deny"});
        let page = routed("search.web", &args, |_, _, _| {
            annotate_searxng(searxng_payload(
                r#"{"results":[{"title":"Oil prices","url":"https://example.org/oil"}]}"#,
            ))
        })
        .unwrap();
        let out = finalize_search_result("search.web", &args, web_results::present(&args, page));
        assert_eq!(out["lexical_match"]["weak"], false);
        assert_eq!(out["valid_result_count"], 1);
        assert!(out.get("low_relevance").is_none());
    }

    #[test]
    fn single_term_overlap_distinguishes_unrelated_results_from_short_queries() {
        let args = json!({"query":"zxqwvkj98765nonexistentterm12345","fallback":"deny"});
        let out = routed("search.web", &args, |_, _, _| {
            annotate_searxng(searxng_payload(
                r#"{"results":[{"title":"Oil prices","url":"https://example.org/oil"}]}"#,
            ))
        })
        .unwrap();
        assert_eq!(out["lexical_match"]["matching_count"], 0);
        assert_eq!(out["attempts"][0]["error_code"], "LOW_KEYWORD_OVERLAP");
        assert_eq!(out["partial"], true);
        assert_eq!(link_matches("oil", &out).unwrap()["matching_count"], 1);
        assert!(link_matches("a", &out).is_none());
        assert!(link_matches("的", &out).is_none());
    }

    #[test]
    fn china_results_exclude_only_bare_homepages() {
        let raw = r#"{"results":[{"url":"https://m.163.com/"},{"url":"https://www.ithome.com"},{"url":"https://m.163.com/?id=2"},{"url":"https://m.163.com/#article"},{"url":"https://m.163.com/news"}]}"#;
        let port = serve_once("200 OK", raw);
        let named = searx_once(
            &format!("http://127.0.0.1:{port}"),
            "searxng_cn",
            &json!({"query":"news"}),
            5,
        )
        .unwrap();
        let routed = web_results::present(
            &json!({"query":"news","target_region":"china"}),
            json!({"ok":true,"raw_body":raw}),
        );
        for out in [named, routed] {
            assert_eq!(out["valid_result_count"], 3);
            assert_eq!(out["result_quality"]["homepage"], 2);
            assert_eq!(out["result_quality"]["original_indices"], json!([2, 3, 4]));
            assert_eq!(out["partial"], true);
        }
    }

    #[test]
    fn global_searxng_excludes_hostless_links_and_reindexes_sources() {
        let port = serve_once(
            "200 OK",
            r#"{"results":[{"url":"http:///url?opi=123","engine":"google"},{"url":"https://example.org/news","engine":"bing"}]}"#,
        );
        let out = searx_once(
            &format!("http://127.0.0.1:{port}"),
            "searxng_global:seattle",
            &json!({"query":"news"}),
            5,
        )
        .unwrap();
        assert_eq!(out["result_count"], 1);
        assert_eq!(out["result_sources"][0]["engine"], "bing");
        assert!(!out["raw_body"].as_str().unwrap().contains("http:///url"));
        assert_eq!(out["result_quality"]["invalid_url"], 1);
    }

    #[test]
    fn year_only_results_do_not_outrank_a_keyword_match() {
        let args = json!({"query":"2027 TAPPI extrusion coating"});
        let out = routed("search.web", &args, |host, _, _| {
            let rows = if host == "seattle" {
                vec![json!({"title":"2027 Calendar"}); 12]
            } else {
                vec![json!({"title":"TAPPI — Extrusion"})]
            };
            annotate_searxng(searxng_payload(
                &json!({"results":rows,"unresponsive_engines":[["example","timeout"]]}).to_string(),
            ))
        })
        .unwrap();
        assert_eq!(out["attempts"][0]["matching_count"], 0);
        assert_eq!(out["lexical_match"]["indices"], json!([0]));
        assert_eq!(out["result_count"], 1);
    }
    #[test]
    fn enough_partial_links_stop_regional_retries_without_hiding_engine_errors() {
        for (count, min, expected) in [(74, 1, 1), (10, 10, 1), (9, 1, 3), (10, 11, 3)] {
            let args = json!({"query":"example","target_region":"china","min_results":min});
            let out=routed("search.web",&args,|_,_,_|json!({"ok":true,"result_count":count,"partial":true,"unresponsive_engines":[["example","timeout"]]})).unwrap();
            assert_eq!(out["attempts"].as_array().unwrap().len(), expected);
            assert_eq!(out["partial"], true);
            assert_eq!(out["requested_target_region"], "china");
            assert_eq!(out["fallback_used"], expected > 1);
        }
        let out = routed(
            "search.web",
            &json!({"query":"example","target_region":"china","route":"seattle"}),
            |_, _, _| json!({"ok":true,"result_count":2}),
        )
        .unwrap();
        assert_eq!(out["requested_target_region"], "china");
        assert_eq!(out["target_region"], "global");
    }
    #[test]
    fn invalid_search_inputs_fail_before_network() {
        for args in [
            json!({"query":"  "}),
            json!({"query":"example","pageno":0}),
            json!({"query":"example","pageno":-2}),
            json!({"query":"example","pageno":51}),
            json!({"query":"example","pageno":999}),
        ] {
            let err = call_searxng("", "test", &args, 1).unwrap_err();
            if args["pageno"].is_i64() {
                assert!(err.contains("1 to 50"), "{err}");
            }
        }
    }
    #[test]
    fn named_search_pageno_message_and_unresponsive_error_explain_the_range() {
        let out = call_tool(
            "search.searxng_global",
            &json!({"query":"example","pageno":999}),
        )
        .unwrap();
        assert_eq!(out["error_code"], "INVALID_ARGUMENT");
        assert_eq!(out["message"], PAGENO_ERROR);
        assert!(out["message"].as_str().unwrap().contains("1 to 50"));
        assert!(!out["message"].as_str().unwrap().contains("999"));

        let mut page = annotate_searxng(searxng_payload(
            r#"{"results":[],"unresponsive_engines":[["google","access denied"]]}"#,
        ));
        assert_eq!(page["ok"], false);
        assert_eq!(page["error_code"], "SEARXNG_ENGINES_UNRESPONSIVE");
        assert_eq!(
            page["message"],
            "SearXNG returned no results because the queried engines were unresponsive; the requested page may not exist. pageno must be an integer from 1 to 50."
        );
        page["unresponsive_engines"] = json!([]);
    }
    #[test]
    fn include_raw_rejects_non_boolean_and_applies_only_on_success() {
        let rejected = call_tool(
            "search.web",
            &json!({"query":"example","include_raw":"false"}),
        )
        .unwrap();
        assert_eq!(rejected["error_code"], "INVALID_ARGUMENT");
        assert!(rejected["error"].as_str().unwrap().contains("boolean"));
        let page = json!({
            "ok": true,
            "raw_body": json!({"results":[{"title":"example","url":"https://example.org/"}]}).to_string(),
            "results": [{"title":"example","url":"https://example.org/"}]
        });
        let out = finalize_search_result("search.web", &json!({"query":"example"}), page);
        assert!(out.get("raw_body").is_none());
        assert_eq!(out["results"][0]["title"], "example");
    }
    #[test]
    fn crawl4ai_endpoint_ascii_whitespace_is_rejected_before_upstream() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let old = env::var_os("CRAWL4AI_URL");
        unsafe { env::set_var("CRAWL4AI_URL", format!("http://127.0.0.1:{port}")) };
        for endpoint in ["/crawl x", "/crawl\tx"] {
            let out = call_tool(
                "fetch.crawl4ai",
                &json!({"url":"https://example.org/","endpoint":endpoint}),
            )
            .unwrap();
            assert_eq!(out["ok"], false, "{endpoint:?}");
            assert_eq!(out["error_code"], "INVALID_ARGUMENTS", "{endpoint:?}");
            assert_eq!(out["argument"], "endpoint", "{endpoint:?}");
            assert!(out.get("endpoint").is_none(), "{endpoint:?}");
        }
        assert!(matches!(
            listener.accept(),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock
        ));
        unsafe {
            if let Some(value) = old {
                env::set_var("CRAWL4AI_URL", value)
            } else {
                env::remove_var("CRAWL4AI_URL")
            }
        }
    }

    #[test]
    fn rsshub_route_ascii_whitespace_is_rejected_before_upstream() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let old = env::var_os("RSSHUB_URL");
        unsafe { env::set_var("RSSHUB_URL", format!("http://127.0.0.1:{port}")) };
        for route in ["/github trending", "/github\ttrending"] {
            let out = call_tool("feed.rsshub", &json!({"route":route})).unwrap();
            assert_eq!(out["ok"], false, "{route:?}");
            assert_eq!(out["error_code"], "INVALID_ARGUMENTS", "{route:?}");
            assert_eq!(out["argument"], "route", "{route:?}");
            assert!(out.get("endpoint").is_none(), "{route:?}");
        }
        assert!(matches!(
            listener.accept(),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock
        ));
        unsafe {
            if let Some(value) = old {
                env::set_var("RSSHUB_URL", value)
            } else {
                env::remove_var("RSSHUB_URL")
            }
        }
    }

    #[test]
    fn searxng_engine_fallback_omits_raw_body_unless_requested() {
        let page = json!({
            "ok": true,
            "engine_fallback_used": true,
            "results": [{"title":"example"}],
            "raw_body": "{\"results\":[{\"title\":\"example\"}]}"
        });
        let out = finalize_search_result(
            "search.searxng_global",
            &json!({"query":"example"}),
            page.clone(),
        );
        assert_eq!(out["include_raw"], false);
        assert!(out.get("raw_body").is_none());
        let raw = finalize_search_result(
            "search.searxng_global",
            &json!({"query":"example","include_raw":true}),
            page,
        );
        assert!(raw["raw_body"].is_string());
    }

    #[test]
    fn openserp_reports_empty_and_result_count_from_json() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = env::var_os("OPENSERP_URL");
        for (body, count) in [
            (r#"{"results":[]}"#, 0),
            ("[]", 0),
            (r#"{"results":[{"title":"a"},{"title":"b"}]}"#, 2),
        ] {
            let port = serve_once("200 OK", body);
            unsafe { env::set_var("OPENSERP_URL", format!("http://127.0.0.1:{port}")) };
            let out = call_tool(
                "search.openserp",
                &json!({"engine":"bing","text":"example","limit":2}),
            )
            .unwrap();
            assert_eq!(out["empty"], count == 0, "{body}");
            assert_eq!(out["result_count"], count, "{body}");
        }
        unsafe {
            if let Some(value) = old {
                env::set_var("OPENSERP_URL", value)
            } else {
                env::remove_var("OPENSERP_URL")
            }
        }
    }

    #[test]
    fn openserp_rejects_non_json_200_and_preserves_status_body() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = env::var_os("OPENSERP_URL");
        for (status, body, ok, code) in [
            (
                "200 OK",
                "maintenance in progress",
                false,
                "INVALID_RESPONSE",
            ),
            (
                "200 OK",
                "<html><body>maintenance</body></html>",
                false,
                "INVALID_RESPONSE",
            ),
            ("200 OK", r#"{"results":[{"title":"a"}]}"#, true, ""),
            ("200 OK", r#"{"results":[]}"#, true, ""),
            (
                "503 Service Unavailable",
                "busy",
                false,
                "UPSTREAM_HTTP_ERROR",
            ),
        ] {
            let port = serve_once(status, body);
            unsafe { env::set_var("OPENSERP_URL", format!("http://127.0.0.1:{port}")) };
            let out = call_tool(
                "search.openserp",
                &json!({"engine":"bing","text":"example","limit":2}),
            )
            .unwrap();
            assert_eq!(out["ok"], ok, "{status} {body}");
            assert_eq!(
                out["error_code"].as_str().unwrap_or(""),
                code,
                "{status} {body}"
            );
            assert_eq!(
                out["http_status"],
                if status.starts_with("200") { 200 } else { 503 }
            );
            assert_eq!(out["raw_body"], body);
        }
        unsafe {
            if let Some(value) = old {
                env::set_var("OPENSERP_URL", value)
            } else {
                env::remove_var("OPENSERP_URL")
            }
        }
    }

    #[test]
    fn trafilatura_rejects_overlong_urls_and_bounds_error_echo() {
        let long = format!("https://example.com/{}", "a".repeat(2049));
        let out = call_tool("fetch.trafilatura", &json!({"url":long})).unwrap();
        assert_eq!(out["error_code"], "INVALID_ARGUMENT");
        assert!(out["error"].as_str().unwrap().contains("2048"));
        assert!(!out.to_string().contains(&long));
        assert!(out["error"].as_str().unwrap().len() < 200);

        let url = format!("https://example.com/{}", "a".repeat(1000));
        let mut payload = json!({
            "ok": false,
            "stderr": format!("ERROR: 404 for URL {url}\nWARNING: No result for URL: {url}"),
            "raw_body": ""
        });
        bound_url_echo(&mut payload, &url);
        let stderr = payload["stderr"].as_str().unwrap();
        assert!(!stderr.contains(&url));
        assert_eq!(stderr.matches("...(truncated)").count(), 2);
        assert_eq!(payload["url_echo_truncated"], true);
        assert!(payload["stderr"].as_str().unwrap().len() < url.len());
    }
    #[test]
    fn routed_search_preserves_partial_on_failure() {
        let args = serde_json::json!({"query":"site:qq.com example","min_results":3});
        let out = routed("search.web", &args, |host, _, _| {
            if host == "shanghai" {
                serde_json::json!({"ok":true,"result_count":1,"raw_body":"one"})
            } else {
                serde_json::json!({"ok":false,"error_code":"TIMEOUT"})
            }
        })
        .unwrap();
        assert_eq!(out["raw_body"], "one");
        assert_eq!(out["partial"], true);
        assert_eq!(out["attempts"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn routed_search_does_not_keep_empty_over_usable_partial() {
        let args = json!({"query":"site:qq.com example","min_results":3});
        let out = routed("search.web", &args, |host, _, _| match host {
            "shanghai" => json!({"ok":true,"result_count":0}),
            "seattle" => json!({"ok":true,"result_count":2}),
            _ => json!({"ok":false,"error_code":"TIMEOUT"}),
        })
        .unwrap();
        assert_eq!(out["result_count"], 2);
    }

    #[test]
    fn direct_exit_conflict_is_rejected_before_dispatch() {
        let args = json!({"url":"https://mp.weixin.qq.com/s/example","route":"frankfurt","egress_require":"cn_direct"});
        assert!(routed("fetch.extract", &args, |_, _, _| panic!("dispatched")).is_err());
    }

    fn s(v: &str) -> Json {
        Json::String(v.into())
    }

    #[test]
    fn write_capable_tools_are_not_marked_read_only() {
        let Json::Array(tools) = list_tools() else {
            panic!("tools list must be an array");
        };
        for name in [
            "search.apify",
            "fetch.firecrawl",
            "fetch.crawl4ai",
            "cn.wechat",
            "watch.changedetection",
            "archive.archivebox",
            "feed.horizon",
            "download.aria2",
            "download.gallery_dl",
        ] {
            let tool = tools
                .iter()
                .find(|tool| tool.get("name").and_then(Json::as_str) == Some(name))
                .unwrap();
            assert_eq!(
                tool.get("annotations").and_then(|a| a.get("readOnlyHint")),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn perq_validates_and_encodes_only_supported_arguments() {
        let Json::Array(tools) = list_tools() else {
            panic!("tools list must be an array");
        };
        let schema = tools
            .iter()
            .find(|tool| tool.get("name").and_then(Json::as_str) == Some("search.perq"))
            .and_then(|tool| tool.get("inputSchema"))
            .unwrap();
        assert_eq!(schema.get("required"), Some(&Json::Array(vec![s("q")])));
        assert_eq!(schema["properties"]["q"]["minLength"], 1);
        let args = obj([
            ("q", s("GPU & 한글")),
            ("limit", Json::from(50)),
            ("category", s("cloud-gpu")),
        ]);
        let command = perq_args(&args, 30).unwrap();
        assert_eq!(command.first().map(String::as_str), Some("-q"));
        assert!(
            command
                .windows(2)
                .any(|w| w == ["--data-urlencode", "q=GPU & 한글"])
        );
        assert!(
            command
                .windows(2)
                .any(|w| w == ["--data-urlencode", "limit=50"])
        );
        assert_eq!(
            command.last().map(String::as_str),
            Some("https://perq.sh/api/search")
        );
        assert!(perq_args(&obj([]), 30).is_err());
        let missing_q = call_tool("search.perq", &obj([])).unwrap();
        assert_eq!(missing_q["ok"], false);
        assert_eq!(missing_q["error_code"], "INVALID_ARGUMENT");
        assert!(perq_args(&obj([("q", s(""))]), 30).is_err());
        assert!(perq_args(&obj([("q", Json::Bool(true))]), 30).is_err());
        assert!(perq_args(&obj([("q", s(" "))]), 30).is_ok());
        for limit in ["0", "51", "1.5"] {
            let args = obj([("q", s("gpu")), ("limit", json::parse(limit).unwrap())]);
            assert!(perq_args(&args, 30).is_err());
        }
        assert!(perq_args(&obj([("q", s("gpu")), ("category", Json::Bool(true))]), 30).is_err());
        assert!(
            perq_args(
                &obj([("q", s("gpu")), ("url", s("https://example.com"))]),
                30
            )
            .is_err()
        );
    }

    #[test]
    fn perq_rejects_rows_in_error_bodies() {
        let body = r#"{"error":"invalid_params","results":[{"name":"ignore"}]}"#;
        let r = perq_response(Some(0), &format!("{body}\n400"), "", 1);
        assert_eq!(r["ok"], false);
        assert_eq!(r["diagnostic_only"], true);
        assert_eq!(r["raw_body"], body);
        assert!(r["error"].as_str().unwrap_or("").contains("invalid_params"));
        assert_eq!(r["error_code"], "UPSTREAM_HTTP_ERROR");
    }

    #[test]
    fn firecrawl_rejects_non_string_modes_before_network() {
        for mode in [Json::Null, Json::Bool(true)] {
            assert!(
                call_tool(
                    "fetch.firecrawl",
                    &serde_json::json!({"url":"https://example.invalid","mode":mode})
                )
                .unwrap()["ok"]
                    == false
            );
        }
    }

    #[test]
    fn perq_preserves_body_and_reports_failures() {
        let success = perq_response(Some(0), "{\"results\":[]}\n200", "", 1);
        assert_eq!(success.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(
            success.get("raw_body").and_then(Json::as_str),
            Some("{\"results\":[]}")
        );
        let non_empty = perq_response(Some(0), "{\"results\":[{\"title\":\"a\"}]}\n200", "", 1);
        assert_eq!(non_empty.get("ok"), Some(&Json::Bool(true)));
        for (exit, output, code) in [
            (Some(0), "unavailable\n503", "UPSTREAM_HTTP_ERROR"),
            (Some(0), "\n200", "EMPTY_RESPONSE"),
            (Some(0), "<html>error</html>\n200", "INVALID_RESPONSE"),
            (Some(0), "null\n200", "INVALID_RESPONSE"),
            (Some(0), "{}\n200", "INVALID_RESPONSE"),
            (Some(0), "{\"results\":\"bad\"}\n200", "INVALID_RESPONSE"),
            (Some(0), "{\"results\":null}\n200", "INVALID_RESPONSE"),
            (Some(0), "{\"error\":\"rate_limit\"}\n200", "UPSTREAM_ERROR"),
            (Some(0), "{\"error\":\"bad\",\"results\":[]}\n200", "UPSTREAM_ERROR"),
            (Some(0), "body\nbad", "INVALID_HTTP_STATUS"),
            (Some(28), "\n000", "CURL_FAILED"),
        ] {
            let result = perq_response(exit, output, "failure", 1);
            assert_eq!(result.get("ok"), Some(&Json::Bool(false)), "{output}");
            assert_eq!(
                result.get("error_code").and_then(Json::as_str),
                Some(code),
                "{output}"
            );
        }
        let missing =
            call_perq(&obj([("q", s("gpu"))]), 1, "joons-search-nonexistent-curl").unwrap();
        assert_eq!(
            missing.get("error_code").and_then(Json::as_str),
            Some("CURL_UNAVAILABLE")
        );
    }

    #[test]
    fn every_tool_property_schema_is_an_object_with_a_type() {
        // Hermes rejects the whole tool list when a property schema is not
        // an object (search.one_search once shipped "args": []).
        let Json::Array(tools) = list_tools() else {
            panic!("list_tools must return an array");
        };
        assert!(!tools.is_empty());
        for tool in &tools {
            let name = tool.get("name").and_then(Json::as_str).unwrap_or("?");
            let props = tool
                .get("inputSchema")
                .and_then(|s| s.get("properties"))
                .and_then(Json::as_object)
                .unwrap_or_else(|| panic!("{name}: inputSchema.properties must be an object"));
            for (prop, schema) in props {
                let schema_obj = schema
                    .as_object()
                    .unwrap_or_else(|| panic!("{name}.{prop}: property schema must be an object"));
                assert!(
                    schema_obj.get("type").and_then(Json::as_str).is_some(),
                    "{name}.{prop}: property schema must declare a type"
                );
            }
        }
    }

    #[test]
    fn unconfigured_self_hosted_upstreams_report_not_configured() {
        let _guard = ENV_LOCK.lock().unwrap();
        let cases: [(&str, Json, &str, &str); 6] = [
            (
                "cn.wechat",
                obj([("path", s("/"))]),
                "WECHAT_API_URL",
                "8090",
            ),
            (
                "search.openserp",
                obj([("engine", s("google")), ("text", s("test"))]),
                "OPENSERP_URL",
                "7000",
            ),
            (
                "fetch.firecrawl",
                obj([("url", s("https://example.com"))]),
                "FIRECRAWL_URL",
                "3002",
            ),
            (
                "fetch.jina",
                obj([("url", s("https://example.com"))]),
                "JINA_READER_URL",
                "8083",
            ),
            (
                "fetch.crawl4ai",
                obj([("url", s("https://example.com"))]),
                "CRAWL4AI_URL",
                "11235",
            ),
            (
                "feed.rsshub",
                obj([("route", s("/example"))]),
                "RSSHUB_URL",
                "1200",
            ),
        ];
        for (tool, args, env_name, port) in cases {
            unsafe { env::remove_var(env_name) };
            let res = call_tool(tool, &args).unwrap();
            assert_eq!(res.get("ok"), Some(&Json::Bool(false)), "{tool}");
            assert_eq!(
                res.get("error_code").and_then(Json::as_str),
                Some("NOT_CONFIGURED"),
                "{tool}"
            );
            assert_eq!(res.get("configured"), Some(&Json::Bool(false)), "{tool}");
            let suggested = res
                .get("suggested_base_url")
                .and_then(Json::as_str)
                .unwrap_or("");
            assert!(suggested.contains(port), "{tool}: {suggested}");
            assert_ne!(suggested, "http://127.0.0.1:8081", "{tool}");
        }
    }

    #[test]
    fn configured_but_unreachable_is_connection_failed_not_not_configured() {
        let _guard = ENV_LOCK.lock().unwrap();
        unsafe { env::set_var("FIRECRAWL_URL", "http://127.0.0.1:1") };
        let res = call_tool("fetch.firecrawl", &obj([("url", s("https://example.com"))])).unwrap();
        unsafe { env::remove_var("FIRECRAWL_URL") };
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(
            res.get("error_code").and_then(Json::as_str),
            Some("CONNECTION_FAILED")
        );
    }

    #[test]
    fn provider_json_media_rejection_is_terminal() {
        let args = json!({"url":"https://example.org/v1/summary"});
        let mut n = 0;
        let r = routed("fetch.extract", &args, |_, _, _| {
            n += 1;
            if n == 1 {
                json!({"ok":false,"error_code":"UNSUPPORTED_CONTENT_TYPE"})
            } else {
                json!({"ok":true,"raw_body":"{\"title\":\"corrupted"})
            }
        })
        .unwrap();
        assert_eq!(n, 1);
        assert_eq!(r["error_code"], "UNSUPPORTED_CONTENT_TYPE");
        assert_eq!(r["fallback_used"], false);
    }

    #[test]
    fn request_body_errors_precede_service_configuration() {
        for name in ["cn.wechat", "watch.changedetection"] {
            for args in [
                json!({"path":"/api/test","body":"{}"}),
                json!({"path":"/api/test","method":"GET","body":"null"}),
                json!({"path":"/api/test","method":"POST","body":"invalid-input-marker{"}),
                json!({"path":"/api/test","method":"POST","body":"{}[]"}),
            ] {
                let out = call_tool(name, &args).unwrap();
                assert_eq!(out["error_code"], "INVALID_ARGUMENT", "{name}");
                assert!(out["error"].as_str().unwrap().contains("body"));
                assert!(!out.to_string().contains("invalid-input-marker"));
                assert!(out.get("endpoint").is_none());
            }
        }
    }

    #[test]
    fn horizon_rejects_unknown_actions_and_unsafe_profiles() {
        for (args, field) in [
            (json!({"action":"send_webhook"}), "action"),
            (json!({"action":"fetch","profile":"../"}), "profile"),
            (json!({"action":"run","language":"../"}), "language"),
        ] {
            let out = call_tool("feed.horizon", &args).unwrap();
            assert_eq!(out["error_code"], "INVALID_ARGUMENT");
            assert_eq!(out["argument"], field);
        }
    }

    #[test]
    fn archive_invalid_action_keeps_choices_without_echoing_long_input() {
        let args = json!({"action":"가".repeat(3000)});
        let out = call_tool("archive.archivebox", &args).unwrap();
        assert_eq!(out["allowed"], json!(["add", "list", "status"]));
        assert!(out["error"].as_str().unwrap().contains("add, list, status"));
        assert!(!out.to_string().contains(&"가".repeat(3000)));
    }

    #[test]
    fn fetch_blocks_internal_targets_before_dispatch() {
        for tool in ["fetch.jina", "fetch.scrapling"] {
            for url in [
                "http://localhost./",
                "http://2130706433/",
                "https://10.0.0.1/",
                "http://[::1]/",
                "http://[::ffff:192.168.1.2]/",
                "http://169.254.169.254/",
                "http://server.internal/",
            ] {
                let args = json!({"url":url,"mode":false,"accept":false});
                let out = call_tool(tool, &args).unwrap();
                assert_eq!(out["error_code"], "BLOCKED_URL", "{tool}: {url}");
                assert_eq!(out["ok"], false);
            }
        }
    }

    #[test]
    fn archive_rejects_unusable_or_ignored_urls_before_launch() {
        for args in [
            json!({"action":"add","url":"not a url"}),
            json!({"action":"add","url":"ftp://example.invalid/not-http"}),
            json!({"action":"add","url":"https://"}),
            json!({"action":"add","url":"https:///x"}),
            json!({"action":"add","url":"https:bad/path://host"}),
            json!({"action":"add","url":"https://example.invalid/space here"}),
            json!({"action":"list","url":"https://example.invalid/"}),
            json!({"action":"status","url":"https://example.invalid/"}),
        ] {
            let out = call_tool("archive.archivebox", &args).unwrap();
            assert_eq!(out["error_code"], "INVALID_ARGUMENT");
            assert!(out["error"].as_str().unwrap().contains("url"));
            assert!(out.get("exit_code").is_none());
        }
    }

    #[test]
    fn service_paths_and_methods_fail_before_configuration_or_dispatch() {
        for name in ["watch.changedetection", "cn.wechat"] {
            for path in [
                "/api/wa tch",
                "//api/watch",
                "/api//watch",
                "/../api/watch",
                "/api/%2E./watch",
                "/api/\0watch",
                "/api/wa\ttch",
                "/api\\watch",
            ] {
                let out = call_tool(name, &json!({"path":path})).unwrap();
                assert_eq!(out["error_code"], "INVALID_ARGUMENT", "{name} {path:?}");
                assert!(out["error"].as_str().unwrap().contains("path"));
                assert!(out.get("endpoint").is_none());
            }
        }
        for path in [
            "/",
            "/api/v1/watch",
            "/api/%20/watch",
            "/api/watch?next=https://example.org/a//b",
        ] {
            assert!(check_path(path, "path").is_ok(), "{path}");
        }
        for method in [
            " aria2.getGlobalStat",
            "aria2.getGlobalStat\n",
            "aria2.unknown",
        ] {
            let out = call_tool("download.aria2", &json!({"method":method})).unwrap();
            assert_eq!(out["error_code"], "INVALID_ARGUMENT");
            assert_eq!(out["argument"], "method");
            assert!(out.get("endpoint").is_none());
        }
    }

    #[test]
    fn provider_perq_rejects_nul_without_invoking_curl() {
        let bad = call_tool("search.perq", &json!({"q":"GPU\0","limit":1})).unwrap();
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["error_code"], "INVALID_ARGUMENT");
        assert!(bad["error"].as_str().unwrap().contains("NUL"));
        assert!(bad["error"].as_str().unwrap().contains("q"));
    }

    #[test]
    fn provider_nonempty_error_pages_keep_both_statuses_and_report_shortening() {
        for provider in ["firecrawl", "crawl4ai"] {
            for status in [403, 404] {
                let large = "한".repeat(238_000);
                let body = if provider=="firecrawl" {
                    json!({"success":true,"data":{"metadata":{"statusCode":status},"markdown":large}})
                } else {
                    json!({"success":true,"results":[{"success":true,"status_code":status,"markdown":large,"response_headers":{"Set-Cookie":"private-fixture"}}]})
                }.to_string();
                let chars = body.chars().count();
                let mut out = json!({"ok":true,"http_status":200,"raw_body":body});
                if provider == "firecrawl" {
                    mark_firecrawl_target(&mut out)
                } else {
                    mark_crawl_failure(&mut out)
                }
                assert_eq!(out["ok"], false, "{provider}");
                assert_eq!(out["error_code"], "TARGET_HTTP_ERROR");
                assert_eq!(out["target_http_status"], status);
                assert_eq!(out["http_status"], 200);
                assert_eq!(out["truncated"], true, "{provider}");
                assert_eq!(out["raw_body_chars"], chars);
                assert!(out["raw_body"].as_str().unwrap().chars().count() <= 1500);
                assert!(!out.to_string().contains("private-fixture"));
            }
        }
    }

    #[test]
    fn provider_unknown_engines_do_not_fall_back_to_the_default() {
        for tool in ["search.searxng_global", "search.searxng_cn"] {
            for engines in ["bogus1523engine", "bing,bogus1523engine"] {
                let out =
                    call_tool(tool, &json!({"query":"polyethylene","engines":engines})).unwrap();
                assert_eq!(out["ok"], false);
                assert_eq!(out["argument"], "engines");
                assert_eq!(out["value"], "bogus1523engine");
                assert!(out["allowed"].is_array());
                assert!(out.get("endpoint").is_none());
            }
        }
    }

    #[test]
    fn ytdlp_summary_prefers_error_over_generic_warnings() {
        let stderr =
            "WARNING: [generic] Falling back\r\nERROR: Unsupported URL\r\nWARNING: cleanup";
        let mut out = json!({"upstream":"yt-dlp","ok":false,"stderr":stderr});
        clip_cli_failure(&mut out);
        assert_eq!(out["message"], "ERROR: Unsupported URL");
        assert_eq!(out["display_error"], out["message"]);
        assert_eq!(out["stderr"], stderr);
    }

    #[test]
    fn crawl_omits_redundant_html_but_keeps_markdown_and_html_only_rows() {
        for markdown in [json!("본문"), json!({"raw_markdown":"본문"})] {
            let html = "한".repeat(2000);
            let raw = json!({"success":true,"results":[
                {"success":true,"html":html,"cleaned_html":html,"fit_html":html,"markdown":markdown},
                {"success":true,"html":"only source","markdown":""}
            ]})
            .to_string();
            let mut out = json!({"ok":true,"raw_body":raw});
            mark_crawl_failure(&mut out);
            assert_eq!(out["truncated"], true);
            assert_eq!(out["raw_body_chars"], raw.chars().count());
            let body = json::parse(out["raw_body"].as_str().unwrap()).unwrap();
            assert_eq!(
                body["results"][0],
                json!({"success":true,"markdown":markdown})
            );
            assert_eq!(body["results"][1]["html"], "only source");
        }
    }

    #[test]
    fn provider_crawl_keeps_known_status_and_removes_source() {
        for (status, code) in [
            (Some(404), "TARGET_HTTP_ERROR"),
            (Some(503), "TARGET_HTTP_ERROR"),
            (None, "CRAWL_FAILED"),
        ] {
            let row = json!({"success":false,"url":"https://example.org/404","status_code":status,
                "error_message":"Error: net::ERR_HTTP_RESPONSE_CODE_FAILURE\nTraceback ... internalFixture()","html":"sensitive failure page"});
            let mut out = json!({"ok":true,"http_status":200,"raw_body":json!({"success":true,"results":[row]}).to_string()});
            mark_crawl_failure(&mut out);
            assert_eq!(out["error_code"], code);
            assert_eq!(out["target_http_status"], json!(status));
            assert_eq!(out["http_status"], 200);
            assert!(!out.to_string().contains("internalFixture"));
            assert!(!out.to_string().contains("sensitive failure"));
            assert!(
                out["message"]
                    .as_str()
                    .unwrap()
                    .contains("ERR_HTTP_RESPONSE_CODE_FAILURE")
            );
        }
    }

    #[test]
    fn provider_crawl_uses_final_status_even_if_browser_says_success() {
        let raw=json!({"success":true,"results":[{"success":true,"status_code":302,"redirected_status_code":404}]}).to_string();
        let mut out = json!({"ok":true,"http_status":200,"raw_body":raw});
        mark_crawl_failure(&mut out);
        assert_eq!(out["ok"], false);
        assert_eq!(out["target_http_status"], 404);
        assert_eq!(out["error_code"], "TARGET_HTTP_ERROR");
    }

    #[test]
    fn provider_no_results_means_empty_despite_json_output() {
        let raw = json!({"ok":false,"error_code":"NO_RESULTS","results":[]}).to_string();
        let out = one_search_output(json!({"ok":false,"exit_code":1,"stdout":raw})).unwrap();
        assert_eq!(out["error_code"], "NO_RESULTS");
        assert_eq!(out["empty"], true);
        assert_eq!(out["stdout"], raw);
    }

    #[test]
    fn provider_bing_continuation_slices_one_bounded_prefix() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let raw = json!({"pagination":{"next_start":4,"has_more":true},"results":[
            {"url":"a"},{"url":"b"},{"url":"c"},{"url":"d"}
        ]})
        .to_string();
        let port = serve_once("200 OK", &raw);
        let old = env::var_os("OPENSERP_URL");
        unsafe { env::set_var("OPENSERP_URL", format!("http://127.0.0.1:{port}")) };
        let out = call_tool(
            "search.openserp",
            &json!({"text":"polyethylene","engine":"bing","limit":2,"start":2}),
        );
        unsafe {
            if let Some(value) = old {
                env::set_var("OPENSERP_URL", value)
            } else {
                env::remove_var("OPENSERP_URL")
            }
        };
        let out = out.unwrap();
        let body = json::parse(out["raw_body"].as_str().unwrap()).unwrap();
        assert_eq!(body["results"], json!([{"url":"c"},{"url":"d"}]));
        assert_eq!(body["pagination"]["next_start"], 4);
        assert_eq!(out["pagination_method"], "prefix_slice");
    }

    fn serve_once(status_line: &str, body: &str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        port
    }

    #[test]
    fn jina_empty_wrappers_preserve_raw_body_and_error_priority() {
        for (raw, code) in [
            (
                r#"{"data":{"content":" ","warning":"no text"}}"#,
                "EMPTY_RESPONSE",
            ),
            (
                "Title: Page\r\nURL Source: https://example.org/\r\nMarkdown Content:\r\n \r\n",
                "EMPTY_RESPONSE",
            ),
            (r#"{"data":{"content":"text"}}"#, ""),
            (
                "Title: Page\nMarkdown Content:\ntext\nMarkdown Content:",
                "",
            ),
            ("Title: Page\nno content marker", ""),
            (
                r#"{"data":{"warning":"Target URL returned error 404: Gone","content":""}}"#,
                "TARGET_HTTP_ERROR",
            ),
        ] {
            let mut out = json!({"ok":true,"raw_body":raw});
            mark_jina_target_error(&mut out);
            assert_eq!(out["ok"], code.is_empty(), "{raw}");
            assert_eq!(out["error_code"].as_str().unwrap_or_default(), code);
            assert_eq!(out["raw_body"], raw);
            if code == "EMPTY_RESPONSE" {
                assert_eq!(out["empty"], true);
            }
        }
    }

    #[test]
    fn reader_and_feed_wrappers_report_payload_failures() {
        let _lock = ENV_LOCK.lock().unwrap();
        let missing = "Title: Missing\n\nURL Source: https://example.org/\n\nWarning: Target URL returned error 404: Not Found\n\nMarkdown Content:\nGone";
        let quoted = "Title: Article\n\nMarkdown Content:\nWarning: Target URL returned error 404: Not Found";
        for (tool, env_name, args, body, error) in [
            (
                "fetch.jina",
                "JINA_READER_URL",
                json!({"url":"https://example.org/"}),
                missing,
                Some("TARGET_HTTP_ERROR"),
            ),
            (
                "fetch.jina",
                "JINA_READER_URL",
                json!({"url":"https://example.org/","accept":"application/json"}),
                r#"{"data":{"warning":"Target URL returned error 404: Not Found"}}"#,
                Some("TARGET_HTTP_ERROR"),
            ),
            (
                "fetch.jina",
                "JINA_READER_URL",
                json!({"url":"https://example.org/"}),
                quoted,
                None,
            ),
            (
                "feed.rsshub",
                "RSSHUB_URL",
                json!({"route":"/","format":"json"}),
                "<html><body>Welcome</body></html>",
                Some("INVALID_FEED"),
            ),
            (
                "feed.rsshub",
                "RSSHUB_URL",
                json!({"route":"/healthz"}),
                "ok",
                Some("INVALID_FEED"),
            ),
            (
                "feed.rsshub",
                "RSSHUB_URL",
                json!({"route":"/public","format":"json"}),
                r#"{"version":"https://jsonfeed.org/version/1.1","title":"Public","items":[]}"#,
                None,
            ),
            (
                "feed.rsshub",
                "RSSHUB_URL",
                json!({"route":"/public"}),
                "<?xml version=\"1.0\"?><!-- feed --><rss version=\"2.0\"><channel/></rss>",
                None,
            ),
        ] {
            let port = serve_once("200 OK", body);
            unsafe { env::set_var(env_name, format!("http://127.0.0.1:{port}")) };
            let response = call_tool(tool, &args).unwrap();
            unsafe { env::remove_var(env_name) };
            assert_eq!(response["http_status"], 200);
            assert_eq!(response["raw_body"], body);
            assert_eq!(response["ok"], error.is_none(), "{tool} {body}");
            assert_eq!(response["error_code"].as_str(), error);
            if error == Some("TARGET_HTTP_ERROR") {
                assert_eq!(response["target_http_status"], 404);
            }
        }
    }

    #[test]
    fn extract_worker_http_410_is_terminal() {
        for (code, calls) in [("HTTP_410", 1), ("HTTP_404", 2), ("TIMEOUT", 2)] {
            let out = routed(
                "fetch.extract",
                &json!({"url":"https://example.org/missing","route":"seattle","fallback":"allow"}),
                |_, _, _| json!({"ok":false,"error_code":code}),
            )
            .unwrap();
            assert_eq!(out["attempts"].as_array().unwrap().len(), calls, "{code}");
            assert_eq!(out["error_code"], code);
            if code == "HTTP_410" {
                assert_eq!(out["http_status"], 410);
            }
        }
    }

    #[test]
    fn jina_http_error_and_empty_body_are_not_ok() {
        let _guard = ENV_LOCK.lock().unwrap();
        let port = serve_once("404 Not Found", "not found");
        unsafe { env::set_var("JINA_READER_URL", format!("http://127.0.0.1:{port}")) };
        let res = call_tool("fetch.jina", &obj([("url", s("https://example.com"))])).unwrap();
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(
            res.get("error_code").and_then(Json::as_str),
            Some("UPSTREAM_HTTP_ERROR")
        );

        let port = serve_once("200 OK", "   \n");
        unsafe { env::set_var("JINA_READER_URL", format!("http://127.0.0.1:{port}")) };
        let res = call_tool("fetch.jina", &obj([("url", s("https://example.com"))])).unwrap();
        unsafe { env::remove_var("JINA_READER_URL") };
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(res.get("empty"), Some(&Json::Bool(true)));
        assert_eq!(
            res.get("error_code").and_then(Json::as_str),
            Some("EMPTY_RESPONSE")
        );
    }

    #[test]
    fn jina_json_accept_rejects_non_json_200_and_preserves_status_body() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = env::var_os("JINA_READER_URL");
        for (accept, body, ok, code) in [
            (
                "application/json",
                "maintenance in progress",
                false,
                "INVALID_RESPONSE",
            ),
            (
                "application/json",
                "<html><body>maintenance</body></html>",
                false,
                "INVALID_RESPONSE",
            ),
            (
                "application/json",
                r#"{"data":{"content":"text"}}"#,
                true,
                "",
            ),
            ("text/plain", "plain ok", true, ""),
        ] {
            let port = serve_once("200 OK", body);
            unsafe { env::set_var("JINA_READER_URL", format!("http://127.0.0.1:{port}")) };
            let out = call_tool(
                "fetch.jina",
                &json!({"url":"https://example.org/","accept":accept}),
            )
            .unwrap();
            assert_eq!(out["ok"], ok, "{accept} {body}");
            assert_eq!(
                out["error_code"].as_str().unwrap_or(""),
                code,
                "{accept} {body}"
            );
            assert_eq!(out["http_status"], 200);
            assert_eq!(out["raw_body"], body);
            if !ok {
                assert!(!out["message"].as_str().unwrap_or("").is_empty());
            }
        }
        unsafe {
            if let Some(value) = old {
                env::set_var("JINA_READER_URL", value)
            } else {
                env::remove_var("JINA_READER_URL")
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn horizon_nonzero_status_fills_program_failed() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = env::temp_dir().join(format!("joons-horizon-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mock = dir.join("horizon.cmd");
        std::fs::write(&mock, "@echo off\r\necho out-msg\r\necho err-msg 1>&2\r\nexit /b 7\r\n").unwrap();
        let old = env::var_os("HORIZON_BIN");
        unsafe { env::set_var("HORIZON_BIN", &mock) };
        let out = call_tool("feed.horizon", &json!({"action": "status"})).unwrap();
        unsafe {
            match old {
                Some(value) => env::set_var("HORIZON_BIN", value),
                None => env::remove_var("HORIZON_BIN"),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(out["ok"], false);
        assert_eq!(out["error_code"], "PROGRAM_FAILED");
        assert_eq!(out["exit_code"], 7);
        assert!(out["stdout"].as_str().unwrap_or("").contains("out-msg"));
        assert!(out["stderr"].as_str().unwrap_or("").contains("err-msg"));
    }

    #[test]
    fn horizon_no_briefings_yet_is_structured_empty_success() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = env::var_os("HORIZON_BIN");
        let dir = env::temp_dir().join(format!("joons-horizon-empty-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(windows)]
        let mock = dir.join("horizon.cmd");
        #[cfg(windows)]
        std::fs::write(
            &mock,
            "@echo off\r\necho NO_BRIEFINGS_YET: no Horizon briefings have been generated yet 1>&2\r\nexit /b 1\r\n",
        )
        .unwrap();
        #[cfg(unix)]
        let mock = dir.join("horizon.sh");
        #[cfg(unix)]
        std::fs::write(
            &mock,
            "#!/bin/sh\necho 'NO_BRIEFINGS_YET: no Horizon briefings have been generated yet' >&2\nexit 1\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        unsafe { env::set_var("HORIZON_BIN", &mock) };
        let empty = call_tool("feed.horizon", &json!({"action":"fetch"})).unwrap();
        let missing = call_tool(
            "feed.horizon",
            &json!({"action":"fetch","query":"missing-run"}),
        )
        .unwrap();
        unsafe {
            match old {
                Some(value) => env::set_var("HORIZON_BIN", value),
                None => env::remove_var("HORIZON_BIN"),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(empty["ok"], true);
        assert_eq!(empty["empty"], true);
        assert_eq!(empty["items"], json!([]));
        assert_eq!(empty.get("error_code"), None);
        assert!(
            empty["message"]
                .as_str()
                .unwrap()
                .contains("No Horizon briefing")
        );
        assert!(empty["hint"].as_str().unwrap().contains("action=run"));
        assert!(
            empty["stderr"]
                .as_str()
                .unwrap()
                .contains("NO_BRIEFINGS_YET")
        );
        assert_eq!(missing["ok"], false);
        assert_eq!(missing["error_code"], "BRIEFING_NOT_FOUND");
    }

    #[test]
    fn scrapling_uses_temp_html_output_file_contract() {
        let dir = env::temp_dir().join(format!("joons-scrapling-mock-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(windows)]
        let mock = dir.join("mock_scrapling.cmd");
        #[cfg(windows)]
        std::fs::write(
            &mock,
            r#"@echo off
if /I not "%~x4"==".html" exit /b 2
> "%~4" echo ^<html^>^<body^>ok-static^</body^>^</html^>
exit /b 0
"#
            .replace("\n", "\r\n"),
        )
        .unwrap();
        #[cfg(unix)]
        let mock = dir.join("mock_scrapling.sh");
        #[cfg(unix)]
        std::fs::write(
            &mock,
            r#"#!/bin/sh
out="$4"
case "$out" in *.html) printf '<html><body>ok-static</body></html>' > "$out"; exit 0 ;; *) echo 'expected .html output file' >&2; exit 2 ;; esac
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        unsafe {
            env::set_var("SCRAPLING_BIN", &mock);
        }
        let res = call_tool(
            "fetch.scrapling",
            &json!({"url": "https://example.com/static", "mode": "get"}),
        )
        .unwrap();
        unsafe {
            env::remove_var("SCRAPLING_BIN");
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(res["ok"], true);
        assert!(res["stdout"].as_str().unwrap_or("").contains("ok-static"));
    }

    #[test]
    fn metadata_requests_obey_cli_deadline_without_cancelling_mutations() {
        const CHILD: &str = "JOONS_TEST_METADATA_DEADLINE";
        let exe = env::current_exe().unwrap();
        let missing = exe.parent().unwrap().join("no-such-program");
        if env::var_os(CHILD).is_none() {
            let run = background_sync(&exe)
                .args(["--exact", "tools::tests::metadata_requests_obey_cli_deadline_without_cancelling_mutations"])
                .env(CHILD, "1")
                .env_remove("JOONS_CONTRACT_PROBE")
                .env("JOONS_SEARCH_TIMEOUT_SECS", "0")
                .env("ARCHIVEBOX_BIN", &missing)
                .env("HORIZON_BIN", &missing)
                .env("YTDLP_BIN", &missing)
                .env("GALLERY_DL_BIN", &missing)
                .output().unwrap();
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stdout)
            );
            return;
        }
        for key in ["ARCHIVEBOX_BIN", "YTDLP_BIN", "GALLERY_DL_BIN"] {
            assert_eq!(env::var_os(key).as_deref(), Some(missing.as_os_str()));
        }
        let url = "https://example.invalid/";
        let missing = call_tool("feed.horizon", &json!({"action":"run"})).unwrap();
        assert_eq!(missing["error_code"], "PROGRAM_NOT_FOUND");
        for (tool, args, limited) in [
            ("feed.horizon", json!({"action":"status"}), true),
            ("archive.archivebox", json!({"action":"list"}), true),
            ("archive.archivebox", json!({"action":"status"}), true),
            ("media.ytdlp", json!({"url":url}), true),
            ("media.ytdlp", json!({"url":url,"mode":"subs"}), true),
            ("download.gallery_dl", json!({"url":url}), true),
            (
                "archive.archivebox",
                json!({"action":"add","url":url}),
                false,
            ),
            (
                "download.gallery_dl",
                json!({"url":url,"mode":"download"}),
                false,
            ),
        ] {
            let result = call_tool(tool, &args).unwrap();
            assert_eq!(result["ok"], false);
            assert_eq!(result["error_code"] == "TIMEOUT", limited, "{tool} {args}");
        }
    }

    #[test]
    fn direct_cli_stops_at_the_request_deadline() {
        const FIXTURE: &str = "JOONS_TEST_WAIT_FOR_CLI";
        if env::var_os(FIXTURE).is_some() {
            std::thread::sleep(Duration::from_secs(15));
            return;
        }
        let mut cmd = background_sync(env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "tools::tests::direct_cli_stops_at_the_request_deadline",
        ])
        .env(FIXTURE, "1");
        let start = Instant::now();
        let error = cli_output(&mut cmd, Duration::from_millis(250)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(8));
        let zero = cli_result("fixture", "missing-joons-test-cli", &[], Some(0)).unwrap();
        assert_eq!(zero["ok"], false);
        assert_eq!(zero["error_code"], "TIMEOUT");
    }

    #[test]
    fn one_search_explicit_failure_survives_exit_status_and_page_heuristics() {
        for exit_code in [0, 1] {
            for (code, expected) in [
                (json!("RATE_LIMITED"), "RATE_LIMITED"),
                (json!("invalid code"), "ONE_SEARCH_FAILED"),
                (json!(null), "ONE_SEARCH_FAILED"),
                (json!(false), "ONE_SEARCH_FAILED"),
            ] {
                let stdout = json!({
                    "engine": "google", "ok": false, "error_code": code,
                    "message": "complete the captcha"
                })
                .to_string();
                let input = json!({"ok":exit_code==0,"exit_code":exit_code,"stdout":stdout});
                let out = one_search_output(input).unwrap();
                assert_eq!(out["ok"], false);
                assert_eq!(out["error_code"], expected);
                assert_eq!(out["stdout"], stdout);
                assert_eq!(out["exit_code"], exit_code);
            }
        }
        for text in [
            "URL: https://example.org/",
            r#"{"ok":true,"refresh_error":"TIMEOUT","stale":true}"#,
            r#"{"results":[{"ok":false}]}"#,
        ] {
            let input = json!({"ok":true,"stdout":text});
            assert_eq!(one_search_output(input).unwrap()["ok"], true);
        }
        let timeout = json!({"ok":false,"error_code":"TIMEOUT"});
        assert_eq!(one_search_output(timeout).unwrap()["error_code"], "TIMEOUT");
    }

    #[test]
    fn empty_cli_stdout_is_not_ok() {
        let payload = obj([
            ("upstream", s("trafilatura")),
            ("ok", Json::Bool(true)),
            ("stdout", s("  \n")),
        ]);
        let res = expect_stdout(payload).unwrap();
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(res.get("empty"), Some(&Json::Bool(true)));
        assert_eq!(
            res.get("error_code").and_then(Json::as_str),
            Some("EMPTY_OUTPUT")
        );
    }

    #[test]
    fn recovered_github_sources_are_compared_by_original_row() {
        let rows = json!([
            {"engine":"google","title":"GitHub - alpha/right: Glimmer Vulkan","url":"http:///url?q=abc"},
            {"engine":"bing","title":"GitHub - alpha/right: Glimmer Vulkan","url":"https://github.com/alpha/right"},
            {"engine":"google","title":"GitHub - beta/name: Glimmer Vulkan","url":"http:///url?q=def"},
            {"engine":"google","title":"GitHub - beta/name: Glimmer Vulkan","url":"https://github.com/beta/other"}
        ]);
        let raw = json!({"results":rows}).to_string();
        let mut v = annotate_searxng(searxng_payload(&raw));
        v["lexical_match"] = link_matches("Glimmer Vulkan", &v).unwrap();
        let original = v["lexical_match"]["indices"].clone();
        v["link_recovery"] = json!({"links":[
            {"index":0,"url":"https://github.com/imposter/bad"},
            {"index":1,"url":"https://github.com/ignore/this"},
            {"index":3,"url":"https://github.com/beta/name"},
            {"index":20,"url":"https://github.com/beta/unknown"}
        ]});
        result_hints::attach_sources(&mut v, rows.as_array().unwrap());
        assert_eq!(v["source_checks"]["github_title_conflicts"], json!([0, 3]));
        assert_eq!(v["source_checks"]["github_compared"], 3);
        assert_eq!(v["lexical_match"]["top_matches"][0]["index"], 1);
        assert_eq!(
            v["lexical_match"]["top_matches"].as_array().unwrap().len(),
            2
        );
        v["link_recovery"]["links"]
            .as_array_mut()
            .unwrap()
            .push(json!({"index":2,"url":"https://github.com/beta/Name"}));
        for _ in 0..2 {
            result_hints::attach_sources(&mut v, rows.as_array().unwrap());
            assert_eq!(v["source_checks"]["github_title_conflicts"], json!([0, 3]));
            assert_eq!(v["source_checks"]["github_compared"], 4);
            assert_eq!(v["lexical_match"]["indices"], original);
            assert_eq!(v["lexical_match"]["matching_count"], 4);
            assert_eq!(v["raw_body"], raw);
        }
    }
    #[test]
    fn result_hints_exclude_explicit_github_title_conflicts_from_previews() {
        let raw = json!({"results":[
            {"title":"GitHub - alpha/green: Glimmer Vulkan test","url":"https://github.com/beta/other","engine":"bing"},
            {"title":"GitHub - alpha/green: Glimmer Vulkan test","url":"https://github.com/ALPHA/Green/issues/3?tab=open","engine":"google"},
            {"title":"Glimmer Vulkan thread about alpha/green","url":"https://github.com/beta/other","engine":"bing"},
            {"title":"GitHub - alpha/green: Glimmer Vulkan test","url":"https://example.org/alpha/green"}
        ]}).to_string();
        let page = annotate_searxng(searxng_payload(&raw));
        let hint = link_matches("Glimmer Vulkan", &page).unwrap();
        assert_eq!(page["raw_body"], raw);
        assert_eq!(page["result_count"], 4);
        assert_eq!(hint["matching_count"], 4);
        assert_eq!(hint["top_matches"][0]["index"], 1);
        assert_eq!(hint["top_matches"].as_array().unwrap().len(), 3);
        assert_eq!(page["source_checks"]["github_compared"], 2);
        assert_eq!(page["source_checks"]["github_title_conflicts"], json!([0]));
        assert_eq!(page["result_sources"][0]["engine"], "bing");
    }

    #[test]
    fn result_hints_describe_each_engine_without_guessing_retry_delays() {
        let raw = json!({"results":[
           {"engine":"bing","engines":["bing","duckduckgo","bing"]},
           {"engine":"bing","engines":null},null
        ],"unresponsive_engines":[
           ["google","Suspended: access denied https://example.invalid/private"],
           ["duckduckgo","Too many requests"],["abc","timeout"],
           ["news","server API error"],null,["",42]
        ]})
        .to_string();
        let page = annotate_searxng(searxng_payload(&raw));
        assert_eq!(page["raw_body"], raw);
        assert_eq!(page["partial"], true);
        assert_eq!(page["ok"], true);
        let status = &page["engine_status"];
        let rows = status["engines"].as_array().unwrap();
        assert_eq!(rows.len(), 5);
        let hit = |name: &str| rows.iter().find(|r| r["engine"] == name).unwrap();
        assert_eq!(hit("bing")["result_count"], 2);
        assert_eq!(hit("google")["result_count"], 0);
        assert_eq!(hit("google")["suspended"], true);
        assert_eq!(hit("google")["errors"], json!(["ACCESS_RESTRICTED"]));
        assert_eq!(hit("duckduckgo")["result_count"], 1);
        assert_eq!(hit("duckduckgo")["errors"], json!(["RATE_LIMITED"]));
        assert_eq!(hit("abc")["errors"], json!(["TIMEOUT"]));
        assert_eq!(hit("news")["errors"], json!(["ENGINE_UNAVAILABLE"]));
        assert!(!status.to_string().contains("private"));
        assert!(!status.to_string().contains("retry_after"));
    }

    #[test]
    fn result_hints_prefer_quoted_title_without_reordering_the_provider() {
        let raw = json!({"results":[
            {"title":"2027 coating for extrusion TAPPI events"},
            {"title":"2027 Extrusion    Coating"},
            {"title":"2025 Extrusion Coating TAPPI events"}
        ]})
        .to_string();
        let page = annotate_searxng(searxng_payload(&raw));
        let hint = link_matches(r#"2027 "extrusion coating" TAPPI events"#, &page).unwrap();
        assert_eq!(hint["top_matches"][0]["index"], 1);
        assert_eq!(hint["year_match_count"], 2);
        assert_eq!(hint["matching_count"], 3);
        assert_eq!(page["raw_body"], raw);
    }

    fn searxng_payload(body: &str) -> Json {
        obj([
            ("upstream", s("searxng_cn")),
            ("ok", Json::Bool(true)),
            ("http_status", Json::from(200)),
            ("raw_body", s(body)),
        ])
    }

    #[test]
    fn routed_search_keeps_engine_failures_and_source_dates() {
        let body = r#"{"results":[{"engine":"bing","publishedDate":"2026-12-18"},{"engine":"wiki"}],"unresponsive_engines":[]}"#;
        let out = routed("search.web", &json!({"query":"oil"}), |host, _, _| {
            annotate_searxng(searxng_payload(if host == "seattle" {
                r#"{"results":[],"unresponsive_engines":[["google","access denied"]]}"#
            } else {
                body
            }))
        })
        .unwrap();
        assert_eq!(out["raw_body"], body);
        assert_eq!(
            out["result_sources"],
            json!([{"engine":"bing","engines":null,"publishedDate":"2026-12-18"},{"engine":"wiki","engines":null,"publishedDate":null}])
        );
        assert_eq!(
            out["attempts"][0]["unresponsive_engines"],
            json!([["google", "access denied"]])
        );
        assert_eq!(out["attempts"][1]["unresponsive_engines"], json!([]));
    }

    #[test]
    fn invalid_searxng_rows_do_not_satisfy_minimum() {
        let args = json!({"query":"oil","min_results":2});
        let out = routed("search.web", &args, |host, _, _| {
            annotate_searxng(searxng_payload(if host == "seattle" {
                r#"{"results":[null,{"title":"oil"}]}"#
            } else {
                r#"{"results":[{"title":"oil market"},{"title":"oil prices"}]}"#
            }))
        })
        .unwrap();
        assert_eq!(out["attempts"][0]["result_count"], 1);
        assert_eq!(out["attempts"][0]["error_code"], "INSUFFICIENT_RESULTS");
        assert_eq!(out["attempts"][1]["result_count"], 2);
        assert_eq!(out["result_count"], 2);
    }

    #[test]
    fn searxng_counts_rows_without_shifting_source_indices() {
        let raw = r#"{"results":[null,{},false,"bad",{"engine":"wiki","title":"useful"}]}"#;
        let out = annotate_searxng(searxng_payload(raw));
        assert_eq!(out["result_count"], 1);
        assert_eq!(out["invalid_result_count"], 4);
        assert_eq!(out["ok"], true);
        assert_eq!(out["raw_body"], raw);
        assert_eq!(out["result_sources"][4]["engine"], "wiki");
    }

    #[test]
    fn searxng_invalid_rows_cannot_replace_direct_answers() {
        for raw in [
            r#"{"results":[null]}"#,
            r#"{"results":[{}],"answers":[null," ",{}]}"#,
        ] {
            let out = annotate_searxng(searxng_payload(raw));
            assert_eq!(out["ok"], false);
            assert_eq!(out["result_count"], 0);
            assert_eq!(out["error_code"], "SEARXNG_INVALID_RESPONSE");
        }
        let out = annotate_searxng(searxng_payload(
            r#"{"results":[null],"answers":["100 cm"]}"#,
        ));
        assert_eq!(out["ok"], true);
        assert_eq!(out["result_count"], 0);
        assert_eq!(out["answer_count"], 1);
        assert_eq!(out["answers"][0], "100 cm");
    }

    #[test]
    fn searxng_result_sources_preserves_upstream_engines_array() {
        let res = annotate_searxng(searxng_payload(
            r#"{"results":[{"engine":"bing","engines":["bing"],"publishedDate":"2026-12-20"},{"engine":"bing","engines":["bing","duckduckgo","google"],"publishedDate":null},{"engine":"wiki"}],"unresponsive_engines":[]}"#,
        ));
        assert_eq!(res["ok"], true);
        assert_eq!(
            res["result_sources"],
            json!([
                {"engine":"bing","engines":["bing"],"publishedDate":"2026-12-20"},
                {"engine":"bing","engines":["bing","duckduckgo","google"],"publishedDate":null},
                {"engine":"wiki","engines":null,"publishedDate":null}
            ])
        );
    }

    #[test]
    fn searxng_zero_results_with_failed_engines_is_not_ok() {
        let res = annotate_searxng(searxng_payload(
            r#"{"results":[],"unresponsive_engines":[["baidu","parsing error"]]}"#,
        ));
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(res.get("partial"), Some(&Json::Bool(true)));
        assert_eq!(res.get("result_count"), Some(&Json::from(0)));
        assert_eq!(
            res.get("error_code").and_then(Json::as_str),
            Some("SEARXNG_ENGINES_UNRESPONSIVE")
        );
        assert!(res.get("unresponsive_engines").is_some());
    }

    #[test]
    fn searxng_results_with_failed_engines_is_partial_ok() {
        let res = annotate_searxng(searxng_payload(
            r#"{"results":[{"title":"a"}],"unresponsive_engines":[["google","access denied"]]}"#,
        ));
        assert_eq!(res.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(res.get("partial"), Some(&Json::Bool(true)));
        assert_eq!(res.get("result_count"), Some(&Json::from(1)));
    }

    #[test]
    fn searxng_error_json_and_html_are_not_treated_as_zero_results() {
        let err_json = annotate_searxng(json!({
            "ok": true,
            "raw_body": "{\"error\":\"warming up\"}"
        }));
        assert_eq!(err_json["ok"], false);
        assert_eq!(err_json["error_code"], "SEARXNG_UPSTREAM_ERROR");

        let html_page = annotate_searxng(json!({
            "ok": true,
            "raw_body": "<html><body>Maintenance</body></html>"
        }));
        assert_eq!(html_page["ok"], false);
        assert_eq!(html_page["error_code"], "SEARXNG_INVALID_JSON");

        let missing_results = annotate_searxng(json!({
            "ok": true,
            "raw_body": "{\"query\":\"test\"}"
        }));
        assert_eq!(missing_results["ok"], false);
        assert_eq!(missing_results["error_code"], "SEARXNG_INVALID_RESPONSE");
    }

    #[test]
    fn unknown_named_filters_are_rejected_before_upstream() {
        for (tool, args, argument) in [
            (
                "search.searxng_global",
                json!({"query":"joons","engines":"bogus1523engine"}),
                "engines",
            ),
            (
                "search.searxng_global",
                json!({"query":"joons","categories":"bogus1523cat"}),
                "categories",
            ),
            (
                "search.searxng_cn",
                json!({"query":"joons","engines":"bogus1528engine"}),
                "engines",
            ),
            (
                "search.searxng_cn",
                json!({"query":"joons","time_range":"bogus-range"}),
                "time_range",
            ),
            (
                "search.perq",
                json!({"q":"test","sort":"__bogus_sort_2008__"}),
                "sort",
            ),
            (
                "search.perq",
                json!({"q":"test","audience":"__bogus_audience_2008__"}),
                "audience",
            ),
            (
                "fetch.jina",
                json!({"url":"https://example.com/","accept":"bogus-accept"}),
                "accept",
            ),
            (
                "feed.rsshub",
                json!({"route":"/bogus1623","format":"bogus1623"}),
                "format",
            ),
            (
                "search.openserp",
                json!({"text":"test","engine":"bogus-engine-xyz"}),
                "engine",
            ),
            ("download.aria2", json!({"method":"bogus2313"}), "method"),
        ] {
            let rejected = call_tool(tool, &args).unwrap();
            assert_eq!(rejected["ok"], false, "{tool}");
            assert_eq!(rejected["error_code"], "INVALID_ARGUMENT", "{tool}");
            assert_eq!(rejected["argument"], argument, "{tool}");
            assert!(
                rejected["allowed"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            );
        }
        let tokyo = call_tool(
            "search.searxng_global",
            &json!({"query":"JOONS test","region":"TOKYO"}),
        )
        .unwrap();
        assert_eq!(tokyo["error_code"], "INVALID_ARGUMENT");
        assert_eq!(tokyo["argument"], "region");
    }

    #[test]
    fn guessed_download_defaults_are_not_configured() {
        let _guard = ENV_LOCK.lock().unwrap();
        unsafe {
            env::remove_var("ARIA2_RPC_URL");
            env::remove_var("CHANGEDETECTION_URL");
        }
        let aria2 = call_tool("download.aria2", &json!({"method":"aria2.getGlobalStat"})).unwrap();
        assert_eq!(aria2["error_code"], "NOT_CONFIGURED");
        assert_eq!(aria2["configured"], false);

        unsafe { env::remove_var("BOLTTORRENT_URL") };
        let bt_unconf = call_tool("download.bolttorrent", &json!({"action":"status"})).unwrap();
        assert_eq!(bt_unconf["error_code"], "NOT_CONFIGURED");
        let bt_bad = call_tool("download.bolttorrent", &json!({"action":"bogus"})).unwrap();
        assert_eq!(bt_bad["error_code"], "INVALID_ARGUMENT");
        let bt_del = call_tool(
            "download.bolttorrent",
            &json!({"action":"delete","hashes":"abc","delete_files":true}),
        )
        .unwrap();
        assert_eq!(bt_del["error_code"], "APPROVAL_REQUIRED");
        let watch = call_tool(
            "watch.changedetection",
            &json!({"method":"GET","path":"/api/v1/watch"}),
        )
        .unwrap();
        assert_eq!(watch["error_code"], "NOT_CONFIGURED");
        assert_eq!(watch["configured"], false);
    }

    #[test]
    fn firecrawl_blocked_or_empty_markdown_is_not_success() {
        let mut blocked = json!({
            "ok": true,
            "raw_body": r#"{"success":true,"data":{"markdown":"","metadata":{"statusCode":403,"error":"Blocked insecure target URL"}}}"#
        });
        mark_firecrawl_target(&mut blocked);
        assert_eq!(blocked["ok"], false);
        assert_eq!(blocked["empty"], true);
        assert_eq!(blocked["error_code"], "TARGET_HTTP_ERROR");
        assert_eq!(blocked["target_http_status"], 403);
    }

    #[test]
    fn feed_failure_preserves_original_bytes_before_clipping() {
        let port = serve_once("404 Not Found", &"가".repeat(2000));
        let url = format!("http://127.0.0.1:{port}/missing");
        let out = http_result("rsshub", &url, "GET", &[], None, 5).unwrap();
        assert_eq!(out["raw_body_original_bytes"], 6000);
        assert_eq!(out["raw_body_chars"], 2000);
        assert_eq!(out["raw_body"], "가".repeat(1500));
    }

    #[test]
    fn failed_http_bodies_are_clipped_and_marked_truncated() {
        let html = format!("<html>{}</html>", "x".repeat(2000));
        let mut payload =
            json!({"ok":false,"error_code":"UPSTREAM_HTTP_ERROR","raw_body": html.clone()});
        clip_failed_body(&mut payload);
        assert_eq!(payload["truncated"], true);
        assert_eq!(payload["raw_body"].as_str().unwrap().chars().count(), 1500);
        let mut ok = json!({"ok":true,"raw_body": html});
        clip_failed_body(&mut ok);
        assert!(ok.get("truncated").is_none());
    }

    #[test]
    fn tokyo_web_pages_receive_quality_fields() {
        let page = json!({
            "ok": true,
            "actual_host": "tokyo",
            "raw_body": json!({"results":[{"title":"JOONS","url":"https://example.org/joons","engine":"bing"}]}).to_string()
        });
        let view = web_results::present(&json!({"query":"JOONS test","route":"tokyo"}), page);
        assert_eq!(view["valid_result_count"], 1);
        assert_eq!(view["upstream_result_count"], 1);
        assert!(view.get("result_quality").is_some());
    }

    #[test]
    fn searxng_true_zero_results_stays_ok() {
        let res = annotate_searxng(searxng_payload(
            r#"{"results":[],"unresponsive_engines":[]}"#,
        ));
        assert_eq!(res.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(res.get("partial"), Some(&Json::Bool(false)));
    }

    #[test]
    fn wechat_access_page_is_not_ok() {
        let payload = obj([
            ("upstream", s("trafilatura")),
            ("ok", Json::Bool(true)),
            (
                "stdout",
                s("环境异常 当前环境异常，完成验证后即可继续访问。 去验证"),
            ),
        ]);
        let res = expect_stdout(payload).unwrap();
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(res.get("access_restricted"), Some(&Json::Bool(true)));
        assert_eq!(
            res.get("error_code").and_then(Json::as_str),
            Some("ACCESS_RESTRICTED")
        );
    }

    #[test]
    fn title_only_100ppi_gate_fails_for_named_and_routed_extraction() {
        let title = "生意社 - 大宗商品数据商，大宗商品价格行情";
        let named =
            expect_stdout(serde_json::json!({"ok":true,"stdout":format!("{title}\n")})).unwrap();
        let routed = expect_body(serde_json::json!({"ok":true,"raw_body":title})).unwrap();
        for result in [named, routed] {
            assert_eq!(result["ok"], false);
            assert_eq!(result["error_code"], "ACCESS_RESTRICTED");
        }
        let article = format!("{title}\n| Product | Price |\n| Oil | 70 |");
        let result = expect_body(serde_json::json!({"ok":true,"raw_body":article})).unwrap();
        assert_eq!(result["ok"], true);
        assert_eq!(result["raw_body"], article);
    }

    #[test]
    fn crawl_submission_needs_a_real_job_id_and_no_explicit_failure() {
        for raw in [
            json!({}),
            json!({"id":null}),
            json!({"id":"   "}),
            json!({"id":17}),
            json!({"id":"job","success":false}),
            json!({"id":"job","data":[]}),
        ] {
            let mut response = json!({"ok":true, "raw_body":raw.to_string()});
            let original = response.clone();
            mark_submission(&mut response, "crawl");
            assert_eq!(response, original);
        }
        for mode in ["crawl", "scrape"] {
            let mut job = json!({"ok":true,"raw_body":r#"{"success":true,"id":"job"}"#});
            mark_submission(&mut job, mode);
            assert_eq!(job.get("crawl_state").is_some(), mode == "crawl");
        }
    }

    #[test]
    fn crawl_status_uses_the_http_payload_and_offset_errors_are_explicit() {
        for bad in [json!("3"), json!(-1), json!(false)] {
            assert!(
                call_tool(
                    "search.openserp",
                    &json!({"engine":"bing","text":"example","start":bad})
                )
                .unwrap()["error"]
                    .as_str()
                    .unwrap()
                    .contains("start")
            );
        }
        let mut job = json!({"ok":true,"raw_body":json!({"id":"example"}).to_string()});
        mark_submission(&mut job, "crawl");
        assert_eq!(job["crawl_state"], "submitted");
        for (body, ok) in [
            (json!({"success":false}), false),
            (json!({"results":[{"success":false}]}), false),
            (
                json!({"results":[{"success":false},{"success":true}]}),
                true,
            ),
        ] {
            let mut reply = json!({"ok":true,"raw_body":body.to_string()});
            mark_crawl_failure(&mut reply);
            assert_eq!(reply["ok"], ok);
        }
    }

    #[test]
    fn short_captcha_definition_is_not_a_challenge() {
        for (body, ok) in [
            (
                "# CAPTCHA\nA CAPTCHA is a test that separates humans and machines.",
                true,
            ),
            ("Please complete the CAPTCHA", false),
            ("# CAPTCHA", false),
            ("Verify you are human", false),
        ] {
            let result = expect_stdout(json!({"ok":true,"stdout":body})).unwrap();
            assert_eq!(result["ok"], ok);
            assert_eq!(result["stdout"], body);
        }
    }
    #[test]
    fn long_article_mentioning_captcha_stays_ok() {
        let payload = obj([
            ("upstream", s("firecrawl")),
            ("ok", Json::Bool(true)),
            (
                "raw_body",
                s(&"article text about captcha systems. ".repeat(300)),
            ),
        ]);
        let res = expect_body(payload).unwrap();
        assert_eq!(res.get("ok"), Some(&Json::Bool(true)));
    }

    #[test]
    fn guide_tool_returns_routing_manual() {
        let res = call_tool("search.guide", &obj([])).unwrap();
        assert_eq!(res.get("ok"), Some(&Json::Bool(true)));
        let guide = res.get("guide").and_then(Json::as_str).unwrap();
        assert!(guide.contains("check.ip"), "{guide}");
        assert!(guide.contains("ACCESS_RESTRICTED"), "{guide}");
        assert_eq!(res["guide_revision"], "search-horizon-1");
        assert!(guide.contains("search-horizon-1"), "{guide}");
        for part in [
            "Semantic Scholar",
            "title, year and DOI",
            "10.1038/nature16961",
            "Crossref",
            "journal-article",
            "fetch.jina",
            "underscore aliases",
            "`search_web`",
            "`fetch_jina`",
            "published-online",
            "published-print",
            "proceedings",
            "site_matches.top_matches",
            "MATCHED",
            "raw_body.results",
            "URL hostname",
        ] {
            assert!(guide.contains(part), "{part}");
        }
    }

    #[test]
    fn guide_limits_pageno_and_stops_on_access_restriction() {
        let res = call_tool("search.guide", &obj([])).unwrap();
        let guide = res.get("guide").and_then(Json::as_str).unwrap();
        assert!(
            !guide.contains("`pageno` accepts integers from 1 to 50."),
            "{guide}"
        );
        assert!(
            guide.contains("Routed `search.web` does not accept `pageno`."),
            "{guide}"
        );
        assert!(
            guide.contains("Stop on an explicit CAPTCHA, login requirement, paywall or\nbudget block, including `ACCESS_RESTRICTED`"),
            "{guide}"
        );
        assert!(
            !guide.contains("re-route to another extractor/host"),
            "{guide}"
        );
        assert!(
            !guide.contains("trafilatura ACCESS_RESTRICTED first"),
            "{guide}"
        );
        assert!(guide.contains("do not re-route around it"), "{guide}");
    }

    #[test]
    fn ytdlp_description_and_schema_allow_only_info_and_subs() {
        let Json::Array(items) = list_tools() else {
            panic!("tools list must be an array");
        };
        let tool = items
            .iter()
            .find(|t| t.get("name").and_then(Json::as_str) == Some("media.ytdlp"))
            .unwrap();
        let desc = tool.get("description").and_then(Json::as_str).unwrap();
        assert!(!desc.contains("formats, or subtitle"), "{desc}");
        assert!(desc.contains("'info'") && desc.contains("'subs'"), "{desc}");
        let mode = tool
            .pointer("/inputSchema/properties/mode/description")
            .and_then(Json::as_str)
            .unwrap();
        assert!(mode.contains("'info'") && mode.contains("'subs'"), "{mode}");
        let rejected = call_tool(
            "media.ytdlp",
            &json!({"url":"https://example.org/","mode":"formats"}),
        )
        .unwrap();
        assert_eq!(rejected["ok"], false);
        assert_eq!(rejected["error_code"], "INVALID_ARGUMENT");
        assert!(
            rejected["error"]
                .as_str()
                .unwrap()
                .contains("use 'info' or 'subs'")
        );
    }

    #[test]
    fn jina_description_points_at_host_8083_not_searxng_8081() {
        let Json::Array(items) = list_tools() else {
            panic!("tools list must be an array");
        };
        let jina = items
            .iter()
            .find(|t| t.get("name").and_then(Json::as_str) == Some("fetch.jina"))
            .unwrap();
        let desc = jina.get("description").and_then(Json::as_str).unwrap();
        assert!(desc.contains("8083"), "{desc}");
        assert!(desc.contains("NOT_CONFIGURED"), "{desc}");
        assert!(!desc.contains("(port 8081)"), "{desc}");
    }

    #[test]
    fn compressed_sitemap_never_dispatches() {
        let r = routed_with_budget(
            "fetch.extract",
            &json!({"url":"https://example.com/news.xml.gz?q=1"}),
            Duration::from_secs(1),
            false,
            |_, _, _| panic!("unexpected dispatch"),
        )
        .unwrap();
        assert_eq!(r["error_code"], "UNSUPPORTED_MEDIA_TYPE");
    }

    #[test]
    fn routed_search_records_skipped_attempts_when_budget_exhausted() {
        let args = json!({"query": "site:qq.com budget test", "min_results": 2});
        let mut dispatched = Vec::new();
        let out = routed_with_budget(
            "search.web",
            &args,
            Duration::from_millis(80),
            false,
            |host, _, _| {
                dispatched.push(host);
                std::thread::sleep(Duration::from_millis(100));
                json!({"ok": false, "error_code": "TIMEOUT"})
            },
        )
        .unwrap();
        assert_eq!(dispatched, vec!["shanghai"]);
        assert_eq!(out["fallback_used"], false);
        let attempts = out["attempts"].as_array().unwrap();
        assert_eq!(attempts.len(), 3);
        assert_eq!(attempts[0]["requested_host"], "shanghai");
        assert_eq!(attempts[0].get("skipped"), None);
        for skipped in &attempts[1..] {
            assert_eq!(skipped["skipped"], true);
            assert_eq!(skipped["error_code"], "BUDGET_EXHAUSTED");
            assert_eq!(skipped["skip_reason"], "total_time_budget_exhausted");
        }
    }

    #[test]
    fn short_article_access_restriction_distinguishes_upstream_and_post_check() {
        let restricted = expect_body(json!({
            "ok": true,
            "body_status": "complete",
            "raw_body": "环境异常 当前环境异常，完成验证后即可继续访问。 去验证"
        }))
        .unwrap();
        assert_eq!(restricted["ok"], false);
        assert_eq!(restricted["error_code"], "ACCESS_RESTRICTED");
        assert_eq!(restricted["upstream_body_status"], "complete");
        assert_eq!(restricted["post_check_status"], "access_restricted");
        assert_eq!(restricted["restriction_stage"], "post_extract_marker_check");
        assert_eq!(restricted["upstream_status_conflict"], true);
        assert!(
            restricted["matched_marker"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );

        let normal_short = expect_body(json!({
            "ok": true,
            "body_status": "complete",
            "raw_body": "Short public announcement: maintenance completes at 03:00 UTC."
        }))
        .unwrap();
        assert_eq!(normal_short["ok"], true);
        assert_eq!(normal_short["body_status"], "complete");
        assert!(normal_short.get("access_restricted").is_none());
        assert!(normal_short.get("upstream_status_conflict").is_none());
    }

    #[test]
    fn routed_search_preserves_direct_answer_on_its_own_attempt_after_fallback() {
        let args = json!({"query": "site:qq.com 1m in cm", "min_results": 1});
        let out = routed("search.web", &args, |host, _, _| match host {
            "shanghai" => annotate_searxng(searxng_payload(
                r#"{"results":[],"answers":["100 cm"],"unresponsive_engines":[]}"#,
            )),
            "seattle" => annotate_searxng(searxng_payload(
                r#"{"results":[{"title":"Length conversion","engine":"bing","url":"https://www.qq.com/conversion"}],"answers":[],"unresponsive_engines":[]}"#,
            )),
            _ => json!({"ok": false, "error_code": "TIMEOUT"}),
        })
        .unwrap();
        // Selected result is from seattle (1 link, no direct answers merged in)
        assert_eq!(out["result_count"], 1);
        assert_eq!(out["answer_count"], 0);
        assert_eq!(out["has_answers"], false);
        assert!(out.get("answers").is_none());
        // First attempt (shanghai) preserves its own direct answer bound strictly to that attempt
        let attempts = out["attempts"].as_array().unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts[0]["requested_host"], "shanghai");
        assert_eq!(attempts[0]["result_count"], 0);
        assert_eq!(attempts[0]["answer_count"], 1);
        assert_eq!(attempts[0]["has_answers"], true);
        assert_eq!(attempts[0]["answers"], json!(["100 cm"]));
        assert_eq!(attempts[1]["requested_host"], "seattle");
        assert_eq!(attempts[1]["result_count"], 1);
        assert_eq!(attempts[1]["answer_count"], 0);
        assert_eq!(attempts[1]["has_answers"], false);
        assert!(attempts[1].get("answers").is_none());
    }
}

#[cfg(test)]
mod automatic_recovery {
    use super::*;
    #[test]
    fn partial_uses_one_healthy_pool() {
        let mut calls = 0;
        let value = auto_pool(&json!({"query":"q"}), false, 12, |a, _| {
            calls += 1;
            Ok(if calls == 1 {
                json!({"ok":true,"partial":true,"result_count":3,"elapsed_ms":17})
            } else {
                assert_eq!(a["engines"], "bing,google cse");
                json!({"ok":true,"partial":false,"result_count":4,"elapsed_ms":29})
            })
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(value["engine_attempts"][0]["elapsed_ms"], 17);
        assert_eq!(value["engine_attempts"][1]["elapsed_ms"], 29);
        assert_eq!(value["engine_fallback_used"], true);
    }
    #[test]
    fn preserve_good_rows_and_explicit_pins() {
        for a in [
            json!({"query":"q"}),
            json!({"query":"q","engines":"baidu"}),
            json!({"query":"q","fallback":"deny"}),
        ] {
            let mut calls = 0;
            let v = auto_pool(&a, true, 10, |_, _| {
                calls += 1;
                Ok(if calls == 1 {
                    json!({"ok":true,"partial":true,"result_count":7})
                } else {
                    json!({"ok":false})
                })
            })
            .unwrap();
            assert_eq!(v["result_count"], 7);
            if calls == 2 {
                assert!(v["engine_attempts"][0].get("elapsed_ms").is_none());
                assert!(v["engine_attempts"][1].get("elapsed_ms").is_none());
            }
            assert_eq!(
                calls,
                if a.as_object().unwrap().len() == 1 {
                    2
                } else {
                    1
                }
            );
        }
    }
    #[test]
    fn only_general_baidu() {
        let v = baidu_rows(
            &json!({"results":[{"title":"dev","url":"https://kaifa.baidu.com","engine":"baidu kaifa"},{"title":"weather","url":"https://weather.com.cn","engine":"baidu"}]}),
            5,
        );
        assert_eq!(v.len(), 1);
        assert_eq!(v[0]["title"], "weather");
    }
}

#[cfg(test)]
mod media_tests {
    use super::*;
    #[test]
    fn binary_pdf_is_not_an_article() {
        let mut calls = 0;
        let out = routed(
            "fetch.extract",
            &json!({"url":"https://example.org/report"}),
            |_, _, _| {
                calls += 1;
                json!({"ok":true,"raw_body":"\u{feff} %PDF-1.4\nstream","body_status":"complete"})
            },
        )
        .unwrap();
        assert_eq!(out["ok"], false);
        assert_eq!(out["error_code"], "UNSUPPORTED_MEDIA_TYPE");
        assert_eq!(out["source_url"], "https://example.org/report");
        assert!(!out.to_string().contains("%PDF"));
        assert_eq!(calls, 1);
    }
}

#[cfg(test)]
mod sitemap_tests {
    use super::*;
    #[test]
    fn sitemap_dispatch_preserves_origin_and_skips_regular_articles() {
        for (url, engine) in [
            ("https://example.org/wp-sitemap.xml?q=1", "sitemap"),
            ("https://example.org/news?sitemap.xml", "direct_extract"),
            ("https://example.org/feed.xml", "direct_extract"),
        ] {
            routed(
                "fetch.extract",
                &json!({"url":url,"route":"frankfurt","fallback":"deny"}),
                |host, selected, _| {
                    assert_eq!(host, "frankfurt");
                    assert_eq!(selected, engine);
                    json!({"ok":true,"raw_body":"sample"})
                },
            )
            .unwrap();
        }
    }
}

#[cfg(test)]
mod quality_pool {
    use super::*;
    #[test]
    fn prefer_topic_over_calendar_in_both_directions() {
        let useful = json!({"ok":true,"partial":true,"result_count":1,"raw_body":json!({"results":[{"title":"TAPPI extrusion coating 2027"}]}).to_string()});
        let noisy = json!({"ok":true,"partial":true,"result_count":15,"raw_body":json!({"results":vec![json!({"title":"2027 calendar"});15]}).to_string()});
        for pair in [
            [noisy.clone(), useful.clone()],
            [useful.clone(), noisy.clone()],
        ] {
            let mut it = pair.into_iter();
            let v = auto_pool(
                &json!({"query":"2027 TAPPI extrusion coating"}),
                false,
                10,
                |_, _| Ok(it.next().unwrap()),
            )
            .unwrap();
            assert_eq!(v["raw_body"], useful["raw_body"]);
        }
    }
}

#[cfg(test)]
mod year_quality {
    use super::*;
    #[test]
    fn topic_and_year_before_wrong_year() {
        let out = json!({"raw_body":json!({"results":[{"title":"2027 calendar"},{"title":"TAPPI extrusion coating course 2021"},{"title":"TAPPI extrusion 2027"}]}).to_string()});
        let h = link_matches("2027 TAPPI extrusion coating course", &out).unwrap();
        assert_eq!(h["indices"], json!([2, 1]));
        assert_eq!(h["year_match_count"], 1);
    }
}

#[cfg(test)]
mod fast_web_tests {
    use super::*;
    #[test]
    fn fast_web_skip_duplicate_pool() {
        let mut calls = 0;
        let results = vec![json!({"title":"Rust ownership manual"}); 5];
        auto_pool(&json!({"query":"Rust ownership"}),false,12,|_,_|{
      calls+=1;Ok(json!({"ok":true,"partial":true,"result_count":5,"raw_body":json!({"results":results}).to_string()}))
   }).unwrap();
        assert_eq!(calls, 1);
    }
}

#[test]
fn default_web_cache_only_exact_success() {
    let q = json!({"query":"fixture A"});
    let run = || Ok(json!({"ok":true,"target_region":"global","result_count":1}));
    assert_eq!(default_web(&q, run).unwrap()["search_cached"], false);
    assert_eq!(default_web(&q, || panic!()).unwrap()["search_cached"], true);
    assert!(
        default_web(&json!({"query":"fixture A","pageno":2}), || Err(
            "not cached".into()
        ))
        .is_err()
    );
    assert!(default_web(&json!({"query":"fixture B"}), || Err("not cached".into())).is_err());
}

#[test]
fn strong_first_hit_avoids_repeat() {
    let rows:Vec<_>=(0..7).map(|i|json!({"engine":"yahoo","url":format!("https://docs.example.org/{i}"),"title":if i<2{"Python asyncio"}else{"Python examples"}})).collect();
    let page = json!({"ok":true,"raw_body":json!({"results":rows}).to_string()});
    assert!(direct_page(
        &json!({"query":"site:docs.example.org Python asyncio"}),
        &page
    ));
    assert!(!direct_page(
        &json!({"query":"site:wrong.org Python asyncio"}),
        &page
    ));
    assert!(!direct_page(&json!({"query":"Python asyncio 2027"}), &page));
}

#[test]
fn local_browser_boundary() {
    assert!(local_route("auto", false));
    assert!(!local_route("auto", true));
    assert!(!local_route("seattle", false));
    assert!(!local_route("frankfurt", false));
    assert_eq!(
        browser_search(&json!({}), "test", 1)["error_code"],
        "LOCAL_BROWSER_CONFIG"
    );
}

#[test]
fn gallery_dl_dump_json_detects_extractor_error_row() {
    let mut ok_row = json!({"ok": true, "exit_code": 0, "stdout": "[[2, {\"title\": \"sample\"}]]", "stderr": ""});
    check_gallery_dl_dump(&mut ok_row);
    assert_eq!(ok_row["ok"], true);
    assert!(ok_row.get("error_code").is_none());

    let mut empty = json!({"ok": true, "exit_code": 0, "stdout": "[]", "stderr": ""});
    check_gallery_dl_dump(&mut empty);
    assert_eq!(empty["ok"], true);

    let mut err_row = json!({
        "ok": true,
        "exit_code": 0,
        "stdout": "[[-1, {\"error\": \"HttpError\", \"message\": \"404 Not Found\"}]]",
        "stderr": "warn"
    });
    check_gallery_dl_dump(&mut err_row);
    assert_eq!(err_row["ok"], false);
    assert_eq!(err_row["error_code"], "UPSTREAM_EXTRACTOR_ERROR");
    assert_eq!(err_row["message"], "404 Not Found");
    assert!(err_row.get("partial").is_none());
    assert!(err_row["stdout"].as_str().unwrap().contains("HttpError"));
    assert_eq!(err_row["stderr"], "warn");

    let mut http_err = json!({
        "ok": true,
        "exit_code": 0,
        "stdout": "[[\"HttpError\", \"429 Too Many Requests\"]]",
        "stderr": ""
    });
    check_gallery_dl_dump(&mut http_err);
    assert_eq!(http_err["ok"], false);
    assert_eq!(http_err["error_code"], "UPSTREAM_EXTRACTOR_ERROR");
    assert_eq!(http_err["message"], "429 Too Many Requests");
    assert!(http_err.get("partial").is_none());

    let mut mixed = json!({
        "ok": true,
        "exit_code": 0,
        "stdout": "[[2, {\"title\": \"ok\"}], [\"HttpError\", \"429\"]]",
        "stderr": "partial-warn"
    });
    check_gallery_dl_dump(&mut mixed);
    assert_eq!(mixed["ok"], false);
    assert_eq!(mixed["partial"], true);
    assert_eq!(mixed["error_code"], "UPSTREAM_EXTRACTOR_ERROR");
    assert_eq!(mixed["stderr"], "partial-warn");

    for bad in ["<html>error</html>", "{\"error\":\"bad\"}"] {
        let mut invalid = json!({"ok": true, "exit_code": 0, "stdout": bad, "stderr": "s"});
        check_gallery_dl_dump(&mut invalid);
        assert_eq!(invalid["ok"], false, "{bad}");
        assert_eq!(invalid["error_code"], "INVALID_RESPONSE", "{bad}");
        assert_eq!(invalid["stdout"], bad);
        assert_eq!(invalid["stderr"], "s");
    }

    let mut nonzero = json!({"ok": false, "exit_code": 2, "stdout": "not-json", "stderr": "boom"});
    check_gallery_dl_dump(&mut nonzero);
    assert_eq!(nonzero["ok"], false);
    assert_eq!(nonzero["exit_code"], 2);
    assert!(nonzero.get("error_code").is_none());
}
