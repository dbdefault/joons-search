"use strict";
// No sockets or external lookups. Use documentation host names with synthetic DNS.
const test = require("node:test");
const assert = require("node:assert/strict");
const { Readable } = require("node:stream");
const { publicAddress, readPage } = require("../src/local-extract.cjs");
const url = "https://news.example.org/posts/a?year=2026";
const v4 = { address: "93.184.216.34", family: 4 };
const v6 = { address: "2606:4700:4700::1111", family: 6 };
function response(statusCode = 200, body = "<p>article</p>", headers = {}) {
  const stream = Readable.from([Buffer.from(body)]);
  stream.statusCode = statusCode;
  stream.headers = { "content-type": "text/html; charset=utf-8", ...headers };
  return stream;
}
const okLookup = async () => [v4];

test("keep special IPv4, IPv6 and non-address results out of local reads", () => {
  for (const ip of ["", "invalid", "0.0.0.0", "10.2.3.4", "127.0.0.1", "172.31.1.2",
    "100.64.1.2", "169.254.169.254", "192.168.2.3", "192.0.2.1", "192.88.99.1",
    "198.18.0.1", "198.51.100.2", "203.0.113.1", "224.0.0.1", "255.255.255.255",
    "fe80::1", "fc00::1", "::1", "::", "::ffff:127.0.0.1", "64:ff9b::a00:1",
    "2001:db8::1", "2001:0::1", "2002:7f00:1::", "3fff::1", "ff00::1"]) {
    assert.equal(publicAddress(ip), false, ip);
  }
  for (const {address} of [v4, v6]) assert.equal(publicAddress(address), true);
});

test("reject credentials, local names, literal addresses and special ports before DNS", async () => {
  let calls = 0;
  for (const raw of ["https://alice:example@example.com/", "ftp://example.org/", "https://127.1/",
    "https://[::1]/", "http://host.local./", "https://intranet/", "https://a.internal/",
    "https://example.org:9001/", url + "&X-Amz-Signature=placeholder", url + "&access_token=placeholder",
    url + "&%61pi_key=placeholder", "https://example.org/" + "a".repeat(8192)]) {
    assert.deepEqual(await readPage(raw, { resolve: async () => { calls++; } }), {error: "BLOCKED_URL"});
  }
  assert.equal(calls, 0);
});

test("reject a mixed DNS answer without starting a connection", async () => {
  let calls = 0;
  const r = await readPage(url, { resolve: async () => [v4, { address: "127.0.0.1", family: 4 }],
    request: async () => { calls++; } });
  assert.deepEqual(r, {error:"BLOCKED_URL"});
  assert.equal(calls, 0);
});

test("one request pins the verified address and keeps the original HTTPS host", async () => {
  for (const chosen of [v6, v4]) {
    let requests = 0, lookups = 0;
    const result = await readPage(url, {
      resolve: async host => { lookups++; assert.equal(host, "news.example.org"); return [chosen]; },
      request: async (target, options) => {
        requests++;
        assert.equal(target.href, url);
        assert.equal(options.agent, false);
        assert.equal(options.family, chosen.family);
        assert.equal(options.autoSelectFamily, false);
        assert.equal(options.rejectUnauthorized, true);
        options.lookup(target.hostname, {}, (err, address, family) => {
          assert.ifError(err);
          assert.deepEqual({address,family}, chosen);
        });
        return response();
      }
    });
    assert.deepEqual(result, {ok:true, status:200, html:"<p>article</p>"});
    assert.equal(requests, 1);
    assert.equal(lookups, 1);
  }
});

test("do not follow redirects, retry, process partial responses or leak response data", async () => {
  for (const [status, headers, error] of [
    [302, {location:"http://hidden.internal/"}, "REDIRECT"],
    [401, {}, "ACCESS_RESTRICTED"], [403, {}, "ACCESS_RESTRICTED"], [404, {}, "HTTP_404"],
    [429, {}, "RATE_LIMITED"], [500, {}, "UPSTREAM_ERROR"], [206, {}, "UPSTREAM_ERROR"],
    [200, {"content-type":"application/pdf"}, "UNSUPPORTED_MEDIA_TYPE"],
    [200, {"content-encoding":"gzip"}, "UNSUPPORTED_MEDIA_TYPE"],
    [200, {"content-length":"3000000"}, "RESPONSE_TOO_LARGE"],
  ]) {
    let count = 0;
    const r = await readPage(url, { resolve:okLookup, request:async () => {
      count++; return response(status, "private response text", headers);
    }});
    assert.deepEqual(r, {status,error});
    assert.equal(count, 1);
  }
});

test("bound streamed data, distinguish failed DNS and omit system errors", async () => {
  const large = await readPage(url, { resolve:okLookup, request:async () => response(200, "a".repeat(2000001)) });
  assert.equal(large.error, "RESPONSE_TOO_LARGE");
  const fail = async () => { throw Error("private connection failure"); };
  assert.deepEqual(await readPage(url, {resolve:fail}), {error:"DNS_FAILED"});
  assert.deepEqual(await readPage(url, {resolve:okLookup,request:fail}), {error:"FETCH_FAILED"});
  assert.deepEqual(await readPage(url, {resolve:async ()=>[]}), {error:"DNS_FAILED"});
});
