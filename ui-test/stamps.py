"""A time stamp server for the tests, on this computer only. Usage: stamps.py folder port openssl. Ends by itself after ten quiet minutes."""
import http.server, subprocess, sys
folder, port, openssl = sys.argv[1], int(sys.argv[2]), sys.argv[3]

class Answer(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        ask = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/broken": out = b"<html>This is no time stamp</html>"
        elif self.path == "/other":  # a stamp for something else than what was asked
            out = open(f"{folder}/other.tsr", "rb").read()
        else:
            open(f"{folder}/ask.tsq", "wb").write(ask)
            subprocess.run([openssl, "ts", "-reply", "-config", "stamps.cnf", "-queryfile", "ask.tsq", "-out", "answer.tsr"], cwd=folder, capture_output=True)
            out = open(f"{folder}/answer.tsr", "rb").read()
        self.send_response(500 if self.path == "/fails" else 200)
        self.send_header("Content-Type", "application/timestamp-reply"); self.send_header("Content-Length", str(len(out))); self.end_headers(); self.wfile.write(out)
    def log_message(self, *a): pass

class Server(http.server.HTTPServer):
    timeout = 600
    def handle_timeout(self): sys.exit()
try: server = Server(("127.0.0.1", port), Answer)
except OSError: sys.exit()  # The one of the last run still answers.
while True: server.handle_request()
