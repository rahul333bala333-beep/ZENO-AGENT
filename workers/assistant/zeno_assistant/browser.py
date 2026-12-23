"""ZENO's automation browser (Playwright, the installed Microsoft Edge).

A separate worker process speaking JSON lines on stdin/stdout:

    {"id": 1, "op": "open", "url": "https://github.com", "allowed": ["github.com"]}
    -> {"id": 1, "ok": true, "title": "...", "url": "..."}

Safety, enforced here as well as in the broker:
* a dedicated browser profile (never the user's own profile or passwords),
* page navigations only to allowed sites (others are aborted and reported),
* password and payment fields are never filled,
* every filled field is read back; clicks report the page that resulted,
* downloads are saved only to the folder the broker names, size-capped,
* nothing here decides *whether* to act: the broker already applied grants
  and, for consequential steps, the user's review.
"""

from __future__ import annotations

import json
import sys
import time
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

MAX_TEXT = 200_000
MAX_DOWNLOAD = 2 * 1024 * 1024 * 1024
RISKY_WORDS = ("pay", "buy", "purchase", "order", "checkout", "delete", "remove", "transfer", "send money", "confirm payment", "place order", "subscribe")
SENSITIVE_FIELDS = ("password", "passcode", "otp", "one-time", "cvv", "cvc", "card number", "credit card", "security code", "pin")


def host_allowed(host: str, allowed: list[str]) -> bool:
    h = (host or "").lower().removeprefix("www.")
    return any(h == a or h.endswith("." + a) for a in (x.lower().removeprefix("www.") for x in allowed))


def url_allowed(url: str, allowed: list[str]) -> bool:
    u = urlparse(url)
    if u.scheme in ("about", "data", "blob", "chrome", "edge"):
        return u.scheme == "about"
    return u.scheme in ("http", "https") and host_allowed(u.hostname or "", allowed)


def is_sensitive(attrs: dict[str, str]) -> bool:
    t = (attrs.get("type") or "").lower()
    if t in ("password", "hidden", "file"):
        return True
    blob = " ".join((attrs.get(k) or "") for k in ("name", "id", "autocomplete", "aria-label", "placeholder", "label")).lower()
    return any(w in blob for w in SENSITIVE_FIELDS) or (attrs.get("autocomplete") or "").startswith("cc-")


class Browser:
    def __init__(self, profile: str, headless: bool = False) -> None:
        self.profile = profile
        self.headless = headless
        self.allowed: list[str] = []
        self.blocked: list[str] = []
        self.pw = None
        self.ctx = None
        self.active = 0

    # ------------------------------------------------------------------ lifecycle
    def _ensure(self) -> None:
        if self.ctx is not None:
            return
        from playwright.sync_api import sync_playwright

        Path(self.profile).mkdir(parents=True, exist_ok=True)
        self.pw = sync_playwright().start()
        self.ctx = self.pw.chromium.launch_persistent_context(
            self.profile,
            channel="msedge",
            headless=self.headless,
            accept_downloads=True,
            args=["--no-first-run", "--no-default-browser-check", "--disable-sync"],
        )
        self.ctx.route("**/*", self._route)
        self.ctx.on("close", lambda *_: setattr(self, "ctx", None))

    def _route(self, route, request) -> None:
        if request.is_navigation_request() and request.resource_type == "document" and not url_allowed(request.url, self.allowed):
            self.blocked.append(request.url)
            route.abort("blockedbyclient")
            return
        route.continue_()

    def close(self) -> None:
        # Closing races the driver's own shutdown; either way it's closed.
        try:
            if self.ctx is not None:
                self.ctx.close()
        except Exception:  # noqa: BLE001
            pass
        self.ctx = None
        try:
            if self.pw is not None:
                self.pw.stop()
        except Exception:  # noqa: BLE001
            pass
        self.pw = None

    # ------------------------------------------------------------------ pages
    def _pages(self):
        self._ensure()
        # Pages that never committed a URL (download helpers) aren't tabs.
        return [p for p in self.ctx.pages if not p.is_closed() and p.url != ""]

    def _page(self):
        ps = self._pages()
        if not ps:
            return self.ctx.new_page()
        return ps[min(self.active, len(ps) - 1)]

    def _info(self, page) -> dict[str, Any]:
        return {"title": page.title(), "url": page.url}

    def open(self, url: str, new_tab: bool = False) -> dict[str, Any]:
        if not url_allowed(url, self.allowed):
            return {"ok": False, "error": f"{urlparse(url).hostname} isn't an allowed site"}
        self._ensure()
        page = self.ctx.new_page() if new_tab or not self._pages() else self._page()
        self.active = self._pages().index(page)
        self.blocked.clear()
        page.goto(url, wait_until="domcontentloaded", timeout=30_000)
        return {"ok": True, **self._info(page)}

    def read(self) -> dict[str, Any]:
        page = self._page()
        text = page.inner_text("body", timeout=10_000)[:MAX_TEXT]
        links = page.eval_on_selector_all("a[href]", "els => els.length")
        return {"ok": True, **self._info(page), "text": text, "links": links}

    def find(self, text: str) -> dict[str, Any]:
        page = self._page()
        body = " ".join(page.inner_text("body", timeout=10_000).split())
        needle = " ".join(text.split())
        low, n = body.lower(), needle.lower()
        if not n:
            return {"ok": False, "error": "say what to look for"}
        count = low.count(n)
        near = None
        if count:
            i = low.index(n)
            near = body[max(0, i - 50) : i + len(n) + 50].strip()
            # Scrolls to and marks the first match, like the browser's own search.
            page.evaluate("t => { getSelection().removeAllRanges(); window.find(t); }", needle)
        return {"ok": True, "count": count, "near": near}

    def tabs(self) -> dict[str, Any]:
        return {"ok": True, "tabs": [{"index": i + 1, **self._info(p)} for i, p in enumerate(self._pages())]}

    def switch(self, index: int) -> dict[str, Any]:
        ps = self._pages()
        if not 1 <= index <= len(ps):
            return {"ok": False, "error": f"there are {len(ps)} tab(s)"}
        self.active = index - 1
        ps[index - 1].bring_to_front()
        return {"ok": True, **self._info(ps[index - 1])}

    def close_tab(self, index: int) -> dict[str, Any]:
        ps = self._pages()
        if not 1 <= index <= len(ps):
            return {"ok": False, "error": f"there are {len(ps)} tab(s)"}
        info = self._info(ps[index - 1])
        ps[index - 1].close()
        self.active = max(0, min(self.active, len(self._pages()) - 1))
        return {"ok": True, "closed": info, "left": len(self._pages())}

    def back(self) -> dict[str, Any]:
        page = self._page()
        page.go_back(wait_until="domcontentloaded", timeout=15_000)
        return {"ok": True, **self._info(page)}

    def _field(self, page, name: str):
        for get in (lambda: page.get_by_label(name, exact=False), lambda: page.get_by_placeholder(name, exact=False), lambda: page.get_by_role("textbox", name=name), lambda: page.get_by_role("searchbox", name=name)):
            loc = get()
            if loc.count() == 1:
                return loc
            if loc.count() > 1:
                return None
        return None

    def fill(self, field: str, value: str) -> dict[str, Any]:
        page = self._page()
        loc = self._field(page, field)
        if loc is None:
            return {"ok": False, "error": f"no single field called \"{field}\" on this page"}
        attrs = loc.evaluate(
            "el => ({type: el.type||'', name: el.name||'', id: el.id||'', autocomplete: el.autocomplete||'', 'aria-label': el.getAttribute('aria-label')||'', placeholder: el.placeholder||'', label: (el.labels && el.labels[0] ? el.labels[0].innerText : '')})"
        )
        if is_sensitive(attrs):
            return {"ok": False, "error": "that's a password, code or payment field; ZENO never fills those", "sensitive": True}
        loc.fill(value, timeout=10_000)
        back = loc.input_value()
        return {"ok": back == value, "value": back, **self._info(page)}

    def click(self, name: str, confirmed: bool = False) -> dict[str, Any]:
        page = self._page()
        if not confirmed and any(w in name.lower() for w in RISKY_WORDS):
            return {"ok": False, "error": "that control looks consequential; it needs your review", "needs_review": True}
        for role in ("button", "link", "tab", "menuitem", "checkbox"):
            loc = page.get_by_role(role, name=name, exact=False)
            n = loc.count()
            if n == 1:
                before = page.url
                blocked_before = len(self.blocked)
                loc.click(timeout=10_000)
                try:
                    page.wait_for_load_state("domcontentloaded", timeout=5_000)
                except Exception:  # noqa: BLE001 - same-page actions don't navigate
                    pass
                blocked = self.blocked[blocked_before:]
                if blocked and page.url != before:
                    # The aborted navigation left an error page: back to the allowed one.
                    try:
                        page.go_back(wait_until="domcontentloaded", timeout=10_000)
                    except Exception:  # noqa: BLE001
                        page.goto(before, wait_until="domcontentloaded", timeout=15_000)
                return {"ok": not blocked, "navigated": page.url != before, "blocked": blocked, **self._info(page)}
            if n > 1:
                return {"ok": False, "error": f"{n} controls are called \"{name}\"; be more specific"}
        return {"ok": False, "error": f"no control called \"{name}\" on this page"}

    def download(self, name: str, folder: str) -> dict[str, Any]:
        page = self._page()
        loc = page.get_by_role("link", name=name, exact=False)
        if loc.count() != 1:
            return {"ok": False, "error": f"no single link called \"{name}\""}
        before = set(id(p) for p in self.ctx.pages)
        with page.expect_download(timeout=60_000) as d:
            loc.click()
        dl = d.value
        # A download may leave an empty helper tab behind: close it.
        for p in list(self.ctx.pages):
            if id(p) not in before and p.url in ("", "about:blank") and not p.is_closed():
                p.close()
        target = Path(folder) / Path(dl.suggested_filename).name
        if target.exists():
            stem, suf, i = target.stem, target.suffix, 2
            while (Path(folder) / f"{stem} ({i}){suf}").exists():
                i += 1
            target = Path(folder) / f"{stem} ({i}){suf}"
        dl.save_as(str(target))
        size = target.stat().st_size
        if size > MAX_DOWNLOAD:
            target.unlink(missing_ok=True)
            return {"ok": False, "error": "the download was larger than 2 GB and was removed"}
        return {"ok": True, "path": str(target), "size": size}


def handle(b: Browser, req: dict[str, Any]) -> dict[str, Any]:
    op = req.get("op")
    if "allowed" in req:
        b.allowed = [str(x) for x in req["allowed"]][:200]
    try:
        if op == "open":
            return b.open(str(req["url"]), bool(req.get("new_tab")))
        if op == "read":
            return b.read()
        if op == "find":
            return b.find(str(req["text"])[:200])
        if op == "tabs":
            return b.tabs()
        if op == "switch":
            return b.switch(int(req["index"]))
        if op == "close_tab":
            return b.close_tab(int(req["index"]))
        if op == "back":
            return b.back()
        if op == "fill":
            return b.fill(str(req["field"]), str(req["value"]))
        if op == "click":
            return b.click(str(req["name"]), bool(req.get("confirmed")))
        if op == "download":
            return b.download(str(req["name"]), str(req["folder"]))
        if op == "status":
            return {"ok": True, "running": b.ctx is not None}
        if op == "quit":
            b.close()
            return {"ok": True}
        return {"ok": False, "error": f"unknown op {op!r}"}
    except Exception as e:  # noqa: BLE001 - every failure is reported, never raised
        if type(e).__name__ == "TimeoutError":
            what = "the page didn't load within half a minute; the connection or the site is slow" if op == "open" else "the page didn't respond in time"
            return {"ok": False, "error": what}
        return {"ok": False, "error": str(e).splitlines()[0][:300] if str(e) else type(e).__name__}


def main() -> None:
    profile = sys.argv[1] if len(sys.argv) > 1 else str(Path.home() / "AppData/Local/ZENO/browser-profile")
    headless = "--headless" in sys.argv
    b = Browser(profile, headless=headless)
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except json.JSONDecodeError:
            print(json.dumps({"ok": False, "error": "bad json"}), flush=True)
            continue
        t0 = time.perf_counter()
        resp = handle(b, req)
        resp["id"] = req.get("id")
        resp["ms"] = round((time.perf_counter() - t0) * 1000)
        print(json.dumps(resp), flush=True)
        if req.get("op") == "quit":
            break
    b.close()


if __name__ == "__main__":
    main()
