// Offline stdio smoke on Linux and Windows for the exact release executable.
"use strict";
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const assert = require("node:assert/strict");
const {spawnSync} = require("node:child_process");
const bin = fs.realpathSync(process.argv[2]);
const root = fs.mkdtempSync(path.join(os.tmpdir(),"article-test-"));
const config = path.join(root, ".config", "joons-search", "local.json");
const env = { HOME:root, USERPROFILE:root, PATH:root, TMP:root, TEMP:root,
  TRAFILATURA_BIN:process.execPath, JOONS_SEARCH_TIMEOUT_SECS:"5" };
for (const k of ["SystemRoot", "WINDIR"]) if (process.env[k]) env[k] = process.env[k];
function invoke(url, expected, options={}) {
  const params = {name:"fetch.extract",arguments:{url,route:"local",...options}};
  const req = {jsonrpc:"2.0",method:"tools/call",id:1,params};
  const call = spawnSync(bin, ["serve"], {cwd:root,env,input:JSON.stringify(req)+"\n",
    windowsHide:true,encoding:"utf8",timeout:9000});
  assert.equal(call.status,0);
  const response = JSON.parse(call.stdout);
  const {result} = response;
  const body = result.structuredContent;
  assert.equal(result.isError,true);
  assert.equal(body.ok,false);
  assert.deepEqual(JSON.parse(result.content[0].text),body);
  assert.ok(!call.stdout.includes("fixture-sensitive"));
  if (expected === "invalid") {
    assert.equal(body.error_code,"INVALID_ARGUMENT");
    assert.equal(body.tool,"fetch.extract");
    assert.match(body.error,/local needs a public global HTML article/);
    assert.equal(body.attempts,undefined);
    return;
  }
  assert.equal(body.error_code,expected);
  assert.equal(body.actual_host,"local");
  assert.equal(body.attempts.length,1);
  assert.equal(body.fallback_used,false);
  assert.equal(body.exit,null);
}

try {
  fs.mkdirSync(path.dirname(config),{recursive:true});
  fs.writeFileSync(config,JSON.stringify({node:process.execPath}));
  const blocked = "https://article.internal/document";
  invoke(blocked,"BLOCKED_URL");
  invoke("https://example.org/page?token=fixture-sensitive","BLOCKED_URL");
  invoke("https://example.org/paper.pdf","invalid");
  invoke("https://example.cn/","invalid");
  invoke(blocked,"invalid",{egress_require:"global"});
  env.TRAFILATURA_BIN=path.join(root,"missing-program");
  invoke(blocked,"LOCAL_EXTRACTOR_UNAVAILABLE");
  fs.writeFileSync(config,JSON.stringify({node:"relative-command"}));
  invoke(blocked,"LOCAL_EXTRACT_CONFIG");
  console.log("7 offline workstation stdio cases passed");
} finally {
  fs.rmSync(root,{recursive:true,force:true});
}
