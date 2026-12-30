"""No token or network. Check the production stdio contract and the fail-closed boundary."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

CREDITS, START, RESULT = "search.apify_credits", "search.apify", "search.apify_result"
job = {"source": "instagram_hashtag", "query": "polymer", "request_id": "contract-001", "limit": 1}
cases = [(CREDITS, {}), (START, job), (RESULT, {"request_id": "contract-001"}),
         (START, {**job, "actor": "other"}), (START, {**job, "limit": 0}),
         (START, {**job, "maxTotalChargeUsd": 1}), (START, {**job, "query": "a\nb"}),
         (CREDITS, {"token": "forbidden"}), (RESULT, {"run_id": "other"}),
         (START, {**job, "source": "google", "query": "a\nb"}),
         (START, {**job, "source": "google", "query": "https://example.org"}),
         (START, {**job, "source": "google", "limit": 2})]
calls = [{"jsonrpc": "2.0", "method": "tools/list", "id": 0}] + [
    {"jsonrpc": "2.0", "method": "tools/call", "id": i, "params": {"name": name, "arguments": args}}
    for i, (name, args) in enumerate(cases, 1)]
with tempfile.TemporaryDirectory() as home:
    def run(host):
        env = {"HOME": home, "JOONS_SEARCH_LOCAL_HOST": host, "PATH": os.defpath}
        result = subprocess.run([sys.argv[1], "serve"], capture_output=True, check=True, timeout=8,
                                input="".join(json.dumps(r) + "\n" for r in calls), text=True, env=env)
        assert not result.stderr and "forbidden" not in result.stdout
        rows = {r["id"]: r for r in map(json.loads, result.stdout.splitlines())}
        assert len(rows) == len(calls)
        tools = {t["name"]: t for t in rows[0]["result"]["tools"]}
        assert {CREDITS, START, RESULT} <= tools.keys(), "missing Apify MCP tools"
        for name in (CREDITS, START, RESULT):
            assert tools[name]["annotations"]["readOnlyHint"] == (name != START)
            assert tools[name]["inputSchema"]["additionalProperties"] is False
        for i, (tool, _) in enumerate(cases, 1):
            if i > 3:
                assert rows[i]["error"]["code"] == -32602, i
                continue
            r = rows[i]["result"]
            d = r["structuredContent"]
            assert r["isError"] and not d["ok"] and d["tool"] == tool
            assert d["blocked"] and d["monthly_cap_usd"] == 4.5
            assert d["actor_submitted"] is False and d["paid_fallback"] is False
            assert d.get("remaining_credits_usd") is None
            yield d["error_code"]

    # Only Linux can enter the Seattle credential path. An environment
    # variable cannot enable Actor execution on a Windows or macOS client.
    missing = "NOT_CONFIGURED" if sys.platform.startswith("linux") else "SEATTLE_ONLY"
    assert list(run("seattle")) == [missing] * 3
    assert list(run("tokyo")) == ["SEATTLE_ONLY"] * 3
    if sys.platform.startswith("linux"):
        d = Path(home, ".config/joons-search")
        d.mkdir(mode=0o700, parents=True)
        f = d / "apify.key"
        f.write_text("invalid")
        f.chmod(0o644)
        assert list(run("seattle")) == ["CREDENTIAL_INVALID"] * 3
        f.unlink()
        f.symlink_to(d / "absent")
        assert list(run("seattle")) == ["CREDENTIAL_INVALID"] * 3
print("Apify stdio policy passed")
