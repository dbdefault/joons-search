"""Opt-in live test. Pass a trusted executable and a public WeChat photo URL."""
import json
import subprocess
import sys
from urllib.parse import urlsplit

binary, url = sys.argv[1:]
assert urlsplit(url).hostname == "mp.weixin.qq.com"
req = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
    "name": "fetch.extract", "arguments": {
        "url": url, "target_region": "china", "fallback": "deny"}}}
with subprocess.Popen([binary, "serve"], stdin=subprocess.PIPE,
                      stdout=subprocess.PIPE, text=True) as proc:
    out, _ = proc.communicate(json.dumps(req) + "\n", timeout=60)
    assert proc.returncode == 0
r = json.loads(out)["result"]
v = r["structuredContent"]
if r["isError"]: print(v.get("error_code"), [(a.get("error_code"), a.get("exit_code")) for a in v.get("attempts", [])])
assert not r["isError"] and v["ok"] and v["raw_body"]
assert json.loads(r["content"][0]["text"]) == v
c = v["coverage"]
assert c["scope"] == "photo_caption" and c["image_text_verified"] is False
assert c["text_codepoints"] == len(v["raw_body"])
assert c["text_utf8_bytes"] == len(v["raw_body"].encode())
assert c["text_utf16_units"] == len(v["raw_body"].encode("utf-16-le")) // 2
assert c["html_utf16_units"] == v["extraction"]["article_chars"]
print(v["actual_host"], v["elapsed_ms"], c)
