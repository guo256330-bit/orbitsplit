#!/usr/bin/env python3
"""Local relay so tools that ignore HTTP(S)_PROXY can reach one HTTPS host.

Listens on 127.0.0.1:8080 for PLAIN HTTP, and for each connection opens an
HTTP CONNECT tunnel to the egress proxy named in HTTPS_PROXY, then performs
a TLS handshake to TARGET_HOST (certificate verified) and relays bytes.
Credentials are read from the environment at runtime, never stored.

Every request on a keep-alive connection is parsed and rewritten (Host ->
TARGET_HOST, User-Agent injected when absent), because the upstream
(Cloudflare) rejects requests addressed to any other Host.

This lets e.g. `stellar contract deploy --rpc-url http://127.0.0.1:8080`
reach https://soroban-testnet.stellar.org through the sanctioned egress
proxy that the CLI itself cannot use.

Usage: python3 relay.py   (run detached; see start-relay.sh)
"""
import base64
import os
import socket
import ssl
import threading
import urllib.parse

TARGET_HOST = os.environ.get("RELAY_TARGET", "soroban-testnet.stellar.org")
TARGET_PORT = int(os.environ.get("RELAY_TARGET_PORT", "443"))
LISTEN_PORT = int(os.environ.get("RELAY_LISTEN_PORT", "8080"))

UA = ("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
      "(KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")


class BufReader:
    """Buffered reader over a socket, so request parsing never loses bytes."""

    def __init__(self, sock):
        self.sock = sock
        self.buf = b""

    def _fill(self):
        chunk = self.sock.recv(65536)
        if not chunk:
            raise EOFError("connection closed")
        self.buf += chunk

    def read_until(self, marker):
        while marker not in self.buf:
            self._fill()
        out, self.buf = self.buf.split(marker, 1)
        return out + marker

    def read_exact(self, n):
        while len(self.buf) < n:
            self._fill()
        out, self.buf = self.buf[:n], self.buf[n:]
        return out


def open_upstream():
    """CONNECT through the egress proxy, then TLS to TARGET_HOST."""
    proxy_url = os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
    if not proxy_url:
        raise OSError("no HTTPS_PROXY in environment")
    u = urllib.parse.urlparse(proxy_url)
    upstream = socket.create_connection((u.hostname, u.port or 3128), timeout=60)
    req = (
        f"CONNECT {TARGET_HOST}:{TARGET_PORT} HTTP/1.1\r\n"
        f"Host: {TARGET_HOST}:{TARGET_PORT}\r\n"
    )
    if u.username:
        creds = base64.b64encode(
            f"{urllib.parse.unquote(u.username)}:{urllib.parse.unquote(u.password or '')}".encode()
        ).decode()
        req += f"Proxy-Authorization: Basic {creds}\r\n"
    req += "\r\n"
    upstream.sendall(req.encode())
    resp = b""
    while b"\r\n\r\n" not in resp:
        chunk = upstream.recv(4096)
        if not chunk:
            raise OSError("proxy closed")
        resp += chunk
    if b" 200 " not in resp.split(b"\r\n", 1)[0]:
        raise OSError(f"proxy refused: {resp[:200]!r}")
    ctx = ssl.create_default_context()
    return ctx.wrap_socket(upstream, server_hostname=TARGET_HOST)


def rewrite_request_head(head_bytes):
    """Rewrite Host, inject User-Agent, return (head, content_length, chunked)."""
    lines = head_bytes.decode("latin-1").rstrip("\r\n").split("\r\n")
    clen = 0
    chunked = False
    for ln in lines:
        low = ln.lower()
        if low.startswith("content-length:"):
            clen = int(ln.split(":", 1)[1].strip())
        elif low.startswith("transfer-encoding:") and "chunked" in low:
            chunked = True
    if not any(ln.lower().startswith("user-agent:") for ln in lines):
        lines.append(f"User-Agent: {UA}")
    lines = [
        (f"Host: {TARGET_HOST}" if ln.lower().startswith("host:") else ln)
        for ln in lines
    ]
    return ("\r\n".join(lines) + "\r\n\r\n").encode("latin-1"), clen, chunked


def forward_chunked(reader, tls):
    """Forward a chunked body request-by-request (chunks pass through raw)."""
    while True:
        size_line = reader.read_until(b"\r\n")
        tls.sendall(size_line)
        try:
            size = int(size_line.decode("latin-1").strip().split(";", 1)[0], 16)
        except ValueError:
            return
        if size == 0:
            # trailer + final CRLF
            trailer = reader.read_until(b"\r\n")
            tls.sendall(trailer)
            return
        tls.sendall(reader.read_exact(size + 2))  # chunk + CRLF


def handle(client):
    try:
        tls = open_upstream()
    except OSError:
        client.close()
        return
    reader = BufReader(client)
    # Server -> client: raw byte relay in a background thread.
    stop = threading.Event()

    def server_to_client():
        try:
            while not stop.is_set():
                data = tls.recv(65536)
                if not data:
                    break
                client.sendall(data)
        except OSError:
            pass
        finally:
            stop.set()
            try:
                client.shutdown(socket.SHUT_WR)
            except OSError:
                pass

    threading.Thread(target=server_to_client, daemon=True).start()
    try:
        while not stop.is_set():
            head = reader.read_until(b"\r\n\r\n")
            new_head, clen, chunked = rewrite_request_head(head)
            tls.sendall(new_head)
            if chunked:
                forward_chunked(reader, tls)
            elif clen:
                tls.sendall(reader.read_exact(clen))
    except (OSError, EOFError):
        pass
    finally:
        stop.set()
        try:
            tls.shutdown(socket.SHUT_WR)
        except OSError:
            pass
        client.close()
        tls.close()


def main():
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", LISTEN_PORT))
    srv.listen(32)
    print(f"relay: http://127.0.0.1:{LISTEN_PORT} -> https://{TARGET_HOST}:{TARGET_PORT} via egress proxy", flush=True)
    while True:
        client, _ = srv.accept()
        threading.Thread(target=handle, args=(client,), daemon=True).start()


if __name__ == "__main__":
    main()
