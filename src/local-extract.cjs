"use strict";
// One public HTML GET. The Rust parent owns the total wall-clock budget,
// supplies only the URL over stdin, and runs the extractor with HTML on stdin.
const { BlockList, isIP } = require("node:net");
const { lookup } = require("node:dns/promises");
const http = require("node:http");
const https = require("node:https");

const limit = 2000000;
const reserved = new BlockList();
for (const cidr of [
  "0.0.0.0/8", "10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8", "169.254.0.0/16",
  "172.16.0.0/12", "192.0.0.0/24", "192.0.2.0/24", "192.88.99.0/24", "192.168.0.0/16",
  "198.18.0.0/15", "198.51.100.0/24", "203.0.113.0/24", "224.0.0.0/3",
  "2001::/23", "2001:db8::/32", "2002::/16", "3fff::/20",
]) {
  const [address, prefix] = cidr.split("/");
  reserved.addSubnet(address, Number(prefix), isIP(address) === 4 ? "ipv4" : "ipv6");
}

function publicAddress(ip) {
  if (isIP(ip) === 4) return !reserved.check(ip, "ipv4");
  // Only ordinary global unicast. Exclude scoped, mapped and translated forms.
  return isIP(ip) === 6 && /^[23]/.test(ip) && !ip.includes("%") && !reserved.check(ip, "ipv6");
}

function publicURL(raw) {
  if (typeof raw !== "string" || raw.length > 8192 || /[\x00-\x1f\x7f]/.test(raw)) return;
  const u = new URL(raw);
  const host = u.hostname.replace(/\.$/, "");
  if (!["http:", "https:"].includes(u.protocol) || u.port || u.username || u.password ||
      !host.includes(".") || isIP(host) || host.includes(":") ||
      /(^|\.)(localhost|local|localdomain|internal|intranet|lan|home|corp|private|arpa|onion)$/.test(host)) return;
  for (const key of u.searchParams.keys()) {
    if (/(token|apikey|authorization|credential|signature|password|secret|^key$|^sig$|^auth$|^session(id)?$)/i
        .test(key.replace(/[^a-z0-9]/gi, ""))) return;
  }
  u.hash = "";
  return u;
}

function open(target, options) {
  return new Promise((resolve, reject) => {
    const transport = target.protocol === "https:" ? https : http;
    transport.get(target, options, resolve).once("error", reject);
  });
}

async function readPage(raw, {resolve = lookup, request = open} = {}) {
  let url;
  try { url = publicURL(raw); } catch {}
  if (!url) return {error:"BLOCKED_URL"};
  let addresses;
  try { addresses = await resolve(url.hostname, {all:true}); }
  catch { return {error:"DNS_FAILED"}; }
  if (!addresses?.length) return {error:"DNS_FAILED"};
  if (!addresses.every(a => isIP(a.address) === a.family && publicAddress(a.address))) {
    return {error:"BLOCKED_URL"};
  }
  const {address, family} = addresses[0];
  let stream;
  try {
    // A new socket uses only the validated answer. Keep the DNS hostname
    // for the HTTP Host header, TLS SNI and normal certificate verification.
    stream = await request(url, {
      agent:false, family, autoSelectFamily:false, rejectUnauthorized:true,
      lookup: (_host, _options, callback) => callback(null, address, family),
      headers: { "Accept":"text/html,application/xhtml+xml", "Accept-Encoding":"identity",
        "User-Agent":"JOONS-Search/3.0" },
    });
    const status = stream.statusCode;
    const headers = stream.headers;
    if (status !== 200) {
      const error = status >= 300 && status < 400 ? "REDIRECT" :
        [401, 402, 403, 407, 451].includes(status) ? "ACCESS_RESTRICTED" :
        status === 429 ? "RATE_LIMITED" : status === 404 ? "HTTP_404" :
        status === 410 ? "HTTP_410" : "UPSTREAM_ERROR";
      return {status, error};
    }
    const type = headers["content-type"] ?? "";
    if (!/^(?:text\/html|application\/xhtml\+xml)\s*(?:;|$)/i.test(type) ||
        !/^identity$/i.test(headers["content-encoding"] ?? "identity")) {
      return {status, error:"UNSUPPORTED_MEDIA_TYPE"};
    }
    if (Number(headers["content-length"]) > limit) return {status, error:"RESPONSE_TOO_LARGE"};
    const chunks = [];
    let bytes = 0;
    for await (const chunk of stream) {
      bytes += chunk.length;
      if (bytes > limit) return {status, error:"RESPONSE_TOO_LARGE"};
      chunks.push(chunk);
    }
    if (stream.complete === false) return {status, error:"FETCH_FAILED"};
    const charset = /charset\s*=\s*["']?([a-z0-9_.-]+)/i.exec(type)?.[1] ?? "utf-8";
    const html = new TextDecoder(charset, {fatal:true}).decode(Buffer.concat(chunks));
    if (!html.trim()) return {status, error:"EMPTY_RESPONSE"};
    if (html.trimStart().startsWith("%PDF-")) return {status, error:"UNSUPPORTED_MEDIA_TYPE"};
    return {ok:true, status, html};
  } catch {
    return {error:"FETCH_FAILED"};
  } finally {
    stream?.destroy();
  }
}

module.exports = {publicAddress, readPage};
if (!module.parent) {
  const send = data => process.stdout.write(JSON.stringify(data));
  Promise.resolve().then(() => readPage(JSON.parse(require("node:fs").readFileSync(0, "utf8")).url))
    .then(send, () => send({error:"FETCH_FAILED"}));
}
