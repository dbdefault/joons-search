// Optional on explicitly enabled Linux workers. Use the existing public-only URL policy.
import {fetchBytes} from "/opt/joons-search/node/src/core/http.mjs";
import {externalForwardBlock} from "/opt/joons-search/node/src/core/netpolicy.mjs";
import {createInterface} from "node:readline";
import {spawnSync} from "node:child_process";

// Stay inside the original request deadline. Do not send page images to any service.
const OCR_PAGE_LIMIT=4;
function recognize(pdf,pages,missing,deadline){
  const read=[];
  let reason;
  function run(cpu,args,input,maxBuffer){
    const ms=deadline-Date.now()-150;
    if(ms<150){reason="OCR_TIMEOUT";return null;}
    // Multiple OpenMP workers can exhaust the per-process CPU allowance
    // on a busy host. Limit only this Tesseract child, keeping both limits.
    const env=args[0]==="tesseract"?{...process.env,OMP_THREAD_LIMIT:"1"}:process.env;
    const r=spawnSync("/usr/bin/prlimit",["--as=536870912","--cpu="+cpu,"--",...args],
      {input,env,timeout:Math.min(ms,12000),killSignal:"SIGKILL",maxBuffer});
    if(r.error||r.status!==0){
      reason=r.error?.code==="ETIMEDOUT"?"OCR_TIMEOUT":r.status===127?"OCR_UNAVAILABLE":"OCR_FAILED";
      return null;
    }
    return r.stdout;
  }
  for(const i of missing){
    const img=run(3,["pdftoppm","-f",String(i),"-l",String(i),"-singlefile","-scale-to","1800","-gray","-"],pdf,4000000);
    if(!img)break;
    const out=run(11,["tesseract","stdin","stdout","-l","eng+kor+chi_sim","--psm","6"],img,256000);
    if(!out)break;
    const text=out.toString("utf8").trim();
    if(text){
      pages[i-1]=text;
      read.push(i);
    }else reason="OCR_EMPTY";
  }
  return {read,reason};
}

async function convert({url,timeoutMs}){
  const fail=error_code=>({ok:false,error_code,partial:false});
  if(externalForwardBlock(url))return fail("BLOCKED_URL");
  const t=Date.now();
  const page=await fetchBytes(url,{publicOnly:true,retries:0,timeoutMs,maxBytes:20000000});
  if(!page.ok)return fail(page.reason||"FETCH_FAILED");
  if(page.truncated||page.status===206)return fail("PDF_SOURCE_TRUNCATED");
  if(!Buffer.from(page.bytes.subarray(0,5)).equals(Buffer.from("%PDF-")))return fail("UNSUPPORTED_MEDIA_TYPE");
  const budget=Math.min(8000,timeoutMs-(Date.now()-t)-100);
  if(budget<100)return fail("TIMEOUT");
  const r=spawnSync("/usr/bin/prlimit",["--as=536870912","--cpu=6","--","pdftotext","-enc","UTF-8","-","-"],
    {input:page.bytes,timeout:budget,killSignal:"SIGKILL",maxBuffer:4000000,encoding:"utf8"});
  if(r.error?.code==="ETIMEDOUT")return fail("TIMEOUT");
  if(r.error?.code==="ENOBUFS")return fail("PDF_RESOURCE_LIMIT");
  if(r.error||r.status===127)return fail("PDF_PROGRAM_UNAVAILABLE");
  if(r.status!==0)return fail("PDF_CONVERSION_FAILED");
  // Poppler ends each page with a form feed. Split before trimming: an
  // empty first or last page can be a scan even in a selectable-text PDF.
  const pages=r.stdout.split("\f");
  if(pages.length>1 && pages.at(-1)==="")pages.pop();
  const missing=[];
  let gaps=0;
  for(let i=0;i<pages.length;i++){
    if(pages[i].trim())continue;
    gaps++;
    if(missing.length<OCR_PAGE_LIMIT)missing.push(i+1);
  }
  const meta={media_type:"application/pdf",http_status:page.status,source_url:url,
    pdf_pages:pages.length,ocr_used:gaps>0};
  if(gaps){
    const {read,reason}=recognize(page.bytes,pages,missing,t+timeoutMs);
    const remaining=gaps-read.length;
    Object.assign(meta,{ocr_pages:read.length,ocr_page_numbers:read,
      ocr_remaining_pages:remaining,ocr_page_limit:OCR_PAGE_LIMIT});
    if(remaining){
      meta.needs_ocr=true;
      meta.ocr_error_code=reason||"OCR_PAGE_LIMIT";
      if(!read.length && gaps===pages.length)return {...meta,...fail(meta.ocr_error_code)};
    }
  }
  // Retain the original text layer and the legacy all-scan separator.
  const body=gaps===pages.length
    ? meta.ocr_page_numbers.map(i=>pages[i-1]).join("\n\n")
    : pages.join("\f").trim();
  const raw_body=body.slice(0,120000).replace(/[\uD800-\uDBFF]$/,"");
  const partial=!!meta.needs_ocr||body!==raw_body||body.includes("\ufffd");
  return {...meta,ok:true,raw_body,returned_chars:Array.from(raw_body).length,
    body_status:partial?"partial":"complete",partial};
}
for await(const line of createInterface({input:process.stdin})){
  try{console.log(JSON.stringify(await convert(JSON.parse(line))))}
  catch{console.log(JSON.stringify({ok:false,error_code:"PDF_FETCH_FAILED"}))}
  break;
}
