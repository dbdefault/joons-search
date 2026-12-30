// One isolated browser per local query. Never navigate to result destinations.
const { chromium } = require(process.argv[1]);
const query = require("node:fs").readFileSync(0, "utf8");
const korean = process.argv[2] === "naver" && /[\uac00-\ud7a3]/u.test(query);
const engines = korean ? [
  ["naver","https://search.naver.com/search.naver","a.title_link,a.link_tit,a[data-heatmap-target*='tit'],a[href^='https://'] .sds-comps-text-type-headline1"]
] : [
  ["bing", "https://www.bing.com/search", "li.b_algo h2 a"],
];
function destination(raw) {
  try {
    let u = new URL(raw);
    if (u.hostname.endsWith(".bing.com") && u.pathname === "/ck/a") {
      const k = u.searchParams.get("u");
      if (!k?.startsWith("a1")) return;
      u = new URL(Buffer.from(k.slice(2), "base64url").toString());
    }
    if (!/^https?:$/.test(u.protocol) || u.username || u.password ||
        /(^|\.)(bing\.com|search\.yahoo\.com|localhost|local|internal)$/.test(u.hostname)) return;
    if(korean && /^(m|search|m\.search|nid|adcr|s\.search)\.naver\.com$/.test(u.hostname))return;
    if(!u.hostname.includes('.') || /^[0-9.]+$/.test(u.hostname))return;
    return u.href;
  } catch { return; }
}
async function run() {
  const browser = await chromium.launch({timeout:6000});
  const failures = [];
  try {
    for (const [engine, base, selector] of engines) {
      const page = await browser.newPage({serviceWorkers:'block'});
      try {
        const url = new URL(base);
        url.searchParams.set(korean?'query':'q',query);
        await page.route('**/*', route => {
          const u = new URL(route.request().url());
          return u.protocol === 'https:' && [url.hostname,'r.bing.com'].includes(u.host)
            && ['document','script','stylesheet','xhr','fetch'].includes(route.request().resourceType())
            ? route.continue() : route.abort();
        });
        const response = await page.goto(url.href,{timeout:12000,waitUntil:'domcontentloaded'});
        if (!response?.ok()) { failures.push([engine,'HTTP_'+response?.status()]); continue; }
        await page.waitForSelector(selector,{timeout:2600,state:'attached'}).catch(()=>{});
        const rows = await page.locator(selector).evaluateAll(items=>items.slice(0,24).map(a=>[
          a.closest('a').href,a.textContent,(a.closest('li, .algo')?.querySelector('p')?.textContent||'')
        ]));
        const results = [], seen = new Set();
        for (const [href,title,body] of rows) {
          const url=destination(href);
          if (!url || seen.has(url) || !title?.trim()) continue;
          seen.add(url);
          results.push({engine,url,title:title.trim().slice(0,300),content:body.slice(0,600)});
          if(results.length===10)break;
        }
        if(results.length)return {results,engine,failures};
        failures.push([engine,'NO_VERIFIED_LINKS']);
      } catch(e){failures.push([engine,e.name==='TimeoutError'?'TIMEOUT':'BROWSER_ERROR']);}
      finally { await page.close().catch(()=>{}); }
    }
    return {results:[],failures};
  } finally { await browser.close(); }
}
const timer=setTimeout(()=>process.exit(1),26000);
run().then(v=>console.log(JSON.stringify(v))).catch(()=>process.exitCode=1).finally(()=>clearTimeout(timer));
