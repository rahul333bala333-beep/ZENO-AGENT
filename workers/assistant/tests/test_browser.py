"""Automation browser against a local site, on the installed Microsoft Edge
(headless). Skipped where Edge or Playwright isn't available."""

import http.server
import shutil
import socketserver
import tempfile
import threading
from pathlib import Path

import pytest

from zeno_assistant.browser import Browser, handle, host_allowed, is_sensitive, url_allowed

PAGES = {
    "/": b"""<html><head><title>Shop</title></head><body><h1>Welcome</h1><p>Refunds take five days.</p>
      <label for=q>Search</label><input id=q name=q>
      <label for=pw>Password</label><input id=pw type=password>
      <a href="/two">Next page</a> <a href="http://blocked.invalid/">Elsewhere</a>
      <a href="/file.txt" download>Get report</a>
      <button onclick="document.title='Clicked'">Apply filter</button><button>Pay now</button></body></html>""",
    "/two": b"<html><head><title>Two</title></head><body>Second page</body></html>",
    "/file.txt": b"report contents",
}


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):  # noqa: N802
        body = PAGES.get(self.path.split("?")[0])
        if body is None:
            self.send_response(404)
            self.end_headers()
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/plain" if self.path.endswith(".txt") else "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        pass


def test_allow_lists_and_sensitive_fields():
    assert host_allowed("www.github.com", ["github.com"]) and host_allowed("docs.github.com", ["github.com"])
    assert not host_allowed("github.com.evil.io", ["github.com"])
    assert url_allowed("about:blank", []) and not url_allowed("file:///C:/x", ["c"])
    assert is_sensitive({"type": "password"}) and is_sensitive({"autocomplete": "cc-number"}) and is_sensitive({"name": "otp_code"})
    assert not is_sensitive({"type": "text", "name": "q"})


def edge_available() -> bool:
    try:
        import playwright  # noqa: F401
    except ImportError:
        return False
    return any(Path(p).exists() for p in (r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"))


@pytest.mark.skipif(not edge_available(), reason="needs Playwright and Microsoft Edge")
def test_real_edge_session_reads_fills_clicks_tabs_downloads_and_blocks():
    srv = socketserver.TCPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{srv.server_address[1]}"
    prof = tempfile.mkdtemp(prefix="zeno-browser-")
    dl = tempfile.mkdtemp(prefix="zeno-dl-")
    b = Browser(prof, headless=True)
    try:
        allowed = ["127.0.0.1"]
        r = handle(b, {"op": "open", "url": base + "/", "allowed": allowed})
        assert r["ok"] and r["title"] == "Shop", r
        r = handle(b, {"op": "read"})
        assert "Refunds take five days" in r["text"] and r["links"] == 3
        r = handle(b, {"op": "find", "text": "refunds  TAKE"})
        assert r["ok"] and r["count"] == 1 and "five days" in r["near"], r
        assert handle(b, {"op": "find", "text": "unicorn"})["count"] == 0
        r = handle(b, {"op": "fill", "field": "Search", "value": "red shoes"})
        assert r["ok"] and r["value"] == "red shoes", r
        r = handle(b, {"op": "fill", "field": "Password", "value": "x"})
        assert not r["ok"] and r.get("sensitive"), "passwords are never filled"
        r = handle(b, {"op": "click", "name": "Pay now"})
        assert not r["ok"] and r.get("needs_review"), "payments need a review"
        r = handle(b, {"op": "click", "name": "Apply filter"})
        assert r["ok"] and r["title"] == "Clicked", r
        r = handle(b, {"op": "click", "name": "Elsewhere"})
        assert r["blocked"] and not r["ok"], "navigation to a site that isn't allowed is aborted"
        assert r["title"] == "Shop", "and the tab is back on the allowed page"
        r = handle(b, {"op": "download", "name": "Get report", "folder": dl})
        assert r["ok"] and Path(r["path"]).read_bytes() == b"report contents", r
        r = handle(b, {"op": "open", "url": base + "/two", "new_tab": True})
        assert r["ok"]
        r = handle(b, {"op": "tabs"})
        assert [t["title"] for t in r["tabs"]] == ["Shop", "Two"], r
        assert handle(b, {"op": "switch", "index": 1})["title"] == "Shop"
        assert handle(b, {"op": "close_tab", "index": 2})["left"] == 1
        assert not handle(b, {"op": "open", "url": "https://example.com/"})["ok"], "not allowed"
    finally:
        handle(b, {"op": "quit"})
        srv.shutdown()
        shutil.rmtree(prof, ignore_errors=True)
        shutil.rmtree(dl, ignore_errors=True)
