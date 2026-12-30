// Exercise the embedded worker with the same XML parser and no network access.
import assert from "node:assert/strict";
import fs from "node:fs";

const code = fs.readFileSync(new URL("../src/sitemap.mjs", import.meta.url), "utf8");
const worker = code.slice(code.indexOf("import {createRequire}"), code.indexOf("for await("));
const isolated = process.argv[2]
  ? worker.replace('"/opt/joons-search/node/package.json"', () => JSON.stringify(process.argv[2]))
  : worker;
const {extract} = await import("data:text/javascript;base64," +
  Buffer.from(isolated + "\nexport {extract};").toString("base64"));
const parse = text => extract({text, ok:true, status:200, contentType:"application/xml"});
const sample = "<urlset><url><loc>https://example.org/o&apos;neil?q=1&amp;page=2</loc></url>" +
  "<url><loc>https://example.org/?x=&lt;a&gt;&amp;s=&quot;hi&quot;</loc></url>" +
  "<url><loc>https://example.org/?keep=&amp;apos;&amp;amp;</loc></url></urlset>";
const r = parse(sample);
assert.equal(r.ok, true, r.error_code);
assert.equal(r.raw_body, [
  "https://example.org/o'neil?q=1&page=2",
  'https://example.org/?x=<a>&s="hi"',
  "https://example.org/?keep=&apos;&amp;",
].join("\n"));
assert.equal(r.partial, false);
assert.equal(r.loc_count, 3);
const idx = parse("<sitemapindex><sitemap><loc>https://example.org/path&apos;s.xml</loc></sitemap></sitemapindex>");
assert.equal(idx.raw_body, "https://example.org/path's.xml");
for (const decl of ["<!DOCTYPE urlset>", "<!ENTITY custom 'x'>"]) {
  assert.equal(parse(decl+sample).error_code, "UNSUPPORTED_XML");
}
assert.equal(parse("<urlset><url></urlset>").error_code, "INVALID_XML");
assert.equal(parse("<urlset><url><loc>other</loc></url></urlset>").error_code, "NO_VALID_LOC");
console.log("Sitemap XML entity decoding, index and rejection cases passed");

const loc=value=>"<url><loc>"+value+"</loc></url>";
const urls=values=>parse("<urlset>"+values.map(loc).join("")+"</urlset>");
const encoded=[
  "https://example.org/&#54620;&#xAE00;?a=1&#38;b=2",
  "https://example.org/&#x1F642;?x=&amp;#x41;",
  "<![CDATA[https://example.org/raw?a=1&b=&amp;]]>",
];
const decoded=urls(encoded);
assert.deepEqual(decoded.raw_body.split("\n"),[
  "https://example.org/한글?a=1&b=2",
  "https://example.org/🙂?x=&#x41;",
  "https://example.org/raw?a=1&b=&amp;",
]);
assert.equal(decoded.partial,false);
const invalid=[
  "https://", "http:///missing-host", "https://example.org:bad/",
  "https://bad host/", "https://user:pass@example.org/", "https://@example.org/",
  "https://example.org/a b","https://example.org/a\\b",
  "https://example.org/a\nhttps://example.org/b",
  "https://example.org/a&#10;https://example.org/b",
  "https://example.org/a&#x2028;b","https://example.org/&#0;",
  "https://example.org/&#xD800;","https://example.org/&#1114112;",
  "https://example.org/&unknown;","https://example.org/&#xFFFE;",
];
for(const value of invalid)assert.equal(urls([value]).error_code,"NO_VALID_LOC");
const mixed=urls(["https://example.org/ok",...invalid,"https://example.org/deep?q=a%20b"]);
assert.equal(mixed.partial,true);
assert.equal(mixed.total_entries,invalid.length+2);
assert.equal(mixed.loc_count,2);
assert.equal(mixed.raw_body,"https://example.org/ok\nhttps://example.org/deep?q=a%20b");
const many=urls(Array.from({length:501},(_,i)=>"https://example.org/"+i));
assert.equal(many.loc_count,500);
assert.equal(many.partial,true);
assert.equal(many.raw_body.split("\n").length,500);
console.log("Sitemap numeric references, CDATA, URL validation and line counts passed");
