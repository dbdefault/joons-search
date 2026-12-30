import assert from 'node:assert/strict';
import {recover} from '../src/destinations.mjs';
let calls=0;
const out=await recover(['http:///url?q=opaque','https://bad.example/url?q=bad','http:///url?q=2','http:///url?q=3','http:///url?q=4'],async(u,opt)=>{
  assert.equal(u.origin,'https://www.google.com');
  assert.equal(u.pathname,'/url');
  assert.equal(opt.redirect,'manual');
  calls++;
  return new Response(null,{status:calls===3?429:302,headers:{location:calls===1?'https://docs.python.org/3/':'http://127.0.0.1/'}})
});
assert.equal(calls,3);
assert.deepEqual(out,['https://docs.python.org/3/',null,null,null]);
console.log('redirect validation and stop OK');
const meta={};
await recover(['http:///url?q=x'], async()=>new Response(null,{status:403}),false,meta);
assert.equal(meta.stopped,true);
assert.equal((await recover(Array(10).fill('http:///url?q=https%3A%2F%2Fdocs.python.org%2F'))).filter(Boolean).length,10);
