"""Offline SSH argument regression. Pass a trusted joons-search binary on Unix."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    ssh = Path(tmp, "ssh")
    ssh.write_text('#!/bin/sh\nfor arg do :; done\nprintf "%s" "$arg" > "$RECORD"\nexit 126\n')
    ssh.chmod(0o700)
    record = Path(tmp, "command")

    def command(name, **args):
        record.unlink(missing_ok=True)
        req = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": name, "arguments": dict(args, fallback="deny")}}
        env = {"PATH": tmp, "HOME": tmp, "RECORD": str(record), "JOONS_SEARCH_TIMEOUT_SECS": "30",
               "SEARXNG_CN_URL": "http://127.0.0.1:1"}
        out = subprocess.check_output([binary, "serve"], input=json.dumps(req) + "\n",
                                      text=True, env=env, timeout=5)
        result = json.loads(out)["result"]["structuredContent"]
        assert len(result["attempts"]) == 1
        assert result["attempts"][0]["error_code"] == "COMMAND_NOT_EXECUTABLE"
        return record.read_text()

    probe = "joons-check local --json && joons-check ip --json"
    url = "https://example.org/article?test=1"
    assert command("search.web", query="test", target_region="china",
                   route="cn_shanghai") == f"timeout 30s sh -c '{probe}'"
    assert " node --import=data:text/javascript," in command("fetch.extract", url=url, route="seattle")
    direct = command("fetch.extract", url=url, route="cn_shanghai", egress_require="cn_direct")
    assert direct == (
        f"timeout 30s sh -c '{probe} && exec env JS_LOCAL=off JS_EGRESS_ID=cn_shanghai "
        "node --max-old-space-size=200 /opt/joons-search/releases/j3-wechat-261221/src/remote/node-stdio.mjs'"
    ), "Shanghai requires the fixed direct worker command without an inline preload"
