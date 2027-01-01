#!/usr/bin/env python3
"""The Claude half's key broker (docs/design/next/accept-ec2.md, section 2.2): the one process on
the throwaway machine that holds the Anthropic key. It runs as a user of its own (`wrbroker`),
started by root, who hands it the key on its standard input; the key is then in this process's
memory only (never a file, an argument or a variable of its environment), which another user's
process cannot read.

Claude Code, run as the rig's user, is pointed at it on loopback with a placeholder key. It
accepts `POST /v1/messages` and `POST /v1/messages/count_tokens` alone, each naming the run's one
model (with no query, or the `beta=true` the SDK's beta client adds), and at most MAX of them in
all; it drops every authorization header it is sent, adds the
key's own, and forwards the request over https to api.anthropic.com, which the firewall lets this
user alone reach. Anything else is refused with its own answer, 403 `Refused by the accept
broker: REASON`. The tool commands the model runs can reach this port too: what they can do is
spend, within the count, never read the key.

It logs each request's reason code (forwarded, or why refused) and byte counts, never a byte of a
body or of a header. Standard library only.

    broker.py PORT MAX < key
"""

import http.client
import http.server
import json
import os
import re
import socketserver
import ssl
import sys
import threading
import time

# The one upstream and the one model: fixed here, not taken from anywhere.
UPSTREAM = ("api.anthropic.com", 443)
MODEL = "claude-haiku-5-5"
PATHS = ("/v1/messages", "/v1/messages/count_tokens")
# The only query either may carry: none, or the one the SDK's beta client adds.
QUERIES = ("", "beta=true")
# A request body larger than this is refused (the Messages API's own limit is 32 MB).
MAX_BODY = 32 << 20
# Never forwarded: anything that carries a credential, and what describes this one connection.
DROPPED = {
    "authorization", "proxy-authorization", "x-api-key", "cookie",
    "host", "content-length", "connection", "keep-alive", "proxy-connection", "transfer-encoding",
    "te", "trailer", "upgrade", "expect",
}
# Of the upstream's answer, only what Claude Code needs comes back: the body's framing and type
# (content-type, content-length, content-encoding), the request's id its error lines name
# (request-id), and what the SDK's retry reads (retry-after, retry-after-ms, x-should-retry).
# Nothing else, so nothing of the account (the organization's id) reaches the rig's user.
ANSWER = {"content-type", "content-length", "content-encoding", "request-id", "retry-after", "retry-after-ms",
          "x-should-retry"}
# Before a request is whole: at most this many connections at once (the next is refused), and a
# connection that sends nothing for this many seconds is ended.
MAX_CONNECTIONS = 8
TIMEOUT = 60


def log(*parts):
    print(time.strftime("%H:%M:%S"), *parts, flush=True)


class Broker:
    def __init__(self, key, limit, context):
        self.key = key
        self.limit = limit
        self.context = context
        self.count = 0
        self.lock = threading.Lock()
        self.slots = threading.BoundedSemaphore(MAX_CONNECTIONS)

    def take(self):
        """One more forwarded request, or None past the run's count."""
        with self.lock:
            if self.count >= self.limit:
                return None
            self.count += 1
            return self.count


def strict_json(body):
    """The body's one reading, or ValueError: UTF-8 (no byte-order mark), no constant JSON does not
    have (NaN, Infinity), and no key repeated in any object at any depth (Python keeps the last of
    two, another parser may keep the first). What passes is read the same by any parser, so the
    bytes checked are forwarded as they are, not a serialization of them: Claude Code's request
    reaches Anthropic unchanged."""

    def pairs(items):
        if len({k for k, _ in items}) != len(items):
            raise ValueError("a key repeated")
        return dict(items)

    def constant(_):
        raise ValueError("not a JSON constant")

    return json.loads(body.decode("utf-8"), object_pairs_hook=pairs, parse_constant=constant)


def refusal(reason):
    """The broker's own answer to a request it refuses."""
    return json.dumps({"type": "error", "error": {
        "type": "permission_error", "message": "Refused by the accept broker: " + reason}}).encode()


def handler(broker):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        server_version = "accept-broker"
        sys_version = ""
        timeout = TIMEOUT

        def handle(self):
            # The connections' bound, before anything is read.
            if not broker.slots.acquire(blocking=False):
                body = refusal("busy")
                log("refused", "busy")
                try:
                    self.wfile.write(b"HTTP/1.1 503 Busy\r\ncontent-type: application/json\r\ncontent-length: %d\r\n"
                                     b"connection: close\r\n\r\n%s" % (len(body), body))
                except OSError:
                    pass
                return
            try:
                super().handle()
            finally:
                broker.slots.release()

        def log_error(self, fmt, *_):
            # The standard library's own errors: a connection that stopped sending, or one this
            # handler cannot read. Its words and arguments are never logged.
            log("refused", "timeout" if fmt.startswith("Request timed out") else "bad-request")

        def send_error(self, code, message=None, explain=None):
            # A request line or headers the standard library refused: the broker's own answer,
            # framed as HTTP/1.1 whatever the request said it was.
            self.request_version = self.protocol_version
            self.refuse("bad-request", code if 400 <= code < 600 else 400)

        def __getattr__(self, name):
            # Every method but POST (the standard library looks for do_<METHOD>).
            if name.startswith("do_"):
                return self.refuse_other
            raise AttributeError(name)

        def log_message(self, *_):
            # The request line is never logged: reason codes and counts only.
            pass

        def refuse(self, reason, status=403):
            body = refusal(reason)
            self.close_connection = True
            log("refused", reason)
            try:
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(body)))
                self.send_header("connection", "close")
                self.end_headers()
                self.wfile.write(body)
            except OSError:
                pass

        def do_POST(self):
            path, _, query = self.path.partition("?")
            if path not in PATHS or query not in QUERIES:
                return self.refuse("path")
            if self.headers.get("transfer-encoding") or self.headers.get("content-length") is None:
                return self.refuse("no-length", 411)
            try:
                size = int(self.headers["content-length"])
            except ValueError:
                return self.refuse("bad-length", 400)
            if size < 0 or size > MAX_BODY:
                return self.refuse("too-large", 413)
            body = self.rfile.read(size)
            if len(body) != size:
                return self.refuse("short-body", 400)
            try:
                asked = strict_json(body)
            except (ValueError, RecursionError):
                return self.refuse("not-json", 400)
            if not isinstance(asked, dict) or asked.get("model") != MODEL:
                return self.refuse("model")
            n = broker.take()
            if n is None:
                return self.refuse("count")
            self.forward(n, path, body)

        def forward(self, n, path, body):
            headers = {}
            dropped = {h.strip().lower() for h in self.headers.get("connection", "").split(",")}
            for k, v in self.headers.items():
                k = k.lower()
                if k in DROPPED or k in dropped:
                    continue
                headers[k] = v
            headers["host"] = UPSTREAM[0]
            headers["x-api-key"] = broker.key
            headers["content-length"] = str(len(body))
            self.close_connection = True
            up = http.client.HTTPSConnection(UPSTREAM[0], UPSTREAM[1], context=broker.context, timeout=600)
            sent = False
            down = 0
            try:
                up.request("POST", self.path, body=body, headers=headers)
                r = up.getresponse()
                self.send_response(r.status)
                length = None
                for k, v in r.getheaders():
                    lk = k.lower()
                    if lk not in ANSWER:
                        continue
                    if lk == "content-length":
                        length = v
                    self.send_header(k, v)
                self.send_header("connection", "close")
                self.end_headers()
                sent = True
                while True:
                    chunk = r.read1(65536)
                    if not chunk:
                        break
                    down += len(chunk)
                    self.wfile.write(chunk)
                    self.wfile.flush()
                log("forwarded", "n=%d" % n, "path=%s" % ("count_tokens" if path.endswith("count_tokens") else "messages"),
                    "status=%d" % r.status, "up=%d" % len(body), "down=%d" % down, "length=%s" % ("set" if length else "none"))
            except (OSError, http.client.HTTPException, ssl.SSLError) as e:
                log("error", "n=%d" % n, "upstream", type(e).__name__, "up=%d" % len(body), "down=%d" % down)
                if not sent:
                    try:
                        self.send_response(502)
                        self.send_header("content-length", "0")
                        self.send_header("connection", "close")
                        self.end_headers()
                    except OSError:
                        pass
            finally:
                up.close()

        def refuse_other(self):
            self.refuse("method")

    return Handler


def read_key():
    raw = sys.stdin.buffer.read(4096)
    os.close(0)
    key = raw.decode("ascii", "replace").rstrip("\n")
    if not re.fullmatch(r"[A-Za-z0-9_\-]{20,400}", key):
        sys.exit("broker: no key on standard input")
    return key


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def server_bind(self):
        """HTTPServer's asks the resolver for the name of its address, which nothing here uses: a
        slow resolver would keep the broker from listening for longer than run.sh waits."""
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


def serve(port, limit, context):
    key = read_key()
    server = Server(("127.0.0.1", port), handler(Broker(key, limit, context)))
    log("listening model %s, at most %d requests" % (MODEL, limit))
    server.serve_forever()


def main():
    if len(sys.argv) != 3 or not sys.argv[1].isdigit() or not sys.argv[2].isdigit():
        sys.exit("usage: broker.py PORT MAX < key")
    serve(int(sys.argv[1]), int(sys.argv[2]), ssl.create_default_context())


if __name__ == "__main__":
    main()
