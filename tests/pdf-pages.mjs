// Test the embedded worker with simulated Poppler output. No services or
// installed OCR languages are required for these page accounting tests.
import assert from "node:assert/strict";
import fs from "node:fs";

const code=fs.readFileSync(new URL("../src/pdf.mjs",import.meta.url),"utf8");
const worker=code.slice(code.indexOf("// Stay inside"),code.indexOf("for await(const line"));
const setup=`
  const externalForwardBlock=()=>false;
  const fetchBytes=async()=>({ok:true,status:200,bytes:Buffer.from("%PDF-1.7")});
  const spawnSync=(...args)=>globalThis.run(...args);
`;
const {convert}=await import("data:text/javascript;base64,"+
  Buffer.from(setup+worker+"\nexport {convert};").toString("base64"));
const check=async(text,words=[],timeoutMs=11000)=>{
  const pages=[];
  globalThis.run=(file,args,opts)=>{
    assert.equal(file,"/usr/bin/prlimit");
    assert.ok(opts.timeout>0 && opts.timeout<=timeoutMs);
    const program=args[args.indexOf("--")+1];
    if(program==="pdftotext")return {status:0,stdout:text};
    if(program==="pdftoppm"){
      const num=Number(args[args.indexOf("-f")+1]);
      assert.equal(Number(args[args.indexOf("-l")+1]),num);
      pages.push(num);
      return {status:0,stdout:Buffer.from(String(num))};
    }
    assert.equal(program,"tesseract");
    assert.equal(opts.env?.OMP_THREAD_LIMIT,"1");
    const word=words[Number(opts.input)-1];
    if(word===null)return {status:127};
    if(word===undefined)return {error:{code:"ETIMEDOUT"}};
    return {status:0,stdout:Buffer.from(word)};
  };
  const result=await convert({url:"https://example.org/test.pdf",timeoutMs});
  if(result.ok)assert.equal(result.returned_chars,Array.from(result.raw_body).length);
  return {pages,...result};
};

const mixed=await check("first\n\f\fthird\f",["","두 번째 🙂"]);
assert.deepEqual(mixed.pages,[2]);
assert.equal(mixed.raw_body,"first\n\f두 번째 🙂\fthird");
assert.equal(mixed.partial,false);
assert.equal(mixed.pdf_pages,3);
assert.deepEqual(mixed.ocr_page_numbers,[2]);
assert.equal(mixed.ocr_pages,1);
assert.equal(mixed.ocr_used,true);

const edges=await check("\fsecond\f\f",["one","","three"]);
assert.equal(edges.raw_body,"one\fsecond\fthree");
assert.deepEqual(edges.pages,[1,3]);
assert.equal(edges.partial,false);
const text=await check("title\n\fbody\n\f");
assert.equal(text.raw_body,"title\n\fbody");
assert.equal(text.ocr_used,false);
assert.equal(text.pdf_pages,2);
assert.deepEqual(text.pages,[]);
const noFinalBreak=await check("first\fsecond");
assert.equal(noFinalBreak.pdf_pages,2);
assert.equal(noFinalBreak.raw_body,"first\fsecond");

for(const [word,reason] of [[null,"OCR_UNAVAILABLE"],[undefined,"OCR_TIMEOUT"],["  ","OCR_EMPTY"]]){
  const gap=await check("head\f\fend\f",["",word]);
  assert.equal(gap.ok,true);
  assert.equal(gap.partial,true);
  assert.equal(gap.body_status,"partial");
  assert.equal(gap.ocr_error_code,reason);
  assert.equal(gap.needs_ocr,true);
  assert.equal(gap.raw_body,"head\f\fend");
  assert.equal(gap.ocr_remaining_pages,1);
  const scan=await check("\f",[word]);
  assert.equal(scan.ok,false);
  assert.equal(scan.error_code,reason);
}
const limit=await check("a\fb\fc\fd\f\f\f\f\f\fend\f",Array(10).fill("scan"));
assert.deepEqual(limit.pages,[5,6,7,8]);
assert.deepEqual(limit.ocr_page_numbers,[5,6,7,8]);
assert.equal(limit.ocr_error_code,"OCR_PAGE_LIMIT");
assert.equal(limit.ocr_remaining_pages,1);
assert.equal(limit.partial,true);
assert.match(limit.raw_body,/end$/);

const clipped=await check("a".repeat(119999)+"🙂\f");
assert.equal(clipped.partial,true);
assert.equal(clipped.raw_body,"a".repeat(119999));
const failed=await check("\f\f\f",["first",null]);
assert.equal(failed.ok,true);
assert.equal(failed.partial,true);
assert.equal(failed.ocr_remaining_pages,2);
assert.deepEqual(failed.ocr_page_numbers,[1]);
console.log("PDF page order, mixed OCR, budget, missing tools and clipping passed");
