#!/usr/bin/env python3
"""The throwaway machine's only way out for the rig's user (docs/design/next/accept.md, C):
an HTTP CONNECT proxy on 127.0.0.1 that opens a tunnel only to the hosts named on its command
line, on port 443, and refuses everything else with its own answer, `403 Refused by the
accept proxy`, which the run script's check tells apart from any other 403. It runs as a user
of its own, the only user the firewall lets out (setup.sh). Standard library only. It logs each
tunnel's allowed host and its bytes each way, and of a refusal its reason code alone (never
what was asked for); never a byte of what passes.

    proxy.py PORT HOST [HOST ...]
"""

import socket
import sys
import threading
import time


def log(*parts):
    print(time.strftime("%H:%M:%S"), *parts, flush=True)


def pipe(src, dst, count):
    try:
        while True:
            b = src.recv(65536)
            if not b:
                break
            count[0] += len(b)
            dst.sendall(b)
    except OSError:
        pass
    finally:
        for s in (src, dst):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def serve(client, allowed):
    try:
        head = b""
        while b"\r\n\r\n" not in head and len(head) < 8192:
            b = client.recv(1024)
            if not b:
                return
            head += b
        line = head.split(b"\r\n", 1)[0].decode("latin-1")
        parts = line.split()
        if len(parts) != 3 or parts[0] != "CONNECT":
            client.sendall(b"HTTP/1.1 405 CONNECT only\r\n\r\n")
            log("refused", "not-connect")
            return
        host, _, port = parts[1].rpartition(":")
        if host not in allowed or port != "443":
            client.sendall(b"HTTP/1.1 403 Refused by the accept proxy\r\n\r\n")
            log("refused", "host-or-port")
            return
        up = socket.create_connection((host, 443), timeout=30)
        up.settimeout(None)
        client.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
        sent, got = [0], [0]
        t = threading.Thread(target=pipe, args=(client, up, sent), daemon=True)
        t.start()
        pipe(up, client, got)
        t.join()
        log("tunnel", host, "up", sent[0], "down", got[0])
    except OSError as e:
        log("error", type(e).__name__)
    finally:
        client.close()


def main():
    port, allowed = int(sys.argv[1]), set(sys.argv[2:])
    if not allowed:
        sys.exit("name at least one host")
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", port))
    s.listen(64)
    log("listening on 127.0.0.1:%d for" % port, " ".join(sorted(allowed)))
    while True:
        c, _ = s.accept()
        threading.Thread(target=serve, args=(c, allowed), daemon=True).start()


if __name__ == "__main__":
    main()
