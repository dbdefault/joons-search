"""Offline stdio regression for opted-in local article extraction on a workstation."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve(strict=True)
real_node = shutil.which("node")
assert os.name == "posix" and real_node
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    cfg = root / ".config/joons-search/local.json"
    cfg.parent.mkdir(parents=True)
    audit = root / "dispatch"
    node = root / "fixture node"
    trafi = root / "fixture extractor"
    url = "https://example.org/story"
    env = {"PATH": tmp, "HOME": tmp, "TRAFILATURA_BIN": str(trafi),
           "JOONS_SEARCH_TIMEOUT_SECS": "3", "S2_API_KEY": "fixture-do-not-pass"}

    def put(path, code):
        path.write_text("#!" + sys.executable + "\n" + code)
        path.chmod(0o700)

    def config(**extra):
        cfg.write_text(json.dumps({"node": str(node), "playwright": tmp, **extra}))

    def run(name="fetch.extract", **args):
        audit.unlink(missing_ok=True)
        req = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": name, "arguments": {"url": url, **args}}}
        out = subprocess.run([binary, "serve"], cwd=tmp, input=json.dumps(req) + "\n", env=env,
                             text=True, capture_output=True, check=True, timeout=7)
        assert "fixture-do-not-pass" not in out.stdout + out.stderr
        response = json.loads(out.stdout)
        if "error" in response:
            assert response["error"]["code"] == -32602
            assert not audit.exists()
            return {}, True, []
        result = response["result"]
        return result.get("structuredContent", {}), result.get("isError", False), (
            audit.read_text().splitlines() if audit.exists() else [])

    put(root / "ssh", """import sys
with open("dispatch","a") as log: print("ssh",file=log)
sys.exit(255)
""")
    put(node, """import os,sys,json
assert 'S2_API_KEY' not in os.environ and 'example.org/story' not in repr(sys.argv)
assert json.loads(sys.stdin.read())['url'].startswith('https://example.org/')
with open('dispatch','a') as log: print('page',file=log)
print(json.dumps({'ok':True,'status':200,'html':'<html>fixture article</html>'}))
""")
    put(trafi, """import sys,os
assert 'S2_API_KEY' not in os.environ and sys.argv[1:] == ['--markdown']
assert sys.stdin.read() == '<html>fixture article</html>'
with open('dispatch','a') as log: print('extract',file=log)
print('Fixture article in markdown')
""")
    config(local_extract=True)
    result, error, calls = run()
    assert calls == ["page", "extract"], ("unexpected workstation dispatch", calls)
    assert result["ok"] and not error and result["raw_body"].strip() == "Fixture article in markdown"
    assert result["actual_host"] == "local" and result["engine"] == "trafilatura"
    assert result["exit"] is None and not result["fallback_used"]
    assert len(result["attempts"]) == 1 and result["attempts"][0]["requested_host"] == "local"
    assert tmp not in json.dumps(result)
    for args in (dict(route="seattle"), dict(route="frankfurt"), dict(route="cn_shanghai"),
                 dict(url="https://example.cn/story"), dict(egress_require="global"),
                 dict(target_region="china"), dict(egress_require="cn_direct"),
                 dict(url=url + ".pdf"), dict(url=url + "/sitemap.xml")):
        result, error, calls = run(fallback="deny", **args)
        assert calls == ["ssh"] and error and result["error_code"] == "SSH_FAILED", (args, calls)
    for args in (dict(url=url + ".pdf"), dict(url=url + "/sitemap.xml.gz"),
                 dict(url="https://example.cn/story"), dict(target_region="china"),
                 dict(egress_require="global"), dict(egress_require="cn_direct")):
        _, error, calls = run(route="local", **args)
        assert not calls and error
    config()
    assert run(fallback="deny")[2] == ["ssh"]
    assert run(route="local")[2] == ["page", "extract"]
    cfg.unlink()
    assert run(fallback="deny")[2] == ["ssh"]
    result, error, calls = run(route="local")
    assert error and result["error_code"] == "LOCAL_EXTRACT_CONFIG" and not calls
    cfg.write_text("bad json")
    assert run(route="local")[0]["error_code"] == "LOCAL_EXTRACT_CONFIG"
    config(local_extract="yes")
    assert run()[0]["error_code"] == "LOCAL_EXTRACT_CONFIG"
    config(node=real_node, local_extract=True)
    for bad in ("https://article.internal/page", "https://example.org/story?access_token=placeholder"):
        result, error, calls = run(url=bad)
        assert error and result["error_code"] == "BLOCKED_URL" and not calls
        assert "placeholder" not in json.dumps(result)
    config(local_extract=True)
    trafi.unlink()
    result, error, calls = run()
    assert error and result["error_code"] == "LOCAL_EXTRACTOR_UNAVAILABLE" and "ssh" not in calls
    put(trafi, "import sys\nsys.stdin.read()\nprint('CAPTCHA')\n")
    assert run()[0]["error_code"] == "ACCESS_RESTRICTED"
    put(trafi, "import sys\nsys.stdin.read()\n")
    assert run()[0]["error_code"] == "EMPTY_RESPONSE"
    put(trafi, "import sys,time\nsys.stdin.read()\ntime.sleep(8)\n")
    env["JOONS_SEARCH_TIMEOUT_SECS"] = "1"
    result, error, calls = run()
    assert error and result["error_code"] == "TIMEOUT" and calls == ["page"]
    node.unlink()
    result, error, calls = run()
    assert error and result["error_code"] == "LOCAL_FETCH_UNAVAILABLE" and not calls
    print("Workstation dispatch, pinned routes, local prerequisites, gates and deadline passed")
