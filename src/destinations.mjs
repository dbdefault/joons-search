// Input contains only candidate paths. Never request a provider-supplied host.
import { isIP } from 'node:net';
function direct(s){
  if(typeof s!=='string'||s.length>4096||!/^https?:\/\/[^/\\\s]/i.test(s))return null;
  try{
    const u=new URL(s),h=u.hostname.replace(/\.$/,'');
    if(u.username||u.password||!h.includes('.')||isIP(h)||/(^|\.)(local|localhost|internal)$/.test(h))return null;
    if(/(^|\.)google\.com$/.test(h)&&/^\/(url|sorry|search)(\/|$)/.test(u.pathname))return null;
    return u.href;
  }catch{return null;}
}
export async function recover(paths,request=fetch,background=false,meta={}){
  const urls=[],signal=AbortSignal.timeout(background?32000:700);
  for(const path of paths.slice(0,10)){
    urls.push(null);
    if(signal.aborted||typeof path!=='string'||path.length>8192||!/^https?:\/\/\/url\?/.test(path))continue;
    const url=new URL('https://www.google.com/url');
    url.search=path.slice(path.indexOf('?'));
    const q=url.searchParams.get('url')||url.searchParams.get('q');
    if(!q)continue;
    const known=direct(q);
    if(known){urls[urls.length-1]=known;continue;}
    try{
      if(background&&urls.length>1)await new Promise(r=>setTimeout(r,3000));
      if(signal.aborted)break;
      const res=await request(url,{signal,redirect:'manual'});
      const location=res.headers.get('location');
      await res.body?.cancel();
      if([403,429].includes(res.status)){meta.stopped=true;break;}
      if([301,302,303,307,308].includes(res.status))
        urls[urls.length-1]=direct(location);
    }catch{break;}
  }
  return urls;
}
