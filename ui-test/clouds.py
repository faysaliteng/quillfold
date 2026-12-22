"""Plays the cloud services for cloud.py, on this computer only. Each client ID gets a world of its own, so that cases can run
side by side. The ID says how signing in goes, and the names of the files say what goes wrong with them.
Ends by itself after a quiet hour. Usage: clouds.py folder port sample.pdf"""
import base64, hashlib, http.server, json, re, sys, threading, time
from pathlib import Path
from urllib.parse import parse_qs, quote, unquote, urlsplit

D, PORT, PDF = Path(sys.argv[1]), int(sys.argv[2]), Path(sys.argv[3]).read_bytes()
LOCK, WORLDS = threading.RLock(), {}
NOW = "2026-12-22T10:00:00Z"
NAMES = ["Contract.pdf", "Changed.pdf", "No room.pdf", "Not allowed.pdf", "Locked.pdf", "Breaks off.pdf", "Slow.pdf", "Asks for a pause.pdf", "চুক্তি ২০২৬.pdf", "CON.pdf", "a:b?.pdf", "Twice.pdf", "Twice.pdf", "Photo.jpg", "Notes.txt"]

class File:
    def __init__(self, world, name, folder, data=PDF, by="Omar Sample"):
        world.count += 1
        self.id, self.name, self.folder, self.data, self.by, self.version, self.held = f"f{world.count}", name, folder, data, by, 1, None
    def put(self, data, by="Omar Sample"): self.data, self.by, self.version = data, by, self.version + 1

class World:
    """What one client ID sees. `mode` is the first word of the ID."""
    def __init__(self, client):
        self.client, self.mode, self.count, self.token, self.files, self.uploads, self.seen, self.cut = client, client.split("-")[0], 0, 0, [], {}, {}, False
        self.folders = {"home": [("inner", "Reports"), ("many", "Many files"), ("empty", "Empty")], "inner": [], "many": [], "empty": []}
        for n in NAMES: self.files.append(File(self, n, "home"))
        self.files.append(File(self, "Deep.pdf", "inner"))
        for i in range(1, 251): self.files.append(File(self, f"Page {i:03}.pdf", "many"))
        self.place = D / "saved" / client; self.place.mkdir(parents=True, exist_ok=True)
        for f in self.place.glob("*"): f.unlink()
    def once(self, key, times=1):
        self.seen[key] = self.seen.get(key, 0) + 1
        return self.seen[key] <= times
    def find(self, id): return next((f for f in self.files if f.id == id), None)
    def in_(self, folder): return [f for f in self.files if f.folder == folder]
    def keep(self, f): (self.place / f"{quote(f.name, safe=' ()')}.{f.id}").write_bytes(f.data)

class Answer(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    last = time.time()
    def log_message(self, *a): pass
    def say(self, status, v=None, head=(), body=None, kind="application/json"):
        body = body if body is not None else b"" if v is None else json.dumps(v).encode()
        self.send_response(status)
        for k, x in head: self.send_header(k, x)
        self.send_header("Content-Type", kind); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do(self):
        Answer.last = time.time()
        self.body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        u = urlsplit(self.path); self.host, _, at = u.path[1:].partition("/"); self.at = "/" + at
        first = lambda q: {k: v[0] for k, v in parse_qs(q, keep_blank_values=True).items()}
        self.q = first(u.query)
        self.form = first(self.body.decode("latin1")) if "form-urlencoded" in (self.headers.get("Content-Type") or "") else {}
        self.pass_ = (self.headers.get("Authorization") or "").removeprefix("Bearer ")
        # Every request, without what is secret in it. A secret in an address is a fault of the app.
        secret = " A SECRET IN THE ADDRESS" if re.search("ACCESS|REFRESH", self.path) else ""
        with LOCK, (D / "asked.txt").open("a") as f: f.write(f"{self.command} {self.host}{self.at}{secret}\n")
        if self.at == "/" and self.host == "quit": self.say(200, {}); return threading.Thread(target=server.shutdown).start()
        for host, f in HOSTS.items():
            if re.fullmatch(host, self.host): return f(self)
        self.say(404, {"error": "nobody plays this host"})
    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do
    def drop(self):
        """The network is gone: no answer at all."""
        self.close_connection = True; self.connection.close()

    # ---- Signing in, the same for all
    def page(self):
        q = self.q; mode = q["client_id"].split("-")[0]
        if mode == "nobody": return self.say(200, body=b"Sign in", kind="text/html")
        code = base64.urlsafe_b64encode(json.dumps([q["client_id"], q.get("code_challenge")]).encode()).decode()
        back = {"refused": f"error=access_denied&state={q['state']}", "forged": f"code={code}&state=forged"}.get(mode, f"code={code}&state={q['state']}")
        self.say(302, head=[("Location", f"{q['redirect_uri']}{'' if urlsplit(q['redirect_uri']).path else '/'}?{back}")])
    def tokens(self, scope):
        f = self.form; client = f["client_id"]
        with LOCK:
            if f["grant_type"] == "authorization_code":
                who, proof = json.loads(base64.urlsafe_b64decode(f["code"]))
                if who != client or base64.urlsafe_b64encode(hashlib.sha256(f["code_verifier"].encode()).digest()).decode().rstrip("=") != proof: return self.say(400, {"error": "invalid_grant"})
                w = WORLDS.get(client)
                if not w: w = WORLDS[client] = World(client)
                w.cut = False
            else:
                w = WORLDS[client]
                if w.mode == "withdrawn" or f["refresh_token"] != f"REFRESH-{client}-{w.token}": return self.say(400, {"error": "invalid_grant"})
            w.token += 1; n = f"{client}-{w.token}"
        card = base64.urlsafe_b64encode(json.dumps({"oid": "1", "tid": "2", "preferred_username": "omar@example.org"}).encode()).decode().rstrip("=")
        self.say(200, {"access_token": f"ACCESS-{n}", "refresh_token": f"REFRESH-{n}", "expires_in": 3600, "scope": scope, "id_token": f"e30.{card}.x"})
    def world(self):
        """The world of this permission, if it still counts."""
        name, _, n = self.pass_.removeprefix("ACCESS-").rpartition("-"); w = WORLDS.get(name)
        if not w or n != str(w.token) or w.cut and w.mode == "withdrawn": return None
        if w.mode == "ended" and w.once("ended", 3) is False and w.token == 1: return None
        return w

# ---- Microsoft

def login(a):
    if a.at.endswith("/authorize"): return a.page()
    if a.at.endswith("/token"): return a.tokens("openid Files.ReadWrite Files.ReadWrite.All Sites.Read.All")
def fault(a, status, code, head=()): a.say(status, {"error": {"code": code, "message": "words of the service"}}, head)
def quick(data):
    """The checksum of OneDrive: each byte goes 11 bits further round a circle of 160, and the length is mixed in at the end."""
    n = 0
    for i, b in enumerate(data): at = i * 11 % 160; n ^= (b << at) % (1 << 160) | b << at >> 160
    return base64.b64encode((n ^ (len(data) << 96)).to_bytes(20, "little")).decode()
def item(f):
    v = {"id": f.id, "name": f.name, "size": len(f.data), "file": {"hashes": {"quickXorHash": quick(f.data)}}, "cTag": f"c{f.version}", "lastModifiedDateTime": NOW, "lastModifiedBy": {"user": {"displayName": f.by}}, "parentReference": {"driveId": "D", "id": f.folder}}
    if f.held: v["publication"] = {"level": "checkout", "checkedOutBy": {"user": {"displayName": f.held}}}
    return v
def graph(a):
    p = a.at.removeprefix("/v1.0")
    with LOCK:
        w = a.world()
        if not w: return fault(a, 401, "InvalidAuthenticationToken")
        if w.cut: return a.drop()
        if p == "/me/drive": return a.say(200, {"id": "D"})
        if p == "/drives/D/root": return a.say(200, {"id": "home"})
        if p == "/me/followedSites": return a.say(200, {"value": [{"id": "example.org,1,2", "displayName": "Office"}]})
        if p == "/sites": return a.say(200, {"value": [{"id": "example.org,3,4", "displayName": f"Site about {a.q['search']}"}]})
        if re.fullmatch("/sites/[^/]+/drives", p): return a.say(200, {"value": [{"id": "D", "name": "Documents"}]})
        if m := re.fullmatch(r"/drives/D/root/search\(q='(.*)'\)", p):
            text = unquote(m[1]).replace("''", "'").lower(); return a.say(200, {"value": [item(f) for f in w.files if text in f.name.lower()]})
        if m := re.fullmatch("/drives/D/items/([^/:]+)/children", p):
            rows = [{"id": i, "name": n, "folder": {}, "parentReference": {"driveId": "D", "id": m[1]}} for i, n in w.folders[m[1]]] + [item(f) for f in w.in_(m[1])]
            at = int(a.q.get("$skiptoken", 0)); v = {"value": rows[at:at + 200]}
            if at + 200 < len(rows): v["@odata.nextLink"] = f"https://graph.microsoft.com{a.at}?$skiptoken={at + 200}"
            return a.say(200, v)
        if m := re.fullmatch("/drives/D/items/([^/:]+):/(.+):/createUploadSession", p):
            name = unquote(m[2])
            if any(f.name == name for f in w.in_(m[1])): return fault(a, 409, "nameAlreadyExists")
            return begin(a, w, {"new": name, "folder": m[1]})
        m = re.fullmatch("/drives/D/items/([^/:]+)(/.+)?", p); f = m and w.find(m[1])
        if not f: return fault(a, 404, "itemNotFound")
        way = m[2]
        if way is None: return a.say(200, item(f))
        if way == "/content": return a.say(302, head=[("Location", f"https://down.example/{quote(w.client)}/{f.id}?tempauth=SIGNED")])
        if way == "/checkout": f.held = "Omar Sample"; return a.say(204)
        if way in ("/checkin", "/discardCheckout"): f.held = None; return a.say(204)
        if way == "/createUploadSession":
            if f.name == "Not allowed.pdf": return fault(a, 403, "accessDenied")
            if f.name == "Locked.pdf": return fault(a, 423, "resourceLocked")
            if f.name == "Asks for a pause.pdf" and w.once("pause"): return fault(a, 429, "tooManyRequests", [("Retry-After", "2")])
            if f.name == "Changed.pdf" and w.once("changed"): f.put(PDF + b"\n% by Rita", "Rita Sample")
            if a.headers.get("If-Match") != f"c{f.version}": return fault(a, 412, "preconditionFailed")
            return begin(a, w, {"file": f.id})
        fault(a, 400, "invalidRequest")
def begin(a, w, what):
    key = f"up{len(w.uploads)}"; w.uploads[key] = {**what, "data": b""}
    a.say(200, {"uploadUrl": f"https://up.example/{quote(w.client)}/{key}?tempauth=SIGNED"})
def up(a):
    if a.pass_: return fault(a, 400, "the permission does not belong here")
    _, client, key = a.at.split("/"); w = WORLDS[unquote(client)]; u = w.uploads.get(key)
    if not u: return fault(a, 404, "itemNotFound")
    if a.command == "DELETE": w.uploads[key] = None; return a.say(204)
    if a.command == "GET": return a.say(200, {"nextExpectedRanges": [f"{len(u['data'])}-"]})
    f = w.find(u.get("file")); name = f.name if f else u["new"]
    if name.startswith("Slow"): time.sleep(5)
    with LOCK:
        if name == "No room.pdf": return fault(a, 507, "quotaLimitReached")
        first, _, all_ = map(int, re.split("[-/]", a.headers["Content-Range"].removeprefix("bytes ")))
        if name == "Breaks off.pdf" and w.once("break", 2): u["data"] = u["data"][:first] + a.body[:len(a.body) // 2]; return fault(a, 502, "badGateway")
        if first != len(u["data"]): return fault(a, 416, "invalidRange")
        u["data"] += a.body
        if len(u["data"]) < all_: return a.say(202, {"nextExpectedRanges": [f"{len(u['data'])}-"]})
        w.uploads[key] = None
        if f: f.put(u["data"])
        else: f = File(w, u["new"], u["folder"], u["data"]); w.files.append(f)
        w.keep(f); a.say(200, item(f))
def down(a):
    _, client, id = a.at.split("/"); w = WORLDS[unquote(client)]; f = w.find(id)
    if a.pass_ or not f: return a.say(403)
    if f.name.startswith("Slow"): time.sleep(5)
    # In some worlds things go wrong once a document is open.
    w.cut = w.mode in ("offline", "withdrawn")
    a.say(200, body=f.data, kind="application/pdf")

HOSTS = {r"login\.microsoftonline\.com": login, r"graph\.microsoft\.com": graph, r"up\.example": up, r"down\.example": down}

class Server(http.server.ThreadingHTTPServer):
    daemon_threads, request_queue_size = True, 64
def quiet():
    while time.time() - Answer.last < 3600: time.sleep(20)
    server.shutdown()
try: server = Server(("127.0.0.1", PORT), Answer)
except OSError: sys.exit()  # The one of the last run still answers.
threading.Thread(target=quiet, daemon=True).start()
server.serve_forever()
