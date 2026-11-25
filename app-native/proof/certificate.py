"""Self-signed loopback TLS endpoint forwarding only read-only connection tests to dev Navidrome."""

import hashlib
import http.server
import ssl
import subprocess
import threading
import urllib.request
from contextlib import contextmanager
from urllib.parse import urlsplit


@contextmanager
def endpoint(profile):
    cert, key = profile / "certificate.pem", profile / "test-key.pem"
    subprocess.run(
        [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1,DNS:localhost",
            "-keyout",
            key,
            "-out",
            cert,
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=True,
    )

    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *args):
            pass

        def do_GET(self):
            path = urlsplit(self.path)
            print("Pinned TLS GET", path.path, flush=True)
            if path.path.removesuffix(".view") not in (
                "/rest/ping",
                "/rest/getOpenSubsonicExtensions",
            ):
                self.send_error(404)
                return
            with urllib.request.urlopen(
                "http://127.0.0.1:4533" + self.path, timeout=5
            ) as resp:
                body = resp.read()
                self.send_response(resp.status)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Content-Type", resp.headers["Content-Type"])
                self.end_headers()
                self.wfile.write(body)

    httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert, key)
    tls.set_alpn_protocols(["http/1.1"])
    httpd.socket = tls.wrap_socket(httpd.socket, server_side=True)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    try:
        yield (
            f"https://127.0.0.1:{httpd.server_port}",
            hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert.read_text())).hexdigest(),
        )
    finally:
        httpd.shutdown()
        httpd.server_close()
