"""Host-side stand-ins for outside services (part 6p): a speech server and an https news feed.

Both run on the machine that drives the test VM and reach the guest through reverse ssh tunnels, so
nothing leaves the lab network. The feed is served over https under a certificate signed by a
throwaway authority, for FEED_HOST. The guest server trusts that authority, besides its normal roots, only because it was built
with the proof-only `fixture-web` feature (see module-host/src/public_web.rs).
"""
import http.server
import json
import secrets
import ssl
import subprocess
import sys
import threading
from pathlib import Path

FEED_HOST = 'feeds.proof.test'
# Guest loopback ports the tunnels use.
SPEECH_PORT, FEED_PORT, CONTROL_PORT, MODEL_PORT = 5391, 5392, 5393, 5394


class _Quiet(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, body, kind='application/json'):
        raw = body if isinstance(body, bytes) else body.encode()
        self.send_response(status)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(raw)))
        self.send_header('Connection', 'close')
        self.end_headers()
        self.wfile.write(raw)


class Speech:
    """Answers the OpenAI-style transcription request with one fixed marker per window."""

    def __init__(self):
        self.marker = 'speech-' + secrets.token_hex(4)
        self.up = True
        self.windows = 0
        outer = self

        class H(_Quiet):
            def do_POST(self):
                n = int(self.headers.get('Content-Length') or 0)
                self.rfile.read(n)
                if not outer.up or not self.path.endswith('/v1/audio/transcriptions'):
                    return self.reply(503, '{"error":"stopped"}')
                outer.windows += 1
                text = f'{outer.marker} window {outer.windows}'
                self.reply(200, json.dumps({'text': text, 'segments': [{'start': 0.0, 'end': 1.5, 'text': text}]}))

        self.server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


class Feed:
    """An https site with robots.txt and one RSS feed, under a certificate signed by a throwaway authority."""

    def __init__(self, folder):
        folder = Path(folder)
        folder.mkdir(parents=True, exist_ok=True)
        # A throwaway authority and a site certificate it signs. The guest trusts only the authority.
        self.cert, key = folder / 'feed-ca.pem', folder / 'feed-key.pem'
        ca_key, leaf, csr, ext = folder / 'ca-key.pem', folder / 'feed-leaf.pem', folder / 'feed.csr', folder / 'feed.ext'
        run = lambda *a: subprocess.run(a, check=True, capture_output=True)
        run('openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-keyout', str(ca_key), '-out', str(self.cert),
            '-subj', '/CN=Moss proof authority', '-addext', 'basicConstraints=critical,CA:TRUE')
        run('openssl', 'req', '-newkey', 'rsa:2048', '-nodes', '-keyout', str(key), '-out', str(csr), '-subj', f'/CN={FEED_HOST}')
        ext.write_text(f'subjectAltName=DNS:{FEED_HOST}\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n')
        run('openssl', 'x509', '-req', '-in', str(csr), '-CA', str(self.cert), '-CAkey', str(ca_key), '-CAcreateserial', '-days', '2',
            '-out', str(leaf), '-extfile', str(ext))
        self.leaf = leaf
        self.marker = 'feedstory-' + secrets.token_hex(4)
        self.up = True
        self.hits = 0
        outer = self

        class H(_Quiet):
            def do_GET(self):
                if not outer.up:
                    return self.reply(503, 'stopped', 'text/plain')
                if self.path == '/robots.txt':
                    return self.reply(200, 'User-agent: *\nAllow: /\n', 'text/plain')
                if self.path.split('?')[0] in ('/rss.xml', '/'):
                    outer.hits += 1
                    items = ''.join(
                        f'<item><title>{outer.marker} number {i}</title><link>https://{FEED_HOST}/story/{i}</link>'
                        f'<guid>https://{FEED_HOST}/story/{i}</guid><pubDate>Sat, 05 Dec 2026 0{i}:00:00 GMT</pubDate>'
                        f'<description>Local proof story {i}.</description></item>' for i in range(1, 5))
                    body = (f'<?xml version="1.0"?><rss version="2.0"><channel><title>Proof Feed</title>'
                            f'<link>https://{FEED_HOST}/</link><description>Local proof feed</description>{items}</channel></rss>')
                    return self.reply(200, body, 'application/rss+xml')
                self.reply(404, 'not found', 'text/plain')

        self.server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(str(leaf), str(key))
        self.server.socket = ctx.wrap_socket(self.server.socket, server_side=True)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


class Model:
    """Part 6h's local model fixture, run in this process. Setting `up` to False stops it for good, so
    the next model call from the guest fails to connect."""

    def __init__(self):
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'fixtures'))
        import fixtures
        self.server, self.state = fixtures.serve('model', '127.0.0.1', 0, '')
        self.port = self.server.server_address[1]
        self._up = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @property
    def up(self):
        return self._up

    @up.setter
    def up(self, value):
        if self._up and not value:
            self._up = False
            self.server.shutdown()
            self.server.server_close()


class Control:
    """A plain http switch the guest rows call to stop a fixture (the negative controls)."""

    def __init__(self, speech, feed, model=None):
        outer = {'speech': speech, 'feed': feed, **({'model': model} if model else {})}

        class H(_Quiet):
            def do_GET(self):
                name = self.path.strip('/')
                if name.startswith('stop-') and name[5:] in outer:
                    outer[name[5:]].up = False
                    return self.reply(200, '{"stopped":true}')
                if name == 'state':
                    return self.reply(200, json.dumps({'speechWindows': speech.windows, 'feedHits': feed.hits,
                                                   'modelCalls': len(model.state.items) if model else 0}))
                self.reply(404, '{}')

        self.server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
