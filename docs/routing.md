# JOONS Search routing guide (read this, then act)

Code does not auto-switch. You, the AI, choose the tool, judge the
result, and re-route on failure. This guide is the procedure. It works
the same from Muse, ChatGPT, Gemini, a phone, or a weak local model.

## 1. Before the first search/fetch in a task: check the exits

Call `check.ip` with `{"scope":"fleet"}` once. Remember the result for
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
| shanghai | china (CN) | `search.searxng_cn` |
| seattle | global (measured country) | `search.searxng_global` region=seattle, `search.openserp`, all `fetch.*` |
| frankfurt | global (DE) | `search.searxng_global` region=frankfurt |
| brain / dskt / soul / laptop | measured zone only | no search engine installed; status/IP reference only |

If check.ip fleet fails entirely, still search with the defaults below
and say the check failed. Never stop just because check failed.

## 2. Decide china vs global from the request

China: Baidu/Sogou/Quark/360, WeChat, Chinese news, Chinese company
sites, `.cn` domains, mp.weixin.qq.com, zhihu/bilibili/weibo/qq/taobao/
jd.com, or a Chinese-language query about China.
Global: Google/Bing/GitHub, overseas news/sites, Korean or English
queries not about Chinese domestic sources.
If the user named a host, engine, or zone, obey it first. Only move to
another host after a failure, and say that you moved.

## 3. Search order

For public AI credit and offer discovery, choose `search.perq` explicitly,
for example `{"q":"GPU","limit":1}`. It only searches Perq offers; it
does not expose Perq pack, trend, change, signup or claim operations.
Queries are sent to Perq, so do not include credentials or personal data.

China query:
1. `search.searxng_cn`
2. `search.openserp` engine=baidu
3. `search.searxng_global` region=frankfurt, then region=seattle
4. `search.openserp` engine=mega

Global query:
1. `search.searxng_global` on the healthier/faster of seattle/frankfurt
   (check.ip elapsed_ms and state; default seattle)
2. the other global region
3. `search.openserp` engine=google, then engine=bing
4. `search.searxng_cn` only if the topic may be China-indexed

Judge every reply, not just HTTP 200:
- `ok:false`, `error_code` NOT_CONFIGURED / CONNECTION_FAILED /
  UPSTREAM_HTTP_ERROR / SEARXNG_ENGINES_UNRESPONSIVE: re-route.
- `result_count:0`: re-route. Zero on every route is a real zero;
  report it as zero, do not invent results.
- `partial:true` with few results (under about 3) or results that do
  not answer the query: try the next route and keep the better raw
  reply. Do not merge or re-rank result lists yourself.
- Results that answer the query: stop. Do not call every engine.

## 4. Fetch / extract order

WeChat (mp.weixin.qq.com) and other China pages:
1. `fetch.firecrawl`
2. `fetch.jina`
3. `fetch.crawl4ai`
4. `fetch.trafilatura`

Ordinary global pages:
1. `fetch.trafilatura` (fast)
2. `fetch.jina`
3. `fetch.firecrawl`
4. `fetch.crawl4ai`
5. `fetch.scrapling` only when the others are blocked

Judge the body, not the status code. Re-route when any of these hold:
- `ok:false` or any `error_code` (EMPTY_RESPONSE, EMPTY_OUTPUT,
  ACCESS_RESTRICTED, CONNECTION_FAILED, UPSTREAM_HTTP_ERROR, ...)
- body is empty or only a few lines that are not the article
- body is an access page: 环境异常, 当前环境异常，完成验证后即可继续访问。,
  去验证, captcha, "verify you are human", login required, 403/429 text
An access page is never the article. Do not bypass login, captcha, or
paywalls; re-route to another extractor/host, and if all fail, report
access-restricted honestly.

Measured 2026-12-19 on a WeChat article from Seattle: trafilatura and
crawl4ai returned the 环境异常 page (now classified ACCESS_RESTRICTED),
firecrawl and jina returned the real article. That is why firecrawl
and jina come first for WeChat.

## 5. Limits

- At most 3 routes per request unless the user asks for more.
- Never repeat the same host+engine combination that just failed.
- Keep the whole search/fetch under about 45 seconds; prefer the fast
  extractor first on global pages.
- `cn.wechat` needs WECHAT_API_URL configured on the China node; if it
  returns NOT_CONFIGURED or CONNECTION_FAILED, use the fetch order above
  instead of retrying it.

## 6. Report the route

End with one line: host, measured exit country/zone, engine, ok or
error_code, elapsed_ms, and any re-route you made. Example:
`route: seattle exit GB/global, fetch.firecrawl, ok, 12665ms (trafilatura ACCESS_RESTRICTED first)`.
