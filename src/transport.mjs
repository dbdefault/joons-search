// Emit only bounded stage labels. No addresses, headers or error messages.
import {channel} from 'node:diagnostics_channel';
let count=0;
function mark(stage){
 if(count++<64) process.stdout.write(JSON.stringify({joons_transport:stage})+'\n');
}
for(const [event,stage] of Object.entries({
 'client:beforeConnect':'CONNECT', 'client:connected':'CONNECTED',
 'request:bodySent':'WAIT_HEADERS','request:headers':'READ_BODY',
 'request:trailers':'BODY_RECEIVED'
})) channel('undici:'+event).subscribe(()=>mark(stage));
const codes=new Map(Object.entries({
 CERT_HAS_EXPIRED:'TLS_EXPIRED',CERT_NOT_YET_VALID:'TLS_NOT_YET_VALID',
 ERR_TLS_CERT_ALTNAME_INVALID:'TLS_HOSTNAME',
 UNABLE_TO_VERIFY_LEAF_SIGNATURE:'TLS_TRUST',SELF_SIGNED_CERT_IN_CHAIN:'TLS_TRUST',
 DEPTH_ZERO_SELF_SIGNED_CERT:'TLS_TRUST',UNABLE_TO_GET_ISSUER_CERT_LOCALLY:'TLS_TRUST',
 ERR_SSL_WRONG_VERSION_NUMBER:'TLS_PROTOCOL',EPROTO:'TLS_PROTOCOL',
 UND_ERR_CONNECT_TIMEOUT:'CONNECT_TIMEOUT',UND_ERR_HEADERS_TIMEOUT:'HEADERS_TIMEOUT',
 UND_ERR_BODY_TIMEOUT:'BODY_TIMEOUT',ENOTFOUND:'DNS',EAI_AGAIN:'DNS'
}));
for(const e of ['client:connectError','request:error'])channel('undici:'+e).subscribe(({error})=>{
 const phase=codes.get(error?.code);
 if(phase)mark(phase);
});
