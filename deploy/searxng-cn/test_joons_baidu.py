"""Run with the SearXNG Python environment. No network requests."""
import unittest
from types import SimpleNamespace
from lxml.html import fromstring
from searx.exceptions import SearxEngineCaptchaException, SearxEngineAPIException
from searx.engines import joons_baidu as engine


def page(body, redirect=""):
    return SimpleNamespace(text=body, headers={"Location": redirect},
                           html=lambda: fromstring(body))


class GeneralSearch(unittest.TestCase):
    def test_web_only(self):
        from urllib.parse import parse_qs, urlsplit
        req = engine.request("a & b", {"pageno": 2, "headers": {}})
        url = urlsplit(req["url"])
        self.assertEqual((url.hostname, url.path), ("www.baidu.com", "/s"))
        self.assertEqual(parse_qs(url.query), {"wd": ["a & b"], "rn": ["10"], "pn": ["10"]})
        self.assertFalse(req["allow_redirects"])

    def test_links(self):
        card = '<div class="c-container" mu="https://example.org/"><h3><a href="https://www.baidu.com/link">Test</a></h3></div>'
        ad = card.replace("c-container", "c-container EC_result").replace("example.org", "ads.example.org")
        html = '<div id="content_left">' + ad + card * 2 + '</div>'
        self.assertEqual([r["url"] for r in engine.response(page(html))], ["https://example.org/"])

    def test_challenge(self):
        for p in (page("", "https://wappass.baidu.com/static/captcha"),
                  page("<title>\u5b89\u5168\u9a8c\u8bc1\u7801</title>")):
            with self.assertRaises(SearxEngineCaptchaException):
                engine.response(p)

    def test_unknown_page(self):
        with self.assertRaises(SearxEngineAPIException):
            engine.response(page("<html>unknown</html>"))


if __name__ == "__main__":
    unittest.main()
