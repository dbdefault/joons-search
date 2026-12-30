"""End-to-end route deadlines with a local SSH stand-in. No network or account required."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic

binary = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    ssh = Path(tmp, "ssh")
    ssh.write_text("""#!/bin/sh
echo invoked >> "$RECORD"
case "$CASE" in
    disconnected) exit 255 ;;
    no_output) exec /bin/sleep 7 ;;
    closed) exec >/dev/null; exec /bin/sleep 7 ;;
    forbidden) exit 126 ;;
esac
printf '%s\\n' '{"results":[{"state":"ok"}]}'
case "$CASE" in
    no_ip) exec /bin/sleep 7 ;;
    bad_ip) echo bad; exit 0 ;;
esac
printf '%s\\n' '{"results":[{"state":"ok","public_ip":"192.0.2.1","country_code":"US","zone":"global"}]}'
if [ "$CASE" = blocked_stdin ]; then
    echo '{"ready":true,"extract_options":1}'
    exec /bin/sleep 7
fi
if [ "$CASE" = valid_reply ]; then
    echo '{"ready":true,"extract_options":1}'
    IFS= read -r line
    echo '{"joons_transport":"FETCHING"}'
    exec /bin/sleep 7
fi
""", encoding="utf-8")
    ssh.chmod(0o700)
    record = Path(tmp, "invocations")

    def run(case, *, route="seattle", expect, stage=None, extract=False, configured=True):
        record.unlink(missing_ok=True)
        args = dict(route=route, fallback="deny")
        if extract:
            args["url"] = "https://example.org/fixture"
            if case == "blocked_stdin":
                args["url"] += "a" * 262144
        else:
            args["query"] = "polyethylene"
        req = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "fetch.extract" if extract else "search.web", "arguments": args}}
        env = {"PATH": tmp, "HOME": tmp, "CASE": case, "RECORD": str(record),
               "JOONS_SEARCH_TIMEOUT_SECS": "1"}
        if configured:
            env["SEARXNG_GLOBAL_SEATTLE_URL"] = "http://127.0.0.1:1"
        start = monotonic()
        output = subprocess.check_output([binary, "serve"], input=json.dumps(req) + "\n",
                                         env=env, text=True, timeout=4)
        result = json.loads(output)["result"]
        assert result["isError"], case
        data = result["structuredContent"]
        assert not data["ok"] and len(data["attempts"]) == 1, case
        attempt = data["attempts"][0]
        assert attempt["error_code"] == expect, (case, attempt)
        if stage is not None:
            assert attempt["transport_stage"] == stage, (case, attempt)
        if configured:
            assert record.read_text().splitlines() == ["invoked"]
        else:
            assert not record.exists()
            assert "SEARXNG_" in attempt["detail"]
        assert monotonic() - start < 3, case

    for route in ("seattle", "frankfurt", "cn_shanghai"):
        run("forbidden", route=route, expect="NOT_CONFIGURED", stage="CONFIGURATION", configured=False)
    run("disconnected", expect="SSH_FAILED")
    run("forbidden", expect="COMMAND_NOT_EXECUTABLE")
    run("bad_ip", expect="IP_CHECK_FAILED")
    run("no_output", expect="TIMEOUT", stage="REMOTE_STATUS")
    run("closed", expect="TIMEOUT", stage="REMOTE_STATUS")
    run("no_ip", expect="TIMEOUT", stage="EGRESS_CHECK")
    run("valid_reply", expect="TIMEOUT", stage="FETCHING", extract=True)
    run("blocked_stdin", expect="TIMEOUT", stage="REQUEST_WRITE", extract=True)
