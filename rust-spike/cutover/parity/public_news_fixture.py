"""Synthetic RSS served by a public HTTPS echo service, through the release web guard.

Only generated story text and the current date enter the URL. This sends no account data,
needs no local redirect or extra certificate, and stays inside the source preview's 512 chars.
"""
import base64
import datetime
import hashlib
import secrets
import urllib.parse

HOST = 'httpbingo.org'


def make(now=None, marker=None):
    now = now or datetime.datetime.now(datetime.timezone.utc)
    marker = marker or 'f16-' + secrets.token_hex(4)
    date = now.astimezone(datetime.timezone.utc).strftime('%a, %d %b %Y %H:%M:%S GMT')
    body = (f'<rss version="2.0"><channel><title>Proof</title><item><title>{marker}</title>'
            f'<link>https://{HOST}/{marker}</link><pubDate>{date}</pubDate></item></channel></rss>')
    encoded = urllib.parse.quote(base64.b64encode(body.encode()).decode(), safe='')
    url = f'https://{HOST}/base64/{encoded}'
    assert len(url) <= 512
    return {'feedUrl': url, 'feedHost': HOST, 'feedMarker': marker,
            'feedSha256': hashlib.sha256(body.encode()).hexdigest(), 'publicNews': True}
