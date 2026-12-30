"""Use the actual MCP executable and a loopback listener, with no public traffic."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
from subprocess import check_output
from sys import argv
from tempfile import TemporaryDirectory
from threading import Thread
from urllib.parse import parse_qs, urlsplit

binary = Path(argv[1]).resolve(strict=True)
requests = []


class LocalEngine(BaseHTTPRequestHandler):
    def do_GET(self):
        path = urlsplit(self.path)
        query = parse_qs(path.query)
        requests.append((path.path, query))
        failure = query.get('q') == ['none']
        body = json.dumps({
            'results': [] if failure else [
                {'url': 'https://example.invalid/paper', 'title': '東京', 'engine': 'bing'}
            ],
            'unresponsive_engines': [['bing', 'timeout']] if failure else [],
        }).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


with TemporaryDirectory() as tmp, HTTPServer(('127.0.0.1', 0), LocalEngine) as listener:
    host = 'http://127.0.0.1:' + str(listener.server_port)
    env = dict(PATH=tmp + ':/usr/bin:/bin', HOME=tmp, JOONS_SEARCH_TIMEOUT_SECS='5',
               JOONS_SEARCH_LOCAL_HOST='tokyo', SEARXNG_GLOBAL_TOKYO_URL=host,
               SEARXNG_GLOBAL_SEATTLE_URL=host + '/wrong',
               SEARXNG_GLOBAL_FRANKFURT_URL=host + '/wrong',
               SEARXNG_GLOBAL_URL=host + '/wrong')
    Path(tmp, 'ssh').write_text('#!/bin/sh\ntouch "$HOME/ssh-used"\nexit 1\n')
    Path(tmp, 'ssh').chmod(0o700)
    check = Path(tmp, 'joons-check')
    check.write_text("""#!/bin/sh
case "$1" in
local) echo '{"results":[{"state":"ok"}]}' ;;
ip) if test -z "$FAIL_CHECK"; then
 echo '{"results":[{"state":"ok","public_ip":"192.0.2.1","country_code":"JP","zone":"global"}]}'
else
 echo '{"results":[{"state":"error"}]}'
fi ;;
*) exit 1 ;;
esac
""")
    check.chmod(0o700)

    def invoke(tool, args, settings=env):
        req = dict(jsonrpc='2.0', id=1, method='tools/call',
                   params=dict(name=tool, arguments=args))
        msg = json.loads(check_output([binary, 'serve'], cwd=tmp, env=settings, timeout=10,
                                      text=True, input=json.dumps(req) + '\n'))
        if 'error' in msg:
            return {'rejected': True, 'code': msg['error']['code']}
        result = msg['result']
        payload = json.loads(result['content'][0]['text'])
        assert result['structuredContent'] == payload
        assert result['isError'] == (payload['ok'] is False)
        return payload

    thread = Thread(target=listener.serve_forever, daemon=True)
    thread.start()
    try:
        for name, selector in [('search.searxng_global', 'region'), ('search.web', 'route')]:
            args = {selector: 'tokyo', 'query': '東京 & 도쿄', 'include_raw': True}
            n = len(requests)
            hit = invoke(name, args)
            assert hit.get('ok') is True, (name, hit.get('code'), hit.get('error_code'))
            assert requests[n:] == [('/search', {'q': [args['query']], 'format': ['json']})]
            if selector == 'route':
                assert hit['actual_host'] == 'tokyo' and not hit['fallback_used']
                assert [a['requested_host'] for a in hit['attempts']] == ['tokyo']
            else:
                assert hit['upstream'] == 'searxng_global:tokyo'
            failed = invoke(name, dict(args, query='none'))
            assert failed.get('ok') is False and len(requests) == n + 2
            for overrides in [
                {'JOONS_SEARCH_LOCAL_HOST': 'seattle'},
                {'SEARXNG_GLOBAL_TOKYO_URL': ''},
                {'SEARXNG_GLOBAL_TOKYO_URL': 'http://example.invalid:1234'},
                {'SEARXNG_GLOBAL_TOKYO_URL': host + '/wrong'},
                {'SEARXNG_GLOBAL_TOKYO_URL': 'http://127.0.0.1:0'},
                {'SEARXNG_GLOBAL_TOKYO_URL': 'http://127.0.0.1:100@localhost:1234'},
            ]:
                error = invoke(name, args, dict(env, **overrides))
                assert error.get('rejected') or error.get('ok') is False
            missing = {k: v for k, v in env.items() if k != 'SEARXNG_GLOBAL_TOKYO_URL'}
            error = invoke(name, args, missing)
            assert error.get('rejected') or error.get('ok') is False
            if selector == 'route':
                for option in [{'target_region': 'china'}, {'fallback': 'allow'}]:
                    rejected = invoke(name, {**args, **option})
                    assert rejected['ok'] is False and rejected['error_code'] == 'INVALID_ARGUMENT'
                    assert rejected['tool'] == name and 'tokyo requires' in rejected['error']
                    assert 'attempts' not in rejected and len(requests) == n + 2
                error = invoke(name, args, dict(env, FAIL_CHECK='1'))
                assert error.get('ok') is False and not error['fallback_used']
            assert len(requests) == n + 2
        assert not Path(tmp, 'ssh-used').exists()
    finally:
        listener.shutdown()
        thread.join(timeout=3)
    print('Tokyo explicit routes verified, 4 loopback calls, no fallback or SSH')
