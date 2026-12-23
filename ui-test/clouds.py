"""Plays the cloud services for cloud.py, on this computer only. Each client ID gets a world of its own, so that cases can run
side by side. The ID says how signing in goes, and the names of the files say what goes wrong with them.
Ends by itself after a quiet hour. Usage: clouds.py folder port sample.pdf"""
import base64, hashlib, http.server, json, re, sys, threading, time
from pathlib import Path
from urllib.parse import parse_qs, quote, unquote, urlsplit

D, PORT, PDF = Path(sys.argv[1]), int(sys.argv[2]), Path(sys.argv[3]).read_bytes()
LOCK, WORLDS, CHOSEN = threading.RLock(), {}, set()
NOW = "2026-12-22T10:00:00Z"
NAMES = ["Contract.pdf", "Changed.pdf", "Same moment.pdf", "No room.pdf", "Not allowed.pdf", "Locked.pdf", "Breaks off.pdf", "Slow.pdf", "Asks for a pause.pdf", "চুক্তি ২০২৬.pdf", "CON.pdf", "a:b?.pdf", "Twice.pdf", "Twice.pdf", "Photo.jpg", "Notes.txt"]

class File:
    def __init__(self, world, name, folder, data=PDF, by="Omar Sample"):
        world.count += 1
        self.id, self.name, self.folder, self.data, self.by, self.version, self.held = f"f{world.count}", name, folder, data, by, 1, None
        self.older = []
    def put(self, data, by="Omar Sample"):
        self.older.append((self.version, self.data, self.by)); self.data, self.by, self.version = data, by, self.version + 1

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
    def cutting(self):
        """In some worlds things go wrong when a document is to be saved."""
        if self.mode in ("offline", "withdrawn") and self.token == 1: self.cut = True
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
        if q.get("trigger_onepick"): back += "&picked_file_ids=f1,f3"; CHOSEN.add(q["client_id"])
        self.say(302, head=[("Location", f"{q['redirect_uri']}{'' if urlsplit(q['redirect_uri']).path else '/'}?{back}")])
    def tokens(self, scope):
        f = self.form; client = f["client_id"]
        with LOCK:
            if f["grant_type"] == "authorization_code":
                who, proof = json.loads(base64.urlsafe_b64decode(f["code"]))
                if who != client or proof and base64.urlsafe_b64encode(hashlib.sha256(f["code_verifier"].encode()).digest()).decode().rstrip("=") != proof: return self.say(400, {"error": "invalid_grant"})
                w = WORLDS.get(client)
                if not w: w = WORLDS[client] = World(client)
                w.cut = False
            else:
                w = WORLDS[client]
                if w.mode == "withdrawn" or f["refresh_token"] != f"REFRESH-{client}-{w.token}": return self.say(400, {"error": "invalid_grant"})
            w.token += 1; n = f"{client}-{w.token}"
        card = base64.urlsafe_b64encode(json.dumps({"oid": "1", "tid": "2", "preferred_username": "omar@example.org"}).encode()).decode().rstrip("=")
        self.say(200, {"access_token": f"ACCESS-{n}", "refresh_token": f"REFRESH-{n}", "expires_in": 3600, "scope": scope, "id_token": f"e30.{card}.x"})
    def world(self, saves=False):
        """The world of this permission, if it still counts."""
        name, _, n = self.pass_.removeprefix("ACCESS-").rpartition("-"); w = WORLDS.get(name)
        if w and saves: w.cutting()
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
        w = a.world(p.endswith("createUploadSession"))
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
            if f.name == "Slow.pdf": LOCK.release(); time.sleep(5); LOCK.acquire()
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
    a.say(200, body=f.data, kind="application/pdf")

# ---- Google Drive

def google_door(a): a.page() if a.at.endswith("/auth") else a.tokens("https://www.googleapis.com/auth/drive.file") if a.at == "/token" else a.say(200, {})
def no(a, status, why): a.say(status, {"error": {"code": status, "errors": [{"reason": why}], "message": "words of the service"}})
def rev(n, by): return {"id": f"r{n}", "modifiedTime": f"2026-12-22T10:00:{n:02}.000Z", "lastModifyingUser": {"displayName": by}}
def paper(f): return {**rev(f.version, f.by), "id": f.id, "name": f.name, "mimeType": "application/pdf", "size": str(len(f.data)), "headRevisionId": f"r{f.version}", "parents": [f.folder], "md5Checksum": hashlib.md5(f.data).hexdigest()}
def google(a):
    p = a.at
    if p.startswith("/session/"): return google_up(a)
    with LOCK:
        w = a.world(p.startswith("/upload/") and a.command == "PATCH")
        if not w: return no(a, 401, "authError")
        if w.cut: return a.drop()
        # Only what was chosen, or made by this app, can be seen.
        seen = lambda f: w.client in CHOSEN and f.name in ("Contract.pdf", "Same moment.pdf") or getattr(f, "made", False)
        if p == "/drive/v3/about": return a.say(200, {"user": {"permissionId": "1", "emailAddress": "omar@example.org"}})
        if p == "/drive/v3/files":
            q = a.q["q"]; files = [f for f in w.files if seen(f)]
            if m := re.search(r"name contains '(.*)'$", q): files = [f for f in files if m[1].lower() in f.name.lower()]
            if m := re.search(r"name = '(.*?)' and", q): files = [f for f in files if f.name == m[1]]
            return a.say(200, {"files": [paper(f) for f in files]})
        if a.command in ("PATCH", "POST"):
            what = json.loads(a.body or b"{}"); f = w.find(p.rsplit("/", 1)[1])
            key = f"up{len(w.uploads)}"; w.uploads[key] = {"file": f and f.id, "new": what.get("name"), "folder": (what.get("parents") or [None])[0], "data": b""}
            return a.say(200, {}, [("Location", f"https://www.googleapis.com/session/{quote(w.client)}/{key}?upload_id=SIGNED")])
        parts = p.removeprefix("/drive/v3/files/").split("/"); f = w.find(parts[0])
        if not f: return no(a, 404, "notFound")
        all_ = [*f.older, (f.version, f.data, f.by)]
        if parts[1:] == ["revisions"]: return a.say(200, {"revisions": [rev(n, by) for n, _, by in all_]})
        if parts[1:]: return a.say(200, body=next(d for n, d, _ in all_ if f"r{n}" == parts[2]), kind="application/pdf")
        a.say(200, paper(f))
def google_up(a):
    if a.pass_: return no(a, 400, "the permission does not belong here")
    _, _, client, key = a.at.split("/"); w = WORLDS[unquote(client)]; u = w.uploads.get(key)
    if not u: return no(a, 404, "notFound")
    if a.command == "DELETE": w.uploads[key] = None; return a.say(204)
    more = lambda: a.say(308, head=[("Range", f"bytes=0-{len(u['data']) - 1}")] if u["data"] else [])
    with LOCK:
        if a.headers["Content-Range"].startswith("bytes */"): return more()
        u["data"] += a.body
        if len(u["data"]) < int(a.headers["Content-Range"].rsplit("/", 1)[1]): return more()
        w.uploads[key] = None; f = w.find(u["file"])
        if f:
            # Somebody else is faster by a moment, too late for the app to see it before.
            if f.name == "Same moment.pdf": f.put(PDF + b"\n% by Rita", "Rita Sample")
            f.put(u["data"])
        else: f = File(w, u["new"], u["folder"], u["data"]); f.made = True; w.files.append(f)
        w.keep(f); a.say(200, paper(f))

# ---- Dropbox

def dropbox_door(a): a.page()
def paper2(w, f, path):
    whole = hashlib.sha256(b"".join(hashlib.sha256(f.data[i:i + (4 << 20)]).digest() for i in range(0, len(f.data), 4 << 20))).hexdigest()
    return {".tag": "file", "id": f"id:{f.id}", "name": f.name, "path_lower": f"{path}/{f.name}".lower(), "path_display": f"{path}/{f.name}", "rev": f"{f.version:09x}", "size": len(f.data), "server_modified": NOW, "content_hash": whole}
PATHS = {"": "home", "/reports": "inner", "/many files": "many", "/empty": "empty"}
def dropbox(a):
    if a.at == "/oauth2/token": return a.tokens("files.content.write")
    what = a.at.removeprefix("/2/"); arg = json.loads(a.headers.get("Dropbox-API-Arg") or a.body or b"null") or {}
    bad = lambda s, status=409: a.say(status, {"error_summary": s, "error": {}})
    with LOCK:
        w = a.world(what == "files/upload")
        if not w: return bad("expired_access_token/.", 401)
        if w.cut: return a.drop()
        where = {v: k for k, v in PATHS.items()}; show = lambda f: paper2(w, f, where[f.folder])
        if what == "users/get_current_account": return a.say(200, {"account_id": "dbid:1", "email": "omar@example.org"})
        if what == "auth/token/revoke": return a.say(200)
        if what == "files/list_folder":
            here = PATHS[arg["path"].lower()]
            return a.say(200, {"has_more": False, "cursor": "x", "entries": [show(f) for f in w.in_(here)] + [{".tag": "folder", "id": f"id:{i}", "name": n, "path_lower": f"{arg['path']}/{n}".lower(), "path_display": f"{arg['path']}/{n}"} for i, n in w.folders[here]]})
        if what == "files/search_v2": return a.say(200, {"has_more": False, "matches": [{"metadata": {".tag": "metadata", "metadata": show(f)}} for f in w.files if arg["query"].lower() in f.name.lower() and f.name.endswith(".pdf")]})
        if what == "files/get_metadata":
            f = w.find(arg["path"].removeprefix("id:")); w.last = f or w.__dict__.get("last"); return a.say(200, show(f)) if f else bad("path/not_found/.")
        if what == "files/download": return a.say(200, body=w.last.data, kind="application/pdf")
        if what == "files/upload":
            folder, name = arg["path"].rsplit("/", 1); f = next((f for f in w.in_(PATHS[folder.lower()]) if f.name.lower() == name.lower()), None)
            if name.lower() == "no room.pdf": return bad("path/insufficient_space/.")
            if name.lower() == "changed.pdf" and arg["mode"][".tag"] == "update" and w.once("changed"): f.put(PDF + b"\n% by Rita", "Rita Sample")
            if arg["mode"][".tag"] == "add":
                if f: return bad("path/conflict/file/.")
                f = File(w, name, PATHS[folder.lower()], a.body); w.files.append(f)
            elif not f or arg["mode"]["update"] != f"{f.version:09x}": return bad("path/conflict/file/.")
            else: f.put(a.body)
            w.keep(f); return a.say(200, show(f))
        bad("other/.")

# ---- Box

def crate(f): return {"type": "file", "id": f.id, "name": f.name, "etag": str(f.version), "size": len(f.data), "sha1": hashlib.sha1(f.data).hexdigest(), "modified_at": NOW, "modified_by": {"name": f.by}, "parent": {"id": "0" if f.folder == "home" else f.folder}}
def box_door(a): a.page()
def box(a):
    bad = lambda status, code: a.say(status, {"type": "error", "status": status, "code": code})
    if a.at == "/oauth2/token": return a.tokens("root_readwrite") if a.form.get("client_secret") == "made-up" else a.say(400, {"error": "invalid_client"})
    if a.at == "/oauth2/revoke": return a.say(200, {})
    if a.host == "dl.boxcloud.com": return bad(400, "a permission in the wrong place") if a.pass_ else a.say(200, body=WORLDS[a.q["w"]].find(a.at[1:]).data, kind="application/pdf")
    with LOCK:
        w = a.world(a.command == "POST"); p = a.at.removeprefix("/api").removeprefix("/2.0")
        if not w: return bad(401, "unauthorized")
        if w.cut: return a.drop()
        if p == "/users/me": return a.say(200, {"id": "1", "login": "omar@example.org"})
        if p == "/search": rows = [crate(f) for f in w.files if a.q["query"].lower() in f.name.lower() and f.name.endswith(".pdf")]
        elif m := re.fullmatch("/folders/([^/]+)/items", p):
            here = "home" if m[1] == "0" else m[1]; rows = [{"type": "folder", "id": i, "name": n} for i, n in w.folders[here]] + [crate(f) for f in w.in_(here)]
        else: rows = None
        if rows is not None: at, n = int(a.q["offset"]), int(a.q["limit"]); return a.say(200, {"total_count": len(rows), "entries": rows[at:at + n]})
        f = w.find(p.split("/")[2])
        if a.command == "GET":
            if not f: return bad(404, "not_found")
            return a.say(302, head=[("Location", f"https://dl.boxcloud.com/{f.id}?w={w.client}")]) if p.endswith("/content") else a.say(200, crate(f))
        line = b"--" + a.headers["Content-Type"].split("boundary=")[1].encode(); _, about, data, _ = a.body.split(line)
        about = json.loads(about.split(b"\r\n\r\n", 1)[1]); data = data.split(b"\r\n\r\n", 1)[1][:-2]
        if p == "/files/content":
            here = "home" if about["parent"]["id"] == "0" else about["parent"]["id"]
            if any(x.name.lower() == about["name"].lower() for x in w.in_(here)): return bad(409, "item_name_in_use")
            f = File(w, about["name"], here, data); w.files.append(f)
        else:
            if f.name == "No room.pdf": return bad(403, "storage_limit_exceeded")
            if f.name == "Changed.pdf" and w.once("changed"): f.put(PDF + b"\n% by Rita", "Rita Sample")
            if a.headers["If-Match"] != str(f.version): return bad(412, "precondition_failed")
            f.put(data)
        w.keep(f); a.say(201, {"total_count": 1, "entries": [crate(f)]})

# ---- DocuSign and Foxit eSign. What the subject says is what the people do: "finished", "declined"; "full" is refused by the service.

class Post:
    def __init__(self, id, asked): self.id, self.asked, self.status = id, asked, "draft"
def noted(w, name, v): (w.place / name).write_text(json.dumps(v))
def docusign_door(a):
    if a.at == "/oauth/auth": return a.page()
    if a.at == "/oauth/token": return a.tokens("signature extended")
    if a.at == "/oauth/userinfo": return a.say(200, {"sub": "1", "email": "omar@example.org", "accounts": [{"account_id": "A", "is_default": True, "base_uri": "https://eu.docusign.net"}]})
def docusign(a):
    p = a.at.removeprefix("/restapi/v2.1/accounts/A")
    with LOCK:
        w = a.world()
        if not w: return a.say(401, {"errorCode": "USER_AUTHENTICATION_FAILED"})
        if not hasattr(w, "post"): w.post = []
        def envelope(e):
            r = e.asked["recipients"]; signers = []
            for n, s in enumerate(r["signers"]):
                state = {"completed": "completed", "declined": "declined" if n == 0 else "created"}.get(e.status, "delivered" if n == 0 else "created")
                signers.append({"recipientId": s["recipientId"], "name": s["name"], "email": s["email"], "status": state, "signedDateTime": NOW, "deliveredDateTime": NOW, "declinedReason": "Wrong date" if state == "declined" else ""})
            return {"envelopeId": e.id, "emailSubject": e.asked["emailSubject"], "status": e.status, "sentDateTime": NOW, "recipients": {"signers": signers, "carbonCopies": [{**c, "status": "created"} for c in r.get("carbonCopies", [])]}}
        if p == "/envelopes" and a.command == "POST":
            v = json.loads(a.body)
            if "full" in v["emailSubject"]: return a.say(400, {"errorCode": "ENVELOPE_ALLOWANCE_EXCEEDED", "message": "words of the service"})
            e = Post(f"E{len(w.post) + 1}", v); w.post.append(e); return a.say(201, {"envelopeId": e.id, "status": "created"})
        if p == "/envelopes": return a.say(200, {"envelopes": [envelope(e) for e in reversed(w.post) if e.status != "draft"]})
        m = re.fullmatch("/envelopes/([^/]+)(/documents/combined)?", p); e = m and next((e for e in w.post if e.id == m[1]), None)
        if not e: return a.say(404, {"errorCode": "ENVELOPE_DOES_NOT_EXIST"})
        if m[2]: return a.say(200, body=PDF, kind="application/pdf")
        if a.command == "PUT":
            v = json.loads(a.body)
            if v["status"] == "sent": e.status = "completed" if "finished" in e.asked["emailSubject"] else "declined" if "declined" in e.asked["emailSubject"] else "sent"; noted(w, "sent.json", e.asked)
            else: e.status = v["status"]; noted(w, "back.json", v)
        a.say(200, envelope(e))
WIDE = 4 / 3  # So many pixels are a point here. The guide does not say it, so the app has to find out.
def esign(a):
    p = a.at.removeprefix("/api/")
    with LOCK:
        if p == "oauth2/access_token":
            c = a.form["client_id"]
            if a.form["client_secret"] != "made-up": return a.say(401, {"error": "invalid_client"})
            w = WORLDS.get(c)
            if not w: w = WORLDS[c] = World(c)
            w.token += 1; return a.say(200, {"access_token": f"ACCESS-{c}-{w.token}", "expires_in": 31536000})
        w = a.world()
        if not w: return a.say(401, {"error": "invalid_token"})
        if not hasattr(w, "post"): w.post = []
        v = json.loads(a.body) if a.body else {}
        def folder(e):
            b = e.asked; pages = reader_pages()
            fields = [{"documentPageNumber": f["pageNumber"], "coordinateXRatio": f["x"] / WIDE / pages[f["pageNumber"] - 1][0], "coordinateYRatio": f["y"] / WIDE / pages[f["pageNumber"] - 1][1], "elementWidthRatio": f["width"] / WIDE / pages[f["pageNumber"] - 1][0], "elementHeightRatio": f["height"] / WIDE / pages[f["pageNumber"] - 1][1]} for f in b["fields"]]
            people = [{"partyId": 20 + n, "partySequence": n + 1, "contractPermissions": q["permission"], "partyDetails": {"firstName": q["firstName"], "lastName": q["lastName"], "emailId": q["emailId"]}} for n, q in enumerate(b["parties"])]
            return {"result": "success", "folder": {"folderId": e.id, "folderName": b["folderName"], "folderStatus": e.status, "folderSentDate": 1766397600000, "folderRecipientParties": people}, "allFields": fields, "Folder History": []}
        if p == "folders/createfolder": e = Post(179 + len(w.post), v); e.status = "DRAFT"; w.post.append(e); return a.say(200, folder(e))
        if p == "folders/getAllFolderIdsByStatus": return a.say(200, {"result": "success", "allFolderIds": [e.id for e in w.post if e.status != "DRAFT"]})
        ids = v.get("folderIds") or [v.get("folderId") or a.q.get("folderId")]; e = next((e for e in w.post if str(e.id) == str(ids[0])), None)
        if not e: return a.say(200, {"result": "error", "error_description": "no such folder"})
        if p == "folders/myfolder": return a.say(200, folder(e))
        if p == "folders/sendDraftFolder": e.status = "EXECUTED" if "finished" in e.asked["folderName"] else "SHARED"; noted(w, "sent.json", e.asked)
        elif p == "folders/delete": w.post.remove(e)
        elif p == "folders/cancelFolder": e.status = "CANCELLED"; noted(w, "back.json", v)
        elif p == "folders/document/download": return a.say(200, body=PDF, kind="application/pdf")
        a.say(200, {"result": "success"})
def reader_pages():
    """How large the pages of the sample are, as they are seen."""
    global SIZES
    if not SIZES:
        import io, pypdf
        for q in pypdf.PdfReader(io.BytesIO(PDF)).pages: b = q.cropbox; s = (float(b.width), float(b.height)); SIZES.append(s[::-1] if q.rotation % 180 else s)
    return SIZES
SIZES = []

HOSTS = {r"login\.microsoftonline\.com": login, r"graph\.microsoft\.com": graph, r"up\.example": up, r"down\.example": down,
    r"accounts\.google\.com|oauth2\.googleapis\.com": google_door, r"www\.googleapis\.com": google,
    r"www\.dropbox\.com": dropbox_door, r"(api|content)\.dropboxapi\.com": dropbox,
    r"account\.box\.com": box_door, r"(api|upload)\.box\.com|dl\.boxcloud\.com": box,
    r"account-d\.docusign\.com": docusign_door, r"eu\.docusign\.net": docusign, r"eu1\.foxitesign\.foxit\.com": esign}

class Server(http.server.ThreadingHTTPServer):
    daemon_threads, request_queue_size = True, 64
def quiet():
    while time.time() - Answer.last < 3600: time.sleep(20)
    server.shutdown()
try: server = Server(("127.0.0.1", PORT), Answer)
except OSError: sys.exit()  # The one of the last run still answers.
threading.Thread(target=quiet, daemon=True).start()
server.serve_forever()
