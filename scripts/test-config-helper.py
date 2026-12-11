"""macOS acceptance checks for the Swift helper without Keychain or tunnel access."""
import fcntl
import http.server
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

helper = sys.argv[1]
with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, HOME=home)
    path = Path(home, "Library/Application Support/ApertureCut/editor.lock")
    path.parent.mkdir(parents=True)
    with path.open("w") as lease, path.open("w") as other:
        fcntl.flock(lease, fcntl.LOCK_EX)
        for fd, expected in [(lease, 0), (other, 1), (subprocess.DEVNULL, 1)]:
            result = subprocess.run([helper, "--check-config-lease"], stdin=fd, env=env)
            if result.returncode != expected:
                raise RuntimeError(f"lease check returned {result.returncode}, expected {expected}")

    class Ready(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(self.server.status if self.path == "/readyz" else 404)
            self.end_headers()

    url = Path(home, "health.url")
    with http.server.HTTPServer(("127.0.0.1", 0), Ready) as server:
        url.write_text(f"http://127.0.0.1:{server.server_port}")
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for status in (200, 204, 302, 503):
                server.status = status
                result = subprocess.run([helper, "--check-ready", url], env=env)
                if (result.returncode == 0) != (status == 200):
                    raise RuntimeError(f"incorrect readiness for HTTP {status}")
        finally:
            server.shutdown()
            thread.join()
