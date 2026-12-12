"""Guest loopback relay for host proof services. Standard library only; no OS rules changed."""
import socket
import socketserver
import sys
import threading
from urllib.parse import urlsplit, urlunsplit


class Relay:
    """Expose one host HTTP endpoint on guest loopback, including request and response streaming."""

    def __init__(self, url, port=0):
        upstream = urlsplit(url)
        if upstream.scheme != 'http' or not upstream.hostname or not upstream.port:
            raise ValueError('the fixture needs an explicit http host and port')
        destination = (upstream.hostname, upstream.port)

        class Handler(socketserver.BaseRequestHandler):
            def handle(self):
                with socket.create_connection(destination, timeout=30) as remote:
                    remote.settimeout(60)
                    self.request.settimeout(60)

                    def copy(source, target):
                        try:
                            while data := source.recv(65536):
                                target.sendall(data)
                        except OSError as exc:
                            print(f'fixture relay stream ended: {type(exc).__name__}', file=sys.stderr)
                        finally:
                            try:
                                target.shutdown(socket.SHUT_WR)
                            except OSError:
                                pass

                    sender = threading.Thread(target=copy, args=(self.request, remote), daemon=True)
                    sender.start()
                    copy(remote, self.request)
                    sender.join(timeout=61)

        class Server(socketserver.ThreadingTCPServer):
            daemon_threads = True
            # Consecutive proof commands reuse fixed guest ports after serving traffic.
            allow_reuse_address = sys.platform != 'win32'

            def server_bind(self):
                # Windows SO_REUSEADDR permits competing live listeners. Own the port.
                if sys.platform == 'win32':
                    self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                super().server_bind()

        self.server = Server(('127.0.0.1', port), Handler)
        self.url = urlunsplit(upstream._replace(netloc=f'127.0.0.1:{self.server.server_address[1]}'))
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=5)
