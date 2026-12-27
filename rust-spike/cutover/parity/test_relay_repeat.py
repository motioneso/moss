"""The fixed guest relay ports must survive consecutive proof invocations."""
import threading
import unittest
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from guest_tcp_relay import Relay


class RepeatedRelay(unittest.TestCase):
    def test_live_listener_cannot_be_shared(self):
        with Relay('http://127.0.0.1:1') as first:
            with self.assertRaises(OSError):
                Relay('http://127.0.0.1:1', first.server.server_address[1])

    def test_served_port_can_be_reopened_after_cleanup(self):
        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                body = b'relay-response'
                self.send_response(200)
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        upstream = f'http://127.0.0.1:{server.server_port}'
        try:
            with Relay(upstream) as first:
                with urllib.request.urlopen(first.url, timeout=3) as response:
                    self.assertEqual(response.read(), b'relay-response')
                port = first.server.server_address[1]
            with Relay(upstream, port) as second:
                with urllib.request.urlopen(second.url, timeout=3) as response:
                    self.assertEqual(response.read(), b'relay-response')
        finally:
            server.shutdown()
            server.server_close()
            thread.join(5)


if __name__ == '__main__':
    unittest.main()
