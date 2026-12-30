"""Exercise real MCP stdout and loopback HTTP with a stub for host checks."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Thread
from urllib.parse import parse_qs, urlsplit

binary = Path(sys.argv[1]).resolve(strict=True)
calls = []
query = '2027 "extrusion coating" TAPPI 한글'
raw = json.dumps({
    "results": [
        {"title": "GitHub - org/app: 2027 Extrusion coating TAPPI 한글",
         "url": "https://github.com/other/project", "engine": "bing"},
        {"title": "2027 coating TAPPI extrusion 한글",
         "url": "https://example.invalid/event", "engine": "bing"},
        {"title": "GitHub - org/app: 2027 Extrusion coating",
         "url": "https://github.com/ORG/app", "engine": "google",
         "engines": ["bing", "google", "google"]}],
    "unresponsive_engines": [["google", "Suspended: access denied"],
                              ["duckduckgo", "429 Too many requests"]]
}, ensure_ascii=False, indent=2)


class LocalSearch(BaseHTTPRequestHandler):
    def do_GET(self):
        url = urlsplit(self.path)
        calls.append((url.path, parse_qs(url.query)))
        body = raw.encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


with tempfile.TemporaryDirectory() as tmp, HTTPServer(("127.0.0.1", 0), LocalSearch) as server:
    ssh = Path(tmp, "ssh")
    ssh.write_text("""#!/bin/sh
printf '%s\\n' '{"results":[{"state":"ok"}]}' '{"results":[{"state":"ok","public_ip":"192.0.2.1","country_code":"US","zone":"global"}]}'
""")
    ssh.chmod(0o700)
    local = "http://127.0.0.1:" + str(server.server_port)
    env = {"PATH": tmp, "HOME": tmp, "TMPDIR": tmp, "JOONS_SEARCH_TIMEOUT_SECS": "5",
           "SEARXNG_CN_URL": local, "SEARXNG_GLOBAL_SEATTLE_URL": local,
           "SEARXNG_GLOBAL_FRANKFURT_URL": local}
    thread = Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        for i, (tool, extra) in enumerate([
            ("search.searxng_global", {"include_raw": True}),
            ("search.searxng_global", {"region": "frankfurt", "include_raw": True}),
            ("search.searxng_cn", {"include_raw": True}),
            ("search.web", {"target_region": "global", "fallback": "deny", "include_raw": True}),
        ], 1):
            if tool != "search.web":
                extra["engines"] = "bing,google"
            request = dict(jsonrpc="2.0", method="tools/call", id=i,
                           params=dict(name=tool, arguments=dict(query=query, **extra)))
            wire = subprocess.check_output([binary, "serve"], env=env, cwd=tmp, timeout=12,
                                           text=True, input=json.dumps(request) + "\n")
            msg = json.loads(wire)
            assert msg["id"] == i and "result" in msg, (i, msg.get("error", {}).get("code"))
            result = msg["result"]
            page = json.loads(result["content"][0]["text"])
            assert not result.get("isError") and page["ok"] and page["partial"]
            assert page["raw_body"] == raw
            assert page["source_checks"] == {"github_compared": 2, "github_title_conflicts": [0]}
            stats = {v["engine"]: v for v in page["engine_status"]["engines"]}
            assert stats["google"]["result_count"] == 1 and stats["google"]["suspended"]
            assert stats["bing"]["result_count"] == 3
            assert stats["duckduckgo"]["errors"] == ["RATE_LIMITED"]
            assert len(calls) == i
            expected = {"q": [query], "format": ["json"]}
            if tool != "search.web":
                expected["engines"] = ["bing,google"]
            assert calls[-1] == ("/search", expected)
            if tool == "search.web":
                assert len(page["attempts"]) == 1 and not page["fallback_used"]
                top = page["lexical_match"]["top_matches"]
                assert [r["index"] for r in top] == [2, 1]
                assert page["lexical_match"]["matching_count"] == 3
    finally:
        server.shutdown()
        thread.join(timeout=5)
    print(f"Verified {len(calls)} calls, exact queries, untouched payloads and per-engine status")
