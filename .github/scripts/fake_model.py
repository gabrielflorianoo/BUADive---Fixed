"""A model that knows what to answer, for the finished program. Thinks 0.3 s and writes like a real one."""
import http.server, json, sys, time, threading
LONG = "".join(f"{i}. Atenção: coração, maçã e “aspas” — linha {i} com um pouco mais de texto para ficar comprida.\n" for i in range(1, 10)) + "Fim."
def plan(*steps): return json.dumps({"thought": "Faço isso agora.", "steps": [{"tool": t, "args": a} for t, a in steps]}, ensure_ascii=False)
def click(name): return ("click", {"name": name})
def done(text): return ("done", {"summary": text})
def answer(system, prompt):
    if system.startswith("You are the eyes"):
        return json.dumps({"now": "The page.", "done": "yes", "missing": ""}) if "JSON" in system.split("Never")[0] or "decide" in system else "A page with a list."
    if system.startswith("You prepare the parts"): return ""
    goal = next((l for l in prompt.splitlines() if l.startswith(("USER GOAL:", "GOAL:"))), "")
    for n in range(7, 32):
        if f"run {n}" in goal and "ancele" in goal: return plan(click(f"More actions for run {n}"), click("Cancel run"), done(f"Cancelei o run {n}."))
        if f"run {n}" in goal and "ver" in goal: return plan(click("The app")) if "LAST RESULT" not in prompt else json.dumps({"done": f"Abri o run {n}."})
    if "nota" in goal: return plan(("type_text", {"name": "Note", "text": LONG}), done("Escrevi."))
    if "guardar" in goal: return plan(click("Save")) if "LAST RESULT" not in prompt else json.dumps({"done": "Guardei."})
    return json.dumps({"done": "Não sei fazer isso."})
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_HEAD(self): self.send_response(200); self.send_header("Content-Length", "0"); self.end_headers()
    do_GET = do_HEAD
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        m = body["messages"]; last = m[-1]["content"]; pictures = 0
        if isinstance(last, list): pictures = sum(p["type"] == "image_url" for p in last); last = last[0]["text"]
        system = m[0]["content"] if m[0]["role"] == "system" else ""
        text = answer(system, last)
        print(f"[ASKED] {time.time():.3f} {system[:24]!r} {len(last)} letters, {pictures} pictures -> {text[:90]!r}", flush=True)
        time.sleep(0.3)
        self.send_response(200); self.send_header("Content-Type", "text/event-stream"); self.send_header("Transfer-Encoding", "chunked"); self.end_headers()
        def send(s): b = s.encode(); self.wfile.write(f"{len(b):x}\r\n".encode() + b + b"\r\n"); self.wfile.flush()
        try:
            for i in range(0, max(len(text), 1), 6):
                send("data: " + json.dumps({"choices": [{"delta": {"content": text[i:i + 6]}}]}) + "\n\n"); time.sleep(0.012 if len(text) < 600 else 0.002)
            send("data: [DONE]\n\n"); self.wfile.write(b"0\r\n\r\n"); self.wfile.flush()
        except OSError: print("[ASKED] dropped", flush=True)
http.server.ThreadingHTTPServer(("127.0.0.1", 8099), H).serve_forever()
