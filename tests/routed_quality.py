"""Routed search filters one response. All requests stay on the loopback stub."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json, os, subprocess, sys, tempfile
from pathlib import Path
from threading import Thread
from urllib.parse import parse_qs, urlsplit

binary=Path(sys.argv[1]).resolve(strict=True)
calls=[]
fixture={}
cn_fixture=None
class Engine(BaseHTTPRequestHandler):
    def do_GET(self):
        uri=urlsplit(self.path)
        calls.append(parse_qs(uri.query)['q'][0])
        payload=fixture if uri.path!='/cn/search' else (cn_fixture or {'results':[], 'unresponsive_engines':[['baidu','timeout']]})
        body=json.dumps(payload, ensure_ascii=False).encode()
        self.send_response(200)
        self.send_header("Content-Type","application/json")
        self.send_header("Content-Length",str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a): pass

with tempfile.TemporaryDirectory() as tmp, HTTPServer(('127.0.0.1',0), Engine) as server:
    ssh=Path(tmp,'ssh')
    ssh.write_text("""#!/bin/sh
case "$*" in *aliyun-sh*) cc=CN; zone=china;; *) cc=US; zone=global;; esac
printf '%s\\n' '{"results":[{"state":"ok"}]}' '{"results":[{"state":"ok","public_ip":"192.0.2.1","country_code":"'"$cc"'","zone":"'"$zone"'"}]}'
""")
    ssh.chmod(0o700)
    base='http://127.0.0.1:'+str(server.server_port)
    env=dict(HOME=tmp,PATH=tmp,TMPDIR=tmp,JOONS_SEARCH_TIMEOUT_SECS='4',SEARXNG_GLOBAL_SEATTLE_URL=base,
             SEARXNG_GLOBAL_FRANKFURT_URL=base,SEARXNG_CN_URL=base+'/cn')
    thread=Thread(target=server.serve_forever,daemon=True)
    thread.start()
    def invoke(query, rows, china=False, direct=False):
        global fixture
        fixture={'results':rows, 'unresponsive_engines':[]}
        args={'query':query}
        args['include_raw'] = True
        if not direct:
            args.update({'target_region':'china'} if china else {'fallback':'deny','route':'seattle'})
        req=dict(id=1,jsonrpc='2.0',method='tools/call',
            params=dict(name='search.searxng_global' if direct else 'search.web', arguments=args))
        start=len(calls)
        wire=subprocess.check_output([binary,'serve'],input=json.dumps(req)+'\n',env=env,cwd=tmp,text=True,timeout=15)
        res=json.loads(wire)['result']
        v=json.loads(res['content'][0]['text'])
        if "structuredContent" in res: assert v == res["structuredContent"]
        assert calls[start:] and all(q==query for q in calls[start:])
        # Up to three regions and a single alternate pool per region.
        assert len(calls[start:]) <= (6 if china else 1)
        return v,json.loads(v['raw_body'])['results']
    def row(url,title,engine='google'):
        return dict(engine=engine,title=title,url=url,content=title)
    try:
        q='site:gov.cn 新巨丰 淋膜机'
        candidates=[row('https://gov.cn.evil.example/home','新巨丰 淋膜机'),
                    row('https://notgov.cn/recipe','chicken recipe'),
                    row('http:///url?url=https%3A%2F%2Fwww.gov.cn%2Fpapers%3Fid%3D42','新巨丰 淋膜机'),
                    row('https://gov.cn@goods.example/','新巨丰 淋膜机'),
                    row('https://shandong.gov.cn/report','新巨丰 淋膜机','bing')]
        v,rows=invoke(q,candidates)
        assert [r['url']for r in rows]==['https://www.gov.cn/papers?id=42','https://shandong.gov.cn/report'],v
        assert v['upstream_result_count']==5 and v['result_count']==v['valid_result_count']==2
        assert v['result_quality']['original_indices']==[2,4]
        assert [r['engine'] for r in v['result_sources']]==['google','bing']
        assert v['lexical_match']['indices']==[0,1]
        assert 'chicken recipe' not in json.dumps(v)
        assert invoke(q,candidates,direct=True)[1]==candidates
        q='新巨丰 收到利乐赔偿款'
        v,rows=invoke(q,[row('https://pornhub.com/a',q),
            row('https://food.example/','chicken recipe'),row('https://www.gov.cn/report',q)],china=True)
        assert [r['url']for r in rows]==['https://www.gov.cn/report'],v
        assert v['result_quality']['adult']==1 and v['result_quality']['off_topic']==1
        assert 'pornhub' not in json.dumps(v)
        v,rows=invoke('site:gov.cn 新巨丰',candidates[:2])
        assert not rows and not v['ok'] and v['partial'] and v['error_code']=='NO_USABLE_RESULTS'
        assert v['valid_result_count']==0 and v['upstream_result_count']==2
        v,rows=invoke('无菌 纸基复合包装 生产者责任 延伸 联盟 成员 名单 2026',
            [row('http:///url?q=https%3A%2F%2Fnews.example%2Fpolicy','无菌 纸基复合包装'),
             row('http:///url?q=javascript%3Aalert%281%29','纸基复合包装'),
             row('https:///url?sa=t','无菌 纸基复合包装')],china=True)
        assert len(rows)==1 and rows[0]['url']=='https://news.example/policy'
        assert 'http:///url' not in json.dumps(v)
        # The largest page of off-topic results came from the original host
        # during the field test. Check every available page before selection.
        cn_fixture={'results':[row('https://agency.gov.cn/'+str(i),'新闻 经济 通知') for i in range(15)]}
        q='site:gov.cn 新巨丰 淋膜机 复合机 挤出'
        v,rows=invoke(q,[row('https://agency.gov.cn/useful','新巨丰 报告')],china=True)
        assert [r['url']for r in rows]==['https://agency.gov.cn/useful'],v
        assert v['attempts'][0]['valid_result_count']==0
        assert v['attempts'][0]['result_count']==15
        v,rows=invoke(q,[row('https://agency.gov.cn/other','无关')],china=True)
        assert not v['ok'] and v['error_code']=='NO_USABLE_RESULTS' and not rows
        cn_fixture={'results':[row('https://news.example/'+str(i), '无关新闻') for i in range(23)] +
            [row('https://finance.example/study','新巨丰 公司公告')]}
        v,rows=invoke('新巨丰 收到利乐赔偿款',[row('https://catalog.example/','recipes')],china=True)
        assert [r['url']for r in rows]==['https://finance.example/study']
        assert v['actual_host']=='shanghai' and v['result_quality']['off_topic']==23
        assert v['result_quality']['original_indices']==[23]
    finally:
        server.shutdown();thread.join(timeout=5)
print('Routed quality, source alignment, raw pin and loopback checks passed')
