// Executed over the existing verified worker transport. Keep upstream URL checks.
import {fetchText} from "/opt/joons-search/node/src/core/http.mjs";
import {externalForwardBlock} from "/opt/joons-search/node/src/core/netpolicy.mjs";
import {createInterface} from "node:readline";
import {createRequire} from "node:module";
const load=createRequire("/opt/joons-search/node/package.json");
// Expand one layer of XML character references in ordinary text only.
// DTDs and parser entity expansion stay disabled. CDATA is already literal.
const predefined={amp:"&",apos:"'",quot:'"',lt:"<",gt:">"};
function location(value){
  let link;
  if(typeof value==="string"){
    link=value.replace(/&(amp|apos|quot|lt|gt|#\d+|#x[\da-fA-F]+);|&/g,(_,name)=>{
      if(!name)return "\0";
      if(name[0]!=="#")return predefined[name];
      const n=name[1]==="x"?Number.parseInt(name.slice(2),16):Number(name.slice(1));
      return n>=0x20 && (n<=0xD7FF || (n>=0xE000 && n<=0xFFFD) || (n>=0x10000 && n<=0x10FFFF))
        ? String.fromCodePoint(n) : "\0";
    });
  }else if(value && Object.keys(value).length===1 && typeof value["#cdata"]==="string"){
    link=value["#cdata"].trim();
  }else return null;
  // URL parsers can strip newlines or repair an empty authority. Each
  // counted entry must occupy exactly one line and contain no credentials.
  if(/[\s\x00-\x1f\x7f-\x9f\\]/u.test(link))return null;
  const authority=/^https?:\/\/([^/?#]+)/i.exec(link)?.[1];
  if(!authority||authority.includes("@"))return null;
  try{
    const url=new URL(link);
    return url.hostname && !url.username && !url.password ? link : null;
  }catch{return null;}
}
function extract(page){
  const meta={http_status:page.status,content_type:page.contentType};
  const fail=error_code=>({...meta,ok:false,error_code});
  if(!page.ok)return fail(page.reason||"FETCH_FAILED");
  if(page.truncated||page.text.length>4194304)return fail("SITEMAP_TOO_LARGE");
  if(/<!(DOCTYPE|ENTITY)/i.test(page.text))return fail("UNSUPPORTED_XML");
  try{
    const {XMLParser,XMLValidator}=load("fast-xml-parser");
    if(XMLValidator.validate(page.text)!==true)return fail("INVALID_XML");
    const doc=new XMLParser({removeNSPrefix:true,parseTagValue:false,processEntities:false,cdataPropName:"#cdata"}).parse(page.text);
    const entries=doc.sitemapindex?.sitemap??doc.urlset?.url;
    if(!entries)return fail("NO_SITEMAP_ENTRIES");
    const items=Array.isArray(entries)?entries:[entries];
    const loc=[];
    let bytes=0;
    for(const item of items){
      const link=location(item?.loc);
      if(!link)continue;
      bytes+=Buffer.byteLength(link)+1;
      if(loc.length>=500||bytes>120000)break;
      loc.push(link);
    }
    if(!loc.length)return fail("NO_VALID_LOC");
    return {...meta,ok:true,body_status:"sitemap",raw_body:loc.join("\n"),loc_count:loc.length,total_entries:items.length,partial:items.length!==loc.length};
  }catch(e){return fail(e.code==="MODULE_NOT_FOUND"?"XML_PARSER_MISSING":"INVALID_XML")}
}
for await(const line of createInterface({input:process.stdin})){
  const {url,timeoutMs}=JSON.parse(line);
  const page=externalForwardBlock(url)?{reason:"BLOCKED_URL"}:await fetchText(url,{publicOnly:true,retries:0,timeoutMs});
  console.log(JSON.stringify(extract(page)));
  break;
}
