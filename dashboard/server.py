#!/usr/bin/env python3
"""
Lightweight zero-dependency web dashboard for managing Rust / Mac App Manager's
catalog.json and app grades. Uses Python stdlib only.
"""
from __future__ import annotations

import hmac
import json
import os
import shutil
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

BASE_DIR = Path(__file__).resolve().parent
DATA_DIR = Path(os.environ.get("DASHBOARD_DATA_DIR", str(BASE_DIR)))
CATALOG_FILE = DATA_DIR / "catalog.json"
BACKUPS_DIR = DATA_DIR / "backups"
INDEX_HTML = BASE_DIR / "index.html"
GITHUB_RAW_URL = os.environ.get(
    "GITHUB_CATALOG_URL",
    "https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json",
)
ADMIN_TOKEN = os.environ.get("DASHBOARD_TOKEN", "").strip()
PORT = int(os.environ.get("DASHBOARD_PORT", "8090"))
BIND = os.environ.get("DASHBOARD_BIND", "0.0.0.0")

VALID_GRADES = {"", "A+", "A", "B", "C", "D"}


def validate_catalog(data: dict) -> tuple[bool, str]:
    if not isinstance(data, dict):
        return False, "Catalog root must be a JSON object."
    if data.get("schema_version") != 1:
        return False, "schema_version must be 1."
    apps = data.get("apps")
    if not isinstance(apps, list):
        return False, "apps must be a JSON array."
    seen: set[str] = set()
    for i, app in enumerate(apps):
        if not isinstance(app, dict):
            return False, f"apps[{i}] must be an object."
        app_id = str(app.get("id", "")).strip()
        name = str(app.get("name", "")).strip()
        if not app_id or not name:
            return False, f"apps[{i}] requires non-empty id and name."
        key = app_id.lower()
        if key in seen:
            return False, f"Duplicate app id: {app_id}"
        seen.add(key)
        grade_override = str(app.get("grade_override") or "").strip()
        if grade_override not in VALID_GRADES:
            return False, f"Invalid grade_override '{grade_override}' on {app_id}."
        src = app.get("source")
        if not isinstance(src, dict) or src.get("type") not in {"github_release", "winget", "homebrew"}:
            return False, f"apps[{i}] has invalid source.type."
        if src["type"] == "github_release":
            if not str(src.get("owner", "")).strip() or not str(src.get("repo", "")).strip():
                return False, f"{app_id}: github_release requires owner and repo."
        elif src["type"] == "winget":
            if not str(src.get("package_id", "")).strip():
                return False, f"{app_id}: winget requires package_id."
    return True, ""


def load_catalog() -> dict:
    if not CATALOG_FILE.exists():
        return {"schema_version": 1, "name": "Kertik-Creative App Catalog", "apps": []}
    return json.loads(CATALOG_FILE.read_text(encoding="utf-8"))


def save_catalog(data: dict) -> None:
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    if CATALOG_FILE.exists():
        BACKUPS_DIR.mkdir(parents=True, exist_ok=True)
        stamp = time.strftime("%Y%m%d-%H%M%S", time.gmtime())
        shutil.copy2(CATALOG_FILE, BACKUPS_DIR / f"catalog-{stamp}.json")
        # Keep latest 20 backups.
        backups = sorted(BACKUPS_DIR.glob("catalog-*.json"))
        for old in backups[:-20]:
            old.unlink(missing_ok=True)
    tmp = CATALOG_FILE.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    tmp.replace(CATALOG_FILE)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt: str, *args) -> None:  # noqa: A003
        # Keep logs compact without leaking Authorization headers.
        print(f"[{self.log_date_time_string()}] {self.address_string()} {fmt % args}", flush=True)

    def _send_json(self, code: int, payload: object, cors: bool = False) -> None:
        raw = json.dumps(payload, indent=2, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "no-store")
        if cors:
            self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(raw)

    def _is_authorized(self) -> bool:
        if not ADMIN_TOKEN:
            return False
        auth = self.headers.get("Authorization", "")
        if auth.startswith("Bearer "):
            candidate = auth[7:].strip()
            return hmac.compare_digest(candidate, ADMIN_TOKEN)
        return False

    def _require_auth(self) -> bool:
        if not self._is_authorized():
            self._send_json(401, {"error": "Unauthorized. Provide a valid dashboard token."})
            return False
        return True

    def do_GET(self) -> None:  # noqa: N802
        path = self.path.split("?", 1)[0]
        if path in {"/", "/index.html"}:
            html = INDEX_HTML.read_bytes()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(html)))
            self.end_headers()
            self.wfile.write(html)
            return

        # Public catalog endpoint so desktop apps can optionally fetch directly.
        if path == "/catalog.json":
            self._send_json(200, load_catalog(), cors=True)
            return

        if path == "/api/health":
            self._send_json(200, {"ok": True, "service": "rust-app-manager-dashboard"})
            return

        if path == "/api/auth":
            if not self._require_auth():
                return
            self._send_json(200, {"ok": True})
            return

        if path == "/api/catalog":
            if not self._require_auth():
                return
            cat = load_catalog()
            backups = sorted(p.name for p in BACKUPS_DIR.glob("catalog-*.json")) if BACKUPS_DIR.exists() else []
            self._send_json(200, {"catalog": cat, "backups": backups[-5:]})
            return

        self._send_json(404, {"error": "Not found"})

    def do_PUT(self) -> None:  # noqa: N802
        path = self.path.split("?", 1)[0]
        if path != "/api/catalog":
            self._send_json(404, {"error": "Not found"})
            return
        if not self._require_auth():
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self._send_json(400, {"error": "Invalid Content-Length"})
            return
        if length <= 0 or length > 2 * 1024 * 1024:
            self._send_json(400, {"error": "Body size out of allowed range."})
            return
        try:
            body = json.loads(self.rfile.read(length).decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            self._send_json(400, {"error": f"Invalid JSON: {exc}"})
            return
        ok, err = validate_catalog(body)
        if not ok:
            self._send_json(400, {"error": err})
            return
        save_catalog(body)
        self._send_json(200, {"ok": True, "count": len(body.get("apps", []))})

    def do_POST(self) -> None:  # noqa: N802
        path = self.path.split("?", 1)[0]
        if path != "/api/sync":
            self._send_json(404, {"error": "Not found"})
            return
        if not self._require_auth():
            return
        try:
            req = urllib.request.Request(GITHUB_RAW_URL, headers={"User-Agent": "rust-app-manager-dashboard/1.0"})
            with urllib.request.urlopen(req, timeout=15) as resp:
                raw = resp.read().decode("utf-8")
            parsed = json.loads(raw)
        except Exception as exc:  # noqa: BLE001
            self._send_json(502, {"error": f"Failed to fetch from GitHub: {exc}"})
            return
        ok, err = validate_catalog(parsed)
        if not ok:
            self._send_json(502, {"error": f"Remote catalog invalid: {err}"})
            return
        save_catalog(parsed)
        self._send_json(200, {"ok": True, "catalog": parsed})


def main() -> None:
    if not ADMIN_TOKEN:
        raise SystemExit("DASHBOARD_TOKEN environment variable must be set.")
    server = ThreadingHTTPServer((BIND, PORT), Handler)
    print(f"Rust App Manager Dashboard listening on http://{BIND}:{PORT}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
