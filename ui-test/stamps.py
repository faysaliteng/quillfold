"""A time stamp server for the tests, which also tells whether certificates were withdrawn, on this computer only. Usage: stamps.py folder port openssl. Ends by itself after ten quiet minutes."""
import datetime, http.server, subprocess, sys
from cryptography import x509
from cryptography.x509 import ocsp
from cryptography.hazmat.primitives import hashes, serialization
folder, port, openssl = sys.argv[1], int(sys.argv[2]), sys.argv[3]

def about(who, ask):
    """What the office says about a certificate. The one called “revoked” was withdrawn an hour ago."""
    pem = lambda f: x509.load_pem_x509_certificate(open(f"{folder}/{f}.pem", "rb").read()); q = ocsp.load_der_ocsp_request(ask); c = pem(who)
    if q.serial_number != c.serial_number: return b"\x30\x03\x0a\x01\x06"  # Not one of ours.
    now = datetime.datetime.now(datetime.timezone.utc); gone = who == "revoked"
    b = ocsp.OCSPResponseBuilder().add_response(c, pem("office"), hashes.SHA1(), ocsp.OCSPCertStatus.REVOKED if gone else ocsp.OCSPCertStatus.GOOD, now, now + datetime.timedelta(1), now - datetime.timedelta(hours=1) if gone else None, None)
    b = b.responder_id(ocsp.OCSPResponderEncoding.NAME, pem("office")).add_extension(q.extensions.get_extension_for_class(x509.OCSPNonce).value, False)
    return b.sign(serialization.load_pem_private_key(open(f"{folder}/office.key", "rb").read(), None), hashes.SHA256()).public_bytes(serialization.Encoding.DER)

class Answer(http.server.BaseHTTPRequestHandler):
    def note(self): open(f"{folder}/asked.txt", "a").write(self.path + "\n")
    def do_GET(self):
        self.note(); out = open(f"{folder}/top.crl", "rb").read() if self.path == "/top.crl" else b""
        self.send_response(200 if out else 404); self.send_header("Content-Length", str(len(out))); self.end_headers(); self.wfile.write(out)
    def do_POST(self):
        ask = self.rfile.read(int(self.headers["Content-Length"])); self.note()
        if self.path.startswith("/ocsp/"): out = about(self.path[6:], ask)
        elif self.path == "/broken": out = b"<html>This is no time stamp</html>"
        elif self.path == "/other":  # a stamp for something else than what was asked
            out = open(f"{folder}/other.tsr", "rb").read()
        else:
            open(f"{folder}/ask.tsq", "wb").write(ask)
            subprocess.run([openssl, "ts", "-reply", "-config", "clock.cnf" if self.path == "/clock" else "stamps.cnf", "-queryfile", "ask.tsq", "-out", "answer.tsr"], cwd=folder, capture_output=True)
            out = open(f"{folder}/answer.tsr", "rb").read()
        self.send_response(500 if self.path == "/fails" or self.path.startswith("/silent/") else 200)
        self.send_header("Content-Type", "application/timestamp-reply"); self.send_header("Content-Length", str(len(out))); self.end_headers(); self.wfile.write(out)
    def log_message(self, *a): pass

class Server(http.server.HTTPServer):
    timeout = 600
    def handle_timeout(self): sys.exit()
try: server = Server(("127.0.0.1", port), Answer)
except OSError: sys.exit()  # The one of the last run still answers.
while True: server.handle_request()
