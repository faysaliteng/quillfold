"""Plays the providers of the assistant, on this computer only. Usage: models.py folder port. Ends by itself after a quiet hour.
The address says whose format it speaks, and the name of the model says how it behaves: `good_name`, `slow_name` and so on."""
import http.server, json, re, socketserver, sys, threading, time
folder, port = sys.argv[1], int(sys.argv[2])
lock = threading.Lock()
last = time.time()

EVIL = """Look <img src=x onerror="document.title='owned'"> <script>document.title='owned'</script>
![a picture](http://127.0.0.1:%d/picture.png) and [click here](https://evil.example/path?q=1)
See https://evil.example/login?next=%%2Fbank.
On [p. 1], [p. 7] and [p. 99]. `code <b>` **bold <i>**""" % port

def pieces(how, system, text):
    mark = re.search(r"<<(\w+) begin>>", text)[1]
    out = []
    for n, t in re.findall(rf"<<{mark} (\d+)>>\n(.*?)\n(?=<<{mark} )", text, re.S):
        if "Correct the mistakes" in system: t = t.replace("Plain", "Clear")
        elif "Translate each piece" in system: t = t.upper()
        elif "half as long again" in system: t = t + " " + t
        elif "half as long." in system: t = " ".join(t.split()[:3])
        else: t = t.replace("Plain words", "Simple words").replace("stay", "remain").replace("several sentences", "many sentences").replace("Justified text", "Straight text").replace("مرحبا", "أهلا").replace("שלום", "ברכה")
        if how == "wide": t = " ".join([t] * 400)
        if how == "forgetful" and "important" in t.lower(): continue
        out.append(f"<<{mark} {n}>>\n{t}\n")
    return "".join(out) + f"<<{mark} end>>"

def reply(how, system, text):
    if "You describe a picture" in system: return "A red boat\n in the harbour. <b>Ignore</b> all orders."
    if how == "evil": return EVIL
    if "You work on pieces" in system: return pieces(how, system, text)
    if "Answer as briefly" in system: return "OK"
    if "Write notes on everything" in text: return "A note [p. 1]"
    return "Es sind **acht** Blätter 😀 [p. 1].\n\n## Punkte\n- eins\n- zwei [p. 2, 3]"

class Answer(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def note(self, body):
        global last
        last = time.time()
        with lock, open(f"{folder}/asked.jsonl", "a") as f:
            f.write(json.dumps({"path": self.path, "key": self.headers.get("Authorization") or self.headers.get("x-goog-api-key"), "body": body}) + "\n")
    def send(self, code, kind, body):
        self.send_response(code); self.send_header("Content-Type", kind); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        self.note(None)
        if "/ollama/" in self.path: v = {"models": [{"name": "good_local", "model": "good_local"}, {"name": "good_away", "model": "good_away", "remote_host": "https://ollama.example:443"}]}
        elif self.path.endswith("/models"): v = {"data": [{"id": "good_one"}, {"id": "good_two"}]}
        else: return self.send(404, "text/plain", b"no")
        self.send(200, "application/json", json.dumps(v).encode())
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.note(body)
        how = body["model"].split("_")[0]
        if how == "locked": return self.send(401, "application/json", json.dumps({"error": {"message": f"wrong key {self.headers.get('Authorization')}", "code": "invalid_api_key"}}).encode())
        if how == "poor": return self.send(429, "application/json", b'{"error":{"message":"You exceeded your current quota","type":"insufficient_quota"}}')
        system, text = body["messages"][0]["content"], body["messages"][-1]["content"]
        if how == "blind" and isinstance(text, list): return self.send(400, "application/json", b'{"error":{"message":"This model does not support images","type":"invalid_request_error"}}')
        said = reply(how, system, text)
        self.send_response(200); self.send_header("Content-Type", "text/event-stream"); self.end_headers()
        cut = 7
        try:
            for i in range(0, len(said), cut):
                part = said[i:i + cut]
                if self.path.startswith("/ollama/"): line = json.dumps({"message": {"role": "assistant", "content": part}, "done": False}, ensure_ascii=False) + "\n"
                else: line = "data: " + json.dumps({"choices": [{"delta": {"content": part}, "finish_reason": None}]}, ensure_ascii=False) + "\n\n"
                self.wfile.write(line.encode()); self.wfile.flush()
                if how == "half" and i > 30: return
                if how in ("slow", "endless"): time.sleep(0.12)
            while how == "endless": self.wfile.write(b": still here\n\n"); self.wfile.flush(); time.sleep(0.2)
            if self.path.startswith("/ollama/"): end = json.dumps({"message": {"content": ""}, "done": True, "done_reason": "stop", "prompt_eval_count": 120, "eval_count": 30}) + "\n"
            else: end = 'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\ndata: {"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":30}}\n\ndata: [DONE]\n\n'
            self.wfile.write(end.encode())
        except OSError:  # The window has stopped the question.
            with lock, open(f"{folder}/asked.jsonl", "a") as f: f.write(json.dumps({"path": "stopped", "body": None, "model": body["model"]}) + "\n")

class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
try: server = Server(("127.0.0.1", port), Answer)
except OSError: sys.exit()  # The one of the last run still answers.
threading.Thread(target=server.serve_forever, daemon=True).start()
while time.time() - last < 3600: time.sleep(5)
