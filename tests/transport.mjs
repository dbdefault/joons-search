import {channel} from 'node:diagnostics_channel';
import assert from 'node:assert/strict';
import '../src/transport.mjs';
const lines=[];
const write=process.stdout.write;
process.stdout.write=s=>lines.push(JSON.parse(s));
for(const code of ['CERT_HAS_EXPIRED','ERR_TLS_CERT_ALTNAME_INVALID','UNABLE_TO_VERIFY_LEAF_SIGNATURE','UND_ERR_HEADERS_TIMEOUT','UND_ERR_BODY_TIMEOUT','PRIVATE']){
 channel('undici:request:error').publish({error:{code,message:'private'}});
}
process.stdout.write=write;
assert.deepEqual(lines.map(x=>x.joons_transport),['TLS_EXPIRED','TLS_HOSTNAME','TLS_TRUST','HEADERS_TIMEOUT','BODY_TIMEOUT']);
assert(!JSON.stringify(lines).includes('private'));
