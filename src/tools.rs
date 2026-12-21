//! Explicit engines stay single-shot; fetch.extract and search.web route by exit.

use serde_json::json;
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::http;
use crate::json::{self, Json, obj};

pub fn list_tools() -> Json {
    Json::Array(vec![
        tool_def(
            "search.guide",
            "Use fetch.extract for known URLs (Shanghai first for China) and search.web for routed SearXNG. Read measured exits and attempts; named engines stay single-shot.",
            obj([
                ("type", Json::String("object".into())),
                ("properties", obj([])),
            ]),
        ),
        route_tool(false),
        route_tool(true),
        tool_def(
            "search.perq",
            "Search Perq's public offers API using system curl. Read-only; no claims, signup, credentials, or arbitrary URLs. Returns the raw upstream body and HTTP status.",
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
                        "category": str_prop("Optional Perq category filter."),
                        "type": str_prop("Optional Perq offer type filter."),
                        "audience": str_prop("Optional Perq audience filter."),
                        "status": str_prop("Optional Perq status filter."),
                        "sort": str_prop("Optional Perq sort order.")
                    }),
                ),
                ("required", Json::Array(vec![Json::String("q".into())])),
                ("additionalProperties", Json::Bool(false)),
            ]),
        ),
        tool_def(
            "search.searxng_cn",
            "Query Shanghai SearXNG for Chinese domestic sources (Baidu, Sogou, Quark/Shenma, 360search). Returns raw JSON, result_count and partial:true for unresponsive engines. Zero results with failed engines is ok:false. Single region; use search.web for automatic fallback.",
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
                                "Optional comma-separated categories (e.g. general, news, images, it).",
                            ),
                        ),
                        (
                            "engines",
                            str_prop("Optional comma-separated engines (e.g. baidu,sogou,quark)."),
                        ),
                        (
                            "time_range",
                            str_prop("Optional time_range: day, month, or year."),
                        ),
                        ("pageno", int_prop("Optional page number (default 1).")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("query".into())])),
            ]),
        ),
        tool_def(
            "search.searxng_global",
            "Query Seattle or Frankfurt SearXNG for international sources (Google, Bing, DuckDuckGo). Returns raw JSON, result_count and partial:true for unresponsive engines. Zero results with failed engines is ok:false. Single region; use search.web for automatic fallback.",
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
                                "Explicit instance selector: 'seattle' or 'frankfurt' (default 'seattle').",
                            ),
                        ),
                        (
                            "language",
                            str_prop("Optional language code (e.g. en, ko, zh)."),
                        ),
                        (
                            "categories",
                            str_prop(
                                "Optional comma-separated categories (e.g. general, news, images, it).",
                            ),
                        ),
                        (
                            "engines",
                            str_prop(
                                "Optional comma-separated engines (e.g. google,bing,duckduckgo).",
                            ),
                        ),
                        (
                            "time_range",
                            str_prop("Optional time_range: day, month, or year."),
                        ),
                        ("pageno", int_prop("Optional page number (default 1).")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("query".into())])),
            ]),
        ),
        tool_def(
            "search.openserp",
            "Purpose: Query self-hosted karust/openserp browser-backed SERP API (Google, Bing, Yandex, Baidu, DuckDuckGo, Ecosia). Returns engine-specific browser results and ranks independently of SearXNG. Requires OPENSERP_URL to be set explicitly (self-hosted, e.g. http://127.0.0.1:7000); unset returns error_code NOT_CONFIGURED instead of guessing a default.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "engine",
                            str_prop(
                                "Explicit engine name: google, bing, yandex, baidu, duckduckgo, ecosia, or mega.",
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
                            "extract",
                            int_prop("Optional extract count (0-5) for page Markdown."),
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
            "Purpose: Invoke yokingma/one-search-mcp local Chromium search (Bing, Google, Baidu, Sogou) without API keys. Use when browser-rendered local search results are needed. Separate from SearXNG and openserp.",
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
                            str_prop("Optional format: markdown (default), json, txt, csv, xml."),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "fetch.firecrawl",
            "Purpose: Scrape or crawl a URL, including dynamically rendered content, via internal self-hosted Firecrawl API (AGPL-3.0). Returns raw upstream JSON verbatim. Requires FIRECRAWL_URL to be set explicitly (e.g. http://127.0.0.1:3002); unset returns error_code NOT_CONFIGURED. Empty response body returns ok:false with empty:true.",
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
            "Purpose: Convert a URL to LLM-friendly Markdown via self-hosted jina-ai/reader:oss Docker service. Requires JINA_READER_URL to be set explicitly to the host-mapped address (deploy compose maps host 127.0.0.1:8083 to container 8081; host port 8081 is the Seattle SearXNG instance, never Jina). Unset returns error_code NOT_CONFIGURED; there is no public r.jina.ai fallback. Use when fetching JS-rendered or CJK pages needing bundled Chromium and CJK fonts. Difference: lighter single-container alternative to Firecrawl/Crawl4AI and supports JS unlike Trafilatura. Empty body returns ok:false with empty:true.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        ("url", str_prop("Target URL to convert to Markdown.")),
                        (
                            "accept",
                            str_prop(
                                "Optional Accept header: text/plain (default) or application/json.",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "fetch.crawl4ai",
            "Purpose: Crawl dynamic or session-based pages via self-hosted Crawl4AI API (Apache-2.0). Use when persistent browser profiles, JS hooks, or raw Crawl4AI Markdown output are needed. Requires CRAWL4AI_URL to be set explicitly (e.g. http://127.0.0.1:11235); unset returns error_code NOT_CONFIGURED. Empty response body returns ok:false with empty:true.",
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
            "Purpose: Fetch and parse a URL via upstream Scrapling CLI (BSD-3-Clause) in the requested mode. Returns raw stdout/stderr verbatim.",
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
            "feed.rsshub",
            "Purpose: Fetch raw RSS/Atom/JSON feed XML from internal self-hosted RSSHub (AGPL-3.0). Use when polling Chinese and global platform updates (Bilibili, Zhihu, Weibo, GitHub). Difference: retrieves structured feeds rather than web search results or single-page HTML. Requires RSSHUB_URL to be set explicitly (e.g. http://127.0.0.1:1200); unset returns error_code NOT_CONFIGURED.",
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
                                "Optional query format (e.g. 'json' or omit for default RSS/XML).",
                            ),
                        ),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("route".into())])),
            ]),
        ),
        tool_def(
            "cn.wechat",
            "Purpose: Fetch WeChat Official Account articles/feeds via self-hosted tmwgsicp/wechat-download-api (AGPL-3.0) on the China node. Requires WECHAT_API_URL. The caller decides whether to use another available source.",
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
            "Purpose: Call internal self-hosted changedetection.io REST API (port 5000) to list, inspect, or register page-change watches. Use for ongoing URL monitoring rather than one-off searches.",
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
            "Purpose: Snapshot and archive URLs via self-hosted ArchiveBox CLI (default server port 5797). Use when permanent local webpage preservation is requested.",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "action",
                            str_prop("CLI action: 'add' (default), 'list', or 'status'."),
                        ),
                        ("url", str_prop("Target URL when action is 'add'.")),
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("action".into())])),
            ]),
        ),
        tool_def(
            "media.ytdlp",
            "Purpose: Retrieve video metadata, formats, or subtitle info via upstream yt-dlp CLI. Use for YouTube/Bilibili/video pages instead of HTML scraping.",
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
                    ]),
                ),
                ("required", Json::Array(vec![Json::String("url".into())])),
            ]),
        ),
        tool_def(
            "download.aria2",
            "Purpose: Forward raw JSON-RPC requests to internal aria2 daemon (default port 6800). Use when managing large file downloads or checking download queues. Difference: handles direct file transfers rather than web scraping, media metadata (yt-dlp), or image galleries (gallery-dl).",
            obj([
                ("type", Json::String("object".into())),
                (
                    "properties",
                    obj([
                        (
                            "method",
                            str_prop(
                                "aria2 JSON-RPC method, e.g. 'aria2.addUri', 'aria2.getGlobalStat', 'aria2.tellActive'.",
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
            "Purpose: Run upstream gallery-dl CLI to inspect metadata JSON or download image galleries. Use when extracting collections from image-hosting sites. Difference: targets image galleries rather than video streams/subtitles (yt-dlp) or generic file downloads (aria2).",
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
    ])
}

pub fn call_tool(name: &str, args: &Json) -> Result<Json, String> {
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

    match name {
        "search.guide" => Ok(obj([
            ("ok", Json::Bool(true)),
            (
                "guide",
                Json::String(include_str!("../docs/routing.md").into()),
            ),
        ])),
        "fetch.extract" | "search.web" => routed(name, args, |host, engine, remaining| {
            dispatch_route(host, engine, args, timeout.min(remaining))
        }),
        "search.perq" => call_perq(args, timeout, "curl"),
        "search.searxng_cn" => {
            let base =
                env::var("SEARXNG_CN_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
            call_searxng(&base, "searxng_cn", args, timeout)
        }
        "search.searxng_global" => {
            let region = args
                .get("region")
                .and_then(Json::as_str)
                .unwrap_or("seattle");
            let base = match region {
                "seattle" => env::var("SEARXNG_GLOBAL_SEATTLE_URL")
                    .or_else(|_| env::var("SEARXNG_GLOBAL_URL"))
                    .unwrap_or_else(|_| "http://127.0.0.1:8081".into()),
                "frankfurt" => env::var("SEARXNG_GLOBAL_FRANKFURT_URL")
                    .unwrap_or_else(|_| "http://127.0.0.1:8082".into()),
                other => {
                    return Err(format!(
                        "unsupported region '{other}': must be 'seattle' or 'frankfurt' (no auto-fallback)"
                    ));
                }
            };
            call_searxng(&base, &format!("searxng_global:{region}"), args, timeout)
        }
        "search.openserp" => {
            let engine = req_str(args, "engine")?;
            let text = req_str(args, "text")?;
            let base = match configured_base("OPENSERP_URL", "openserp", "http://127.0.0.1:7000") {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let mut qs = format!("text={}", json::url_encode(text));
            append_opt_param(&mut qs, "lang", args.get("lang"));
            append_opt_param(&mut qs, "region", args.get("region"));
            append_opt_raw(&mut qs, "limit", args.get("limit"));
            append_opt_raw(&mut qs, "extract", args.get("extract"));
            let url = format!(
                "{}/{}/search?{}",
                base.trim_end_matches('/'),
                json::url_encode(engine),
                qs
            );
            expect_body(http_result("openserp", &url, "GET", &[], None, timeout)?)
        }
        "search.one_search" => {
            let bin = env::var("ONE_SEARCH_BIN").unwrap_or_else(|_| "one-search-mcp".into());
            let query = req_str(args, "query")?;
            let mut cmd_args = vec![query.to_string()];
            if let Some(engine) = args.get("engine").and_then(Json::as_str) {
                cmd_args.push("--engine".to_string());
                cmd_args.push(engine.to_string());
            }
            expect_stdout(cli_result("one-search-mcp", &bin, &cmd_args)?)
        }
        "fetch.trafilatura" => {
            let bin = env::var("TRAFILATURA_BIN").unwrap_or_else(|_| "trafilatura".into());
            let url = req_str(args, "url")?;
            let fmt = args
                .get("output_format")
                .and_then(Json::as_str)
                .unwrap_or("markdown");
            let cmd_args = vec![
                "-u".to_string(),
                url.to_string(),
                "--output-format".to_string(),
                fmt.to_string(),
            ];
            expect_stdout(cli_result("trafilatura", &bin, &cmd_args)?)
        }
        "fetch.firecrawl" => {
            let target_url = req_str(args, "url")?;
            let mode = args.get("mode").and_then(Json::as_str).unwrap_or("scrape");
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
            expect_body(http_result(
                "firecrawl",
                &url,
                "POST",
                &[("Content-Type", "application/json")],
                Some(&payload),
                timeout,
            )?)
        }
        "fetch.jina" => {
            let target_url = req_str(args, "url")?;
            let accept = args
                .get("accept")
                .and_then(Json::as_str)
                .unwrap_or("text/plain");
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
            expect_body(http_result(
                "jina-reader-oss",
                &url,
                "GET",
                &[("Accept", accept)],
                None,
                timeout,
            )?)
        }
        "fetch.crawl4ai" => {
            let target_url = req_str(args, "url")?;
            let endpoint = args
                .get("endpoint")
                .and_then(Json::as_str)
                .unwrap_or("/crawl");
            let base = match configured_base("CRAWL4AI_URL", "crawl4ai", "http://127.0.0.1:11235") {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let url = format!("{}{endpoint}", base.trim_end_matches('/'));
            let payload = serde_json::json!({"urls": [target_url]}).to_string();
            expect_body(http_result(
                "crawl4ai",
                &url,
                "POST",
                &[("Content-Type", "application/json")],
                Some(&payload),
                timeout,
            )?)
        }
        "fetch.scrapling" => {
            let bin = env::var("SCRAPLING_BIN").unwrap_or_else(|_| "scrapling".into());
            let url = req_str(args, "url")?;
            let mode = args.get("mode").and_then(Json::as_str).unwrap_or("get");
            let cmd_args = vec![
                "extract".to_string(),
                mode.to_string(),
                url.to_string(),
                "-".to_string(),
            ];
            expect_stdout(cli_result("scrapling", &bin, &cmd_args)?)
        }
        "feed.rsshub" => {
            let route = req_str(args, "route")?;
            if !route.starts_with('/') {
                return Err("route must start with '/'".into());
            }
            let base = match configured_base("RSSHUB_URL", "rsshub", "http://127.0.0.1:1200") {
                Ok(b) => b,
                Err(payload) => return Ok(payload),
            };
            let mut url = format!("{}{route}", base.trim_end_matches('/'));
            if let Some(fmt) = args.get("format").and_then(Json::as_str) {
                let sep = if url.contains('?') { '&' } else { '?' };
                url.push(sep);
                url.push_str(&format!("format={}", json::url_encode(fmt)));
            }
            expect_body(http_result("rsshub", &url, "GET", &[], None, timeout)?)
        }
        "cn.wechat" => {
            let base =
                env::var("WECHAT_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8090".into());
            let path = req_str(args, "path")?;
            let method = args.get("method").and_then(Json::as_str).unwrap_or("GET");
            let body = args.get("body").and_then(Json::as_str);
            let url = format!("{}{path}", base.trim_end_matches('/'));
            let headers = if body.is_some() {
                vec![("Content-Type", "application/json")]
            } else {
                vec![]
            };
            http_result("wechat-download-api", &url, method, &headers, body, timeout)
        }
        "watch.changedetection" => {
            let base =
                env::var("CHANGEDETECTION_URL").unwrap_or_else(|_| "http://127.0.0.1:5000".into());
            let path = req_str(args, "path")?;
            let method = args.get("method").and_then(Json::as_str).unwrap_or("GET");
            let body = args.get("body").and_then(Json::as_str);
            let url = format!("{}{path}", base.trim_end_matches('/'));
            let headers = if body.is_some() {
                vec![("Content-Type", "application/json")]
            } else {
                vec![]
            };
            http_result("changedetection.io", &url, method, &headers, body, timeout)
        }
        "archive.archivebox" => {
            let bin = env::var("ARCHIVEBOX_BIN").unwrap_or_else(|_| "archivebox".into());
            let action = req_str(args, "action")?;
            let cmd_args = match action {
                "add" => {
                    let url = req_str(args, "url")?;
                    vec!["add".to_string(), url.to_string()]
                }
                "list" => vec!["list".to_string()],
                "status" => vec!["status".to_string()],
                other => {
                    return Err(format!(
                        "unsupported action '{other}': use add, list, or status"
                    ));
                }
            };
            cli_result("archivebox", &bin, &cmd_args)
        }
        "media.ytdlp" => {
            let bin = env::var("YTDLP_BIN").unwrap_or_else(|_| "yt-dlp".into());
            let url = req_str(args, "url")?;
            let mode = args.get("mode").and_then(Json::as_str).unwrap_or("info");
            let cmd_args = match mode {
                "info" => vec![
                    "--dump-single-json".to_string(),
                    "--skip-download".to_string(),
                    url.to_string(),
                ],
                "subs" => vec![
                    "--list-subs".to_string(),
                    "--skip-download".to_string(),
                    url.to_string(),
                ],
                other => return Err(format!("unsupported mode '{other}': use 'info' or 'subs'")),
            };
            cli_result("yt-dlp", &bin, &cmd_args)
        }
        "download.aria2" => {
            let base = env::var("ARIA2_RPC_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:6800/jsonrpc".into());
            let method = req_str(args, "method")?;
            let params_raw = args
                .get("params_json")
                .and_then(Json::as_str)
                .unwrap_or("[]");
            let params =
                json::parse(params_raw).map_err(|e| format!("invalid params_json: {e}"))?;
            let payload = obj([
                ("jsonrpc", Json::String("2.0".into())),
                ("id", Json::String("joons-search".into())),
                ("method", Json::String(method.into())),
                ("params", params),
            ])
            .to_string();
            http_result(
                "aria2",
                &base,
                "POST",
                &[("Content-Type", "application/json")],
                Some(&payload),
                timeout,
            )
        }
        "download.gallery_dl" => {
            let bin = env::var("GALLERY_DL_BIN").unwrap_or_else(|_| "gallery-dl".into());
            let url = req_str(args, "url")?;
            let mode = args
                .get("mode")
                .and_then(Json::as_str)
                .unwrap_or("dump_json");
            let cmd_args = match mode {
                "dump_json" => vec!["--dump-json".to_string(), url.to_string()],
                "download" => vec![url.to_string()],
                other => {
                    return Err(format!(
                        "unsupported mode '{other}': use 'dump_json' or 'download'"
                    ));
                }
            };
            cli_result("gallery-dl", &bin, &cmd_args)
        }
        other => Err(format!("unknown tool: {other}")),
    }
}

fn route_tool(search: bool) -> Json {
    let (name, key, desc) = if search {
        (
            "search.web",
            "query",
            "Routed SearXNG search. Set target_region=china for Chinese sources. Each attempt reports unresponsive_engines. result_sources follows raw result order; publishedDate is the source publication date or null, not the market date. Never merges results.",
        )
    } else {
        (
            "fetch.extract",
            "url",
            "Preferred public article extractor. WeChat and Chinese domains go to Shanghai's checked direct worker first. Includes attempted hosts, exits, times and fallback reasons.",
        )
    };
    let mut schema = json!({
        "type":"object", "required":[key], "additionalProperties":false,
        "properties":{
            (key):{"type":"string","minLength":1},
            "target_region":{"type":"string","enum":["auto","china","global"]},
            "route":{"type":"string","enum":["auto","cn_shanghai","shanghai","seattle","frankfurt"]},
            "egress_require":{"type":"string","enum":["auto","cn_direct","global"]},
            "fallback":{"type":"string","enum":["allow","deny"]}
        }
    });
    if search {
        schema["properties"]["min_results"] = json!({"type":"integer","minimum":1});
    }
    tool_def(name, desc, schema)
}

fn china_domain(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    [
        "cn",
        "xn--fiqs8s",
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
        if q.trim().is_empty() {
            return Err("empty query".into());
        }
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
    let prefer_cn = region == "china" || (region == "auto" && china);
    let first = match route {
        "cn_shanghai" | "shanghai" => "shanghai",
        "frankfurt" => "frankfurt",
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
    let deny = args["fallback"] == "deny" || exit == "cn_direct";
    let mut hosts = vec![first];
    if !deny {
        for host in ["seattle", "frankfurt"] {
            if host != first {
                hosts.push(host);
            }
        }
    }
    let start = Instant::now();
    let mut attempts = Vec::new();
    let mut selected = Json::Null;
    let total = hosts.len();
    for (index, host) in hosts.into_iter().enumerate() {
        let remaining = 45_u64.saturating_sub(start.elapsed().as_secs());
        if remaining == 0 {
            break;
        }
        let begin = Instant::now();
        let engine = if search {
            "searxng"
        } else if index == 1 {
            "trafilatura"
        } else {
            "direct_extract"
        };
        let mut output = dispatch(host, engine, remaining.div_ceil((total - index) as u64));
        if output["engine"].is_null() {
            output["engine"] = json!(engine);
        }
        let ok = output["ok"] == true;
        let count = output["result_count"].as_u64().unwrap_or(0);
        let short = search && ok && count < minimum;
        let partial = short || output["partial"] == true;
        let code = if short {
            json!("INSUFFICIENT_RESULTS")
        } else if partial && ok {
            json!("PARTIAL")
        } else {
            output["error_code"].clone()
        };
        let complete = ok && !partial;
        let mut attempt = json!({
            "requested_host":host,"actual_host":output["actual_host"],"exit":output["exit"],
            "status":output["status"],"engine":output["engine"],"error_code":code,
            "result_count":output["result_count"],"body_status":output["body_status"],
            "worker_egress":output["worker_egress"],"detail":output["detail"],
            "elapsed_ms":begin.elapsed().as_millis(),"ok":ok,"partial":partial,
            "fallback":!attempts.is_empty(),"attempt":attempts.len()+1
        });
        if search {
            attempt["unresponsive_engines"] = output["unresponsive_engines"].clone();
        }
        attempts.push(attempt);
        if complete
            || selected["ok"] != true
            || (search && ok && count > 0 && selected["result_count"] == 0)
        {
            output["partial"] = json!(partial);
            selected = output;
        }
        if complete
            || matches!(
                code.as_str(),
                Some(
                    "LOGIN"
                        | "LOGIN_REQUIRED"
                        | "CAPTCHA"
                        | "PAYWALL"
                        | "BLOCKED_URL"
                        | "BUDGET_REST"
                )
            )
        {
            break;
        }
    }
    selected["requested_route"] = json!(route);
    selected["target_region"] = json!(if first == "shanghai" {
        "china"
    } else {
        "global"
    });
    selected["fallback_used"] = json!(attempts.len() > 1);
    selected["attempts"] = Json::Array(attempts);
    selected["elapsed_ms"] = json!(start.elapsed().as_millis());
    Ok(selected)
}

fn dispatch_route(host: &str, engine: &str, args: &Json, seconds: u64) -> Json {
    let search = engine == "searxng";
    let cn = host == "shanghai";
    let (key, alias) = match host {
        "shanghai" => ("JOONS_SHANGHAI_SSH", "aliyun-sh"),
        "seattle" => ("JOONS_SEATTLE_SSH", "contabo-us"),
        "frankfurt" => ("JOONS_FRANKFURT_SSH", "prepaid-fra"),
        _ => unreachable!(),
    };
    let mut report = json!({"engine":engine});
    let started = Instant::now();
    let mut command = "joons-check local --json && joons-check ip --json".to_owned();
    if engine == "trafilatura" {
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
        command.push_str(&format!(" && exec env JS_LOCAL=off {profile} node --max-old-space-size=200 /opt/joons-search/node/src/remote/node-stdio.mjs"));
    }
    let command = format!(
        "timeout {}s sh -c '{}'",
        seconds.max(1),
        command.replace('\'', "'\\''")
    );
    let mut cmd = if env::var("JOONS_SEARCH_LOCAL_HOST").as_deref() == Ok(host) {
        let mut c = Command::new("sh");
        c.args(["-c", &command]);
        c
    } else {
        let mut c = Command::new("ssh");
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
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut next = || -> Result<Json, &'static str> {
        let line = lines
            .next()
            .ok_or("NO_RESPONSE")?
            .map_err(|_| "TRANSPORT_ERROR")?;
        json::parse(&line).map_err(|_| "INVALID_RESPONSE")
    };
    let response = (|| -> Result<Json, &'static str> {
        let status = next()?;
        report["status"] = status["results"][0]["state"].clone();
        if report["status"] != "ok" {
            return Err("STATUS_UNAVAILABLE");
        }
        let ip = next().map_err(|_| "IP_CHECK_FAILED")?;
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
            let base = env::var(match host {
                "shanghai" => "SEARXNG_CN_URL",
                "seattle" => "SEARXNG_GLOBAL_SEATTLE_URL",
                _ => "SEARXNG_GLOBAL_FRANKFURT_URL",
            })
            .map_err(|_| "NOT_CONFIGURED")?;
            let out = call_searxng(&base, &format!("searxng:{host}"), args, remaining)
                .map_err(|_| "SEARCH_FAILED")?;
            if out.get("http_status").is_some() {
                report["actual_host"] = json!(host);
            }
            return Ok(out);
        }
        if engine == "trafilatura" {
            let request = json!({"url":args["url"],"timeoutMs":remaining*1000});
            writeln!(child.stdin.as_mut().unwrap(), "{request}").map_err(|_| "TRANSPORT_ERROR")?;
            drop(child.stdin.take());
            let out = next()?;
            report["actual_host"] = json!(host);
            return expect_body(out).map_err(|_| "EXTRACT_FAILED");
        }
        let ready = next()?;
        if ready["ready"] != true || ready["extract_options"] != 1 {
            return Err("REMOTE_EXTRACT_UNSUPPORTED");
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "CLOCK_ERROR")?;
        let id = format!("extract-{}-{}", std::process::id(), now.as_nanos());
        let request = json!({"id":id,"adapter":if cn {"cn_direct:direct_extract_once"} else {"direct_extract"},
            "remainingMs":remaining*1000,"args":{"urls":[args["url"]],"full":true}});
        writeln!(child.stdin.as_mut().unwrap(), "{request}").map_err(|_| "TRANSPORT_ERROR")?;
        let reply = next()?;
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
            "url":row["url"],"final_url":row["final_url"],"author":row["author"],
            "published_at":row["published_at"],"returned_chars":row["returned_chars"],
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
    let status = child.wait();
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
    let q = req_str(args, "q")?;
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
    let status = status
        .parse::<u16>()
        .ok()
        .filter(|s| (100..=599).contains(s));
    let ok = exit_code == Some(0)
        && status.is_some_and(|s| (200..300).contains(&s))
        && !body.trim().is_empty();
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
        let code = if exit_code != Some(0) {
            "CURL_FAILED"
        } else if status.is_none() {
            "INVALID_HTTP_STATUS"
        } else if !status.is_some_and(|s| (200..300).contains(&s)) {
            "UPSTREAM_HTTP_ERROR"
        } else {
            "EMPTY_RESPONSE"
        };
        set_field(&mut result, "error_code", Json::String(code.into()));
    }
    result
}

fn call_perq(args: &Json, timeout: u64, bin: &str) -> Result<Json, String> {
    let command = perq_args(args, timeout)?;
    let start = Instant::now();
    let mut process = Command::new(bin);
    process.args(command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x08000000);
    }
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

fn call_searxng(base: &str, label: &str, args: &Json, timeout: u64) -> Result<Json, String> {
    let query = req_str(args, "query")?;
    let mut qs = format!("q={}&format=json", json::url_encode(query));
    append_opt_param(&mut qs, "language", args.get("language"));
    append_opt_param(&mut qs, "categories", args.get("categories"));
    append_opt_param(&mut qs, "engines", args.get("engines"));
    append_opt_param(&mut qs, "time_range", args.get("time_range"));
    append_opt_raw(&mut qs, "pageno", args.get("pageno"));
    let url = format!("{}/search?{qs}", base.trim_end_matches('/'));
    Ok(annotate_searxng(http_result(
        label,
        &url,
        "GET",
        &[("Accept", "application/json")],
        None,
        timeout,
    )?))
}

/// Thin status labeling only: raw_body stays verbatim. A 200 with failed
/// engines is `partial:true`; zero results plus failed engines is not a
/// true empty result, so it is ok:false. Results plus failed engines stays
/// ok:true with partial:true.
fn annotate_searxng(mut payload: Json) -> Json {
    if payload.get("ok") != Some(&Json::Bool(true)) {
        return payload;
    }
    let body = payload
        .get("raw_body")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let Ok(parsed) = json::parse(&body) else {
        mark_empty(&mut payload, "raw_body", "EMPTY_RESPONSE");
        return payload;
    };
    let results = parsed["results"].as_array().map_or(&[][..], Vec::as_slice);
    let result_count = results.len();
    let sources = results
        .iter()
        .map(|row| json!({"engine":row["engine"],"publishedDate":row["publishedDate"]}))
        .collect();
    set_field(&mut payload, "result_sources", Json::Array(sources));
    let unresponsive = parsed
        .get("unresponsive_engines")
        .cloned()
        .unwrap_or(Json::Array(vec![]));
    let partial = matches!(&unresponsive, Json::Array(items) if !items.is_empty());
    set_field(&mut payload, "result_count", Json::from(result_count));
    set_field(&mut payload, "unresponsive_engines", unresponsive);
    set_field(&mut payload, "partial", Json::Bool(partial));
    if partial && result_count == 0 {
        set_field(&mut payload, "ok", Json::Bool(false));
        set_field(
            &mut payload,
            "error_code",
            Json::String("SEARXNG_ENGINES_UNRESPONSIVE".into()),
        );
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
    "captcha",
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
    if body.trim() == "生意社 - 大宗商品数据商，大宗商品价格行情"
        || (body.chars().count() <= 4000
            && ACCESS_MARKERS
                .iter()
                .any(|m| body.contains(&m.to_lowercase())))
    {
        set_field(payload, "ok", Json::Bool(false));
        set_field(payload, "access_restricted", Json::Bool(true));
        set_field(
            payload,
            "error_code",
            Json::String("ACCESS_RESTRICTED".into()),
        );
    }
}

fn expect_body(mut payload: Json) -> Result<Json, String> {
    mark_empty(&mut payload, "raw_body", "EMPTY_RESPONSE");
    mark_access_restricted(&mut payload, "raw_body");
    Ok(payload)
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
                ("raw_body", Json::String(resp.body)),
            ]);
            if !ok {
                set_field(
                    &mut payload,
                    "error_code",
                    Json::String("UPSTREAM_HTTP_ERROR".into()),
                );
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

fn cli_result(upstream: &str, bin: &str, args: &[String]) -> Result<Json, String> {
    let start = Instant::now();
    match Command::new(bin).args(args).output() {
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
        Err(err) => Ok(obj([
            ("upstream", Json::String(upstream.into())),
            ("binary", Json::String(bin.into())),
            ("ok", Json::Bool(false)),
            ("error", Json::String(err.to_string())),
        ])),
    }
}

fn req_str<'a>(args: &'a Json, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing required non-empty string argument '{key}'"))
}

fn append_opt_param(qs: &mut String, key: &str, val: Option<&Json>) {
    if let Some(s) = val.and_then(Json::as_str)
        && !s.is_empty()
    {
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

fn tool_def(name: &str, description: &str, input_schema: Json) -> Json {
    // Write/control tools keep approval; read tools are declared honestly.
    let read_only = !matches!(
        name,
        "fetch.firecrawl"
            | "fetch.crawl4ai"
            | "cn.wechat"
            | "watch.changedetection"
            | "archive.archivebox"
            | "download.aria2"
            | "download.gallery_dl"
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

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
            "fetch.firecrawl",
            "fetch.crawl4ai",
            "cn.wechat",
            "watch.changedetection",
            "archive.archivebox",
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
        assert!(call_tool("search.perq", &obj([])).is_err());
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
    fn perq_preserves_body_and_reports_failures() {
        let success = perq_response(Some(0), "{\"results\":[]}\n200", "", 1);
        assert_eq!(success.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(
            success.get("raw_body").and_then(Json::as_str),
            Some("{\"results\":[]}")
        );
        for (exit, output, code) in [
            (Some(0), "unavailable\n503", "UPSTREAM_HTTP_ERROR"),
            (Some(0), "\n200", "EMPTY_RESPONSE"),
            (Some(0), "body\nbad", "INVALID_HTTP_STATUS"),
            (Some(28), "\n000", "CURL_FAILED"),
        ] {
            let result = perq_response(exit, output, "failure", 1);
            assert_eq!(result.get("ok"), Some(&Json::Bool(false)));
            assert_eq!(result.get("error_code").and_then(Json::as_str), Some(code));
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
        let cases: [(&str, Json, &str, &str); 5] = [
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
            json!([{"engine":"bing","publishedDate":"2026-12-18"},{"engine":"wiki","publishedDate":null}])
        );
        assert_eq!(
            out["attempts"][0]["unresponsive_engines"],
            json!([["google", "access denied"]])
        );
        assert_eq!(out["attempts"][1]["unresponsive_engines"], json!([]));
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
}
