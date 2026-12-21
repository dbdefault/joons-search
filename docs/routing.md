# JOONS Search routing guide (read this, then act)

For a public article call `fetch.extract` with `{"url":"https://mp.weixin.qq.com/s/..."}`.
The parsed hostname, not the path or query, selects Shanghai first for WeChat,
Chinese portals, news sites and .cn domains. Other URLs start in Seattle.
Use `search.web` with `query` and `target_region:"china"` for Chinese searches;
URLs and `site:` domains in the query can select China automatically.
The AI chooses the region for ambiguous queries and assesses relevance.

Both routed tools verify JOONS Check status and IP before dispatch.
`route`: `auto`, `cn_shanghai` (or `shanghai`), `seattle`, `frankfurt`.
`fallback:"deny"` pins the first route. `egress_require:"cn_direct"` requires
Shanghai's direct-extraction proof; it never falls back to a relay or foreign
exit. SearXNG cannot certify direct extraction. `egress_require:"global"`
excludes China. Never loosen a user-specified constraint on retry.
Eligible failures, empty or partial output and fewer than `min_results`
(default 1) trigger the next distinct location, up to Shanghai → Seattle →
Frankfurt. The first extraction uses the direct worker; the second uses
Trafilatura on HTML fetched by the next host's public-only HTTP client.
If a third location is eligible it uses its own direct worker. Each attempt
receives a share of the remaining 45 seconds. Stop on an explicit CAPTCHA, login requirement, paywall or budget
restriction. Keep the first usable partial result if later attempts fail.
Inspect `attempts`, `actual_host`, `exit`, `engine`, `elapsed_ms`, `partial`
and `fallback_used`. A failed IP probe is not proof that a host is down.
Named upstream tools remain single-shot and never silently change engines.

## 1. Before the first search/fetch in a task: check the exits

For named engines call `check.status` and `check.ip` with `{"scope":"fleet"}`. Remember the result for
about 60 seconds of conversation; do not re-check before every call.
Re-check only after a failure, a long pause, or a network change.

Read each host row as: physical host != internet exit. Route by the
measured exit (`zone`, `country_code`), never by where the box sits.
Example: Seattle hardware can exit in GB; a PC in China can exit in US
through a VPN. `state:"timeout"` or `"error"` means that host is not a
candidate now; it does not block the others. Do not wait for a slow
host when a usable candidate already answered.

Known execution points (engines actually installed there):

| Host | Exit to verify with check.ip | Engines |
|---|---|---|
| shanghai | china (CN) | `fetch.extract` direct:wechat / direct, `search.searxng_cn` |
| seattle | global (measured country) | `fetch.extract`, `search.searxng_global` region=seattle, `search.openserp`, named fetch engines |
| frankfurt | global (measured country) | `fetch.extract`, `search.searxng_global` region=frankfurt |
| brain / dskt / soul / laptop | measured zone only | no search engine installed; status/IP reference only |

If fleet probes fail, use individual host checks and report missing
evidence. Never infer the exit from the server name.

## 2. Decide china vs global from the request

China: Baidu/Sogou/Quark/360, WeChat, Chinese news, Chinese company
sites, `.cn` domains, mp.weixin.qq.com, zhihu/bilibili/weibo/qq/taobao/
jd.com, or a Chinese-language query about China.
Global: Google/Bing/GitHub, overseas news/sites, Korean or English
queries not about Chinese domestic sources.
These are examples of source coverage, not mandatory routes.

## 3. Keyword search capabilities (unordered)

`search.perq` covers public AI credits and offers,
for example `{"q":"GPU","limit":1}`. It only searches Perq offers; it
does not expose Perq pack, trend, change, signup or claim operations.
Queries are sent to Perq, so do not include credentials or personal data.

- `search.openserp`: browser-backed, engine-specific results and upstream
  ranks, including Google, Bing and Baidu. No prior SearXNG call needed.
- `search.one_search`: local Chromium-based engine queries when installed.
- `search.searxng_cn`: aggregated results from Shanghai, including Chinese
  domestic engines; accepts an explicit engine selection.
- `search.searxng_global`: aggregated international results from the
  selected Seattle or Frankfurt instance, with optional engine selection.

The calling AI decides how to phrase queries, whether independent sources
are needed and when to stop. Assess relevance, freshness and reliability;
filter duplicates and cross-check claims for the final answer. Preserve
source attribution. Do not treat a failed or partial engine response as
proof that no results exist. HTTP 200 is not a judgment of quality.

## 4. Known URL capabilities (unordered)

- `fetch.firecrawl`: scrape or crawl a URL, including dynamic pages.
- `fetch.crawl4ai`: extract web content with a headless browser.
- `fetch.jina`: convert a page to Markdown, including JS-rendered content.
- `fetch.scrapling`: fetch a page in the selected supported mode.
- `fetch.trafilatura`: extract article text from static HTML without JS.
- `cn.wechat`: WeChat Official Account articles and feeds if configured.

For a known URL, no keyword search is required. Judge the body as well
as the status code. Consider another suitable source or tool for:
- `ok:false` or any `error_code` (EMPTY_RESPONSE, EMPTY_OUTPUT,
  ACCESS_RESTRICTED, CONNECTION_FAILED, UPSTREAM_HTTP_ERROR, ...)
- body is empty or only a few lines that are not the article
- body is an access page: 环境异常, 当前环境异常，完成验证后即可继续访问。,
  去验证, captcha, "verify you are human", login required, 403/429 text
An access page is never the article. Do not bypass login, captcha, or
paywalls; re-route to another extractor/host, and if all fail, report
access-restricted honestly.

## 5. Limits

- At most 3 routes per request unless the user asks for more.
- Never repeat the same host+engine combination that just failed.
- Keep the whole search/fetch under about 45 seconds.
- An advertised tool may not be configured. Treat NOT_CONFIGURED and
  CONNECTION_FAILED as execution status, not as empty search results.

## 6. Report the route

End with one line: host, measured exit country/zone, engine, ok or
error_code, elapsed_ms, and any re-route you made. Example:
`route: seattle exit GB/global, fetch.firecrawl, ok, 12665ms (trafilatura ACCESS_RESTRICTED first)`.
