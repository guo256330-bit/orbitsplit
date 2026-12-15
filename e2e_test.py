#!/usr/bin/env python3
"""End-to-end test of the OrbitSplit frontend against the deployed testnet contract.

Serves frontend/ locally, drives it in headless Chromium (via the egress
proxy so the page can reach the Stellar testnet RPC) with a mocked Freighter
(signs with a funded testnet keypair passed via E2E_SECRET env var), and
exercises create -> deposit -> distribute through the real UI.
Screenshots land in demo/.

Usage:
  E2E_SECRET=S... E2E_PUBKEY=G... CONTRACT_ID=C... python3 e2e_test.py
  (E2E_PUBKEY defaults to the e2e-signer key; RECIPIENT2 defaults to the
  e2e-recipient2 key. Secrets come from env only, never from repo files.)
"""
import json
import os
import sys
import threading
import time
import urllib.parse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from playwright.sync_api import sync_playwright  # noqa: E402

ROOT = os.path.dirname(os.path.abspath(__file__))
FRONTEND = os.path.join(ROOT, "frontend")
DEMO = os.path.join(ROOT, "demo")
SECRET = os.environ["E2E_SECRET"]
PUBKEY = os.environ.get("E2E_PUBKEY", "GC6FCEODRFQ6OHWYDUMX6B36CGZLR6MIS7SOVEYBVL2MTUJIIWVOLRMX")
RECIPIENT2 = os.environ.get("RECIPIENT2", "GD4XLQZTT6T5GSNRO3DLPMS2XDCJ64UFRMMYWIJAFOP4QX4MPG3WJVNP")
CONTRACT_ID = os.environ.get("CONTRACT_ID", "CABSADWVEOWNRPW2TAC4BTUSLBZYRL2Z23QFMFNEGNKKQ7FUCOWNF24P")

MOCK_FREIGHTER = """
(() => {
  const SECRET = window.__E2E_SECRET__;
  const PUBKEY = window.__E2E_PUBKEY__;
  window.freighterApi = {
    getPublicKey: async () => PUBKEY,
    getNetwork: async () => "TESTNET",
    signTransaction: async (xdr, opts) => {
      const sdk = window.StellarSdk;
      const tx = sdk.TransactionBuilder.fromXDR(xdr, sdk.Networks.TESTNET);
      tx.sign(sdk.Keypair.fromSecret(SECRET));
      return { signedTxXdr: tx.toXDR() };
    },
  };
})();
"""


def serve(port):
    handler = partial(SimpleHTTPRequestHandler, directory=FRONTEND)
    httpd = ThreadingHTTPServer(("127.0.0.1", port), handler)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    return httpd


def proxy_config():
    """Playwright proxy from the HTTPS_PROXY env var (egress proxy)."""
    raw = os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
    if not raw:
        return None
    u = urllib.parse.urlparse(raw)
    cfg = {"server": f"http://{u.hostname}:{u.port or 3128}", "bypass": "127.0.0.1,localhost"}
    if u.username:
        cfg["username"] = urllib.parse.unquote(u.username)
        cfg["password"] = urllib.parse.unquote(u.password or "")
    return cfg


def main():
    os.makedirs(DEMO, exist_ok=True)
    httpd = serve(8901)
    exe = os.path.expanduser(
        "~/.cache/ms-playwright/chromium_headless_shell-1259/chrome-headless-shell-linux64/chrome-headless-shell"
    )
    split_id = f"e2e-{int(time.time()) % 100000}"
    with sync_playwright() as p:
        browser = p.chromium.launch(
            executable_path=exe, args=["--no-sandbox"], proxy=proxy_config()
        )
        page = browser.new_page(viewport={"width": 1100, "height": 900})
        page.add_init_script(
            f"window.__E2E_SECRET__ = {json.dumps(SECRET)}; window.__E2E_PUBKEY__ = {json.dumps(PUBKEY)};"
        )
        # The browser's egress proxy refuses CONNECT to the RPC host, so the
        # test drives the app through the local relay instead (same RPC).
        page.add_init_script("window.ORBITSPLIT_RPC_URL = 'http://127.0.0.1:8080';")
        page.add_init_script(MOCK_FREIGHTER)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("console", lambda m: errors.append(f"console.{m.type}: {m.text}") if m.type == "error" else None)

        page.goto("http://127.0.0.1:8901/index.html")
        page.wait_for_function("window.StellarSdk !== undefined", timeout=30000)
        page.wait_for_timeout(3000)
        page.screenshot(path=os.path.join(DEMO, "01-loaded.png"))

        # Connect wallet (mocked Freighter)
        page.click("#connectBtn")
        page.wait_for_function(
            "document.getElementById('walletPill').textContent.includes('Wallet: G')",
            timeout=20000,
        )
        print("connected:", page.text_content("#walletPill"))

        # Create split: 1:1 between self and recipient2
        page.fill("#splitId", split_id)
        page.fill("#recipients", f"{PUBKEY}:1\n{RECIPIENT2}:1")
        page.click("#createBtn")
        page.wait_for_function(
            "document.getElementById('log').textContent.includes('created')",
            timeout=90000,
        )
        print("split created:", split_id)
        page.screenshot(path=os.path.join(DEMO, "02-split-created.png"))

        # Deposit 10 XLM
        page.fill("#fundId", split_id)
        page.fill("#fundAmount", "10")
        page.click("#depositBtn")
        page.wait_for_function(
            "document.getElementById('log').textContent.includes('Deposited 10 XLM')",
            timeout=90000,
        )
        print("deposited 10 XLM")
        page.screenshot(path=os.path.join(DEMO, "03-funded.png"))

        # Distribute
        page.click("#distributeBtn")
        page.wait_for_function(
            "document.getElementById('log').textContent.includes('distributed')",
            timeout=90000,
        )
        print("distributed")
        page.wait_for_timeout(3000)
        page.screenshot(path=os.path.join(DEMO, "04-distributed.png"))

        # Verify UI shows the split with 0 balance and 10 XLM distributed
        body = page.text_content("#splits")
        assert split_id in body, "split id missing from list"
        assert "Balance 0 XLM" in body, f"expected zero balance, got: {body[:500]}"
        assert "Distributed 10" in body, f"expected 10 XLM distributed, got: {body[:500]}"
        print("UI state verified: balance 0, distributed 10 XLM")
        assert not errors, f"page errors: {errors}"
        print("no page errors")
        browser.close()
    httpd.shutdown()
    print("E2E OK — split:", split_id)


if __name__ == "__main__":
    main()
