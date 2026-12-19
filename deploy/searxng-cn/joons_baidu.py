"""Baidu general web results for SearXNG. No account or API credentials."""
from urllib.parse import urlencode, urlsplit

from searx.exceptions import SearxEngineAPIException, SearxEngineCaptchaException

about = {"website": "https://www.baidu.com/", "use_official_api": False,
         "require_api_key": False, "results": "HTML"}
categories = ["general"]
paging = True
language = "zh"


def request(query, params):
    args = {"wd": query, "rn": 10}
    if params["pageno"] > 1:
        args["pn"] = 10 * (params["pageno"] - 1)
    params["url"] = "https://www.baidu.com/s?" + urlencode(args)
    params["headers"]["Accept-Language"] = "zh-CN,zh;q=0.9"
    params["allow_redirects"] = False
    return params


def response(resp):
    location = resp.headers.get("Location", "").lower()
    if "wappass.baidu.com" in location or "captcha" in location:
        raise SearxEngineCaptchaException()
    if not resp.text.strip():
        raise SearxEngineAPIException("Empty Baidu response")
    doc = resp.html()
    title = doc.xpath("string(//title)")
    if any(x in title for x in ("\u767e\u5ea6\u5b89\u5168\u9a8c\u8bc1", "\u5b89\u5168\u9a8c\u8bc1\u7801")):
        raise SearxEngineCaptchaException()
    results = []
    seen = set()
    for box in doc.xpath('//*[@id="content_left"]//*[contains(concat(" ",normalize-space(@class)," ")," c-container ")]'):
        if "EC_result" in box.get("class", "").split():
            continue
        links = box.xpath(".//h3//a[@href]")
        if not links:
            continue
        name = " ".join(links[0].text_content().split())
        for url in (box.get("mu", ""), links[0].get("href", "")):
            try:
                parts = urlsplit(url)
                if (parts.scheme in ("http", "https") and parts.hostname
                        and parts.hostname != "nourl.ubs.baidu.com" and "recommend_list" not in url):
                    break
            except ValueError:
                continue
        else:
            continue
        if name and url not in seen:
            seen.add(url)
            excerpt = box.xpath('.//*[contains(@class,"abstract") or contains(@class,"content-right")]')
            body = " ".join((excerpt or [box])[0].text_content().split())
            results.append({"title": name, "url": url, "content": body.removeprefix(name).strip()[:500]})
    if not results and not doc.xpath('//*[@id="content_left"]//*[contains(@class,"nors")]'):
        raise SearxEngineAPIException("Unrecognized Baidu general results")
    return results
