#!/usr/bin/env python3
"""Zero-dependency static HTTP Range server with optional secret-protected resumable APK uploader."""

import hmac
import http.server
import ipaddress
import json
import os
import re
import socket
import socketserver
import sys
import threading
import urllib.parse
import urllib.request

RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")
MAX_APK_BYTES = 1900 * 1024 * 1024  # 1.9 GB cap (fits safely inside a 2 GB Fly volume)
MAX_CHUNK_BYTES = 16 * 1024 * 1024  # 16 MB max single chunk
APK_NAME = "infinity-blade-1-0-12.apk"

_upload_lock = threading.Lock()
_fetch_state = {"active": False, "downloaded": 0, "total": 0, "error": ""}


def apk_final_path() -> str:
    env_p = os.environ.get("APK_PATH", "").strip()
    if env_p:
        return env_p
    return os.path.abspath(APK_NAME)


def apk_part_path() -> str:
    return apk_final_path() + ".part"


def upload_secret() -> str:
    return os.environ.get("UPLOAD_SECRET", "").strip()


def is_public_url(url: str) -> tuple[bool, str]:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme not in ("http", "https") or not parsed.hostname:
        return False, "URL must start with http:// or https://"
    try:
        infos = socket.getaddrinfo(parsed.hostname, parsed.port or (443 if parsed.scheme == "https" else 80))
    except OSError as e:
        return False, f"DNS resolution failed: {e}"
    for info in infos:
        ip = ipaddress.ip_address(info[4][0])
        if ip.is_private or ip.is_loopback or ip.is_link_local or ip.is_reserved or ip.is_multicast:
            return False, "Private or local network URLs are not allowed"
    return True, ""


def validate_zip_header(path: str) -> bool:
    try:
        with open(path, "rb") as f:
            return f.read(4) == b"PK\x03\x04"
    except OSError:
        return False


class _SafeRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        ok, err = is_public_url(newurl)
        if not ok:
            raise ValueError(f"Blocked redirect: {err}")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _run_fetch_worker(url: str) -> None:
    part = apk_part_path()
    final = apk_final_path()
    try:
        os.makedirs(os.path.dirname(final) or ".", exist_ok=True)
        existing = os.path.getsize(part) if os.path.isfile(part) else 0
        headers = {"User-Agent": "Mozilla/5.0 (compatible; IBServer/1.0)"}
        if existing > 0:
            headers["Range"] = f"bytes={existing}-"
        req = urllib.request.Request(url, headers=headers)
        opener = urllib.request.build_opener(_SafeRedirectHandler())
        with opener.open(req, timeout=30) as resp:
            status = getattr(resp, "status", 200)
            cl = resp.headers.get("Content-Length")
            total = int(cl) if (cl and cl.isdigit()) else 0
            if status == 206 and existing > 0:
                mode = "ab"
                total = existing + total if total else 0
            else:
                mode = "wb"
                existing = 0
            if total > MAX_APK_BYTES:
                raise ValueError(f"Remote file exceeds max size ({total} bytes)")
            with _upload_lock:
                _fetch_state["downloaded"] = existing
                _fetch_state["total"] = total
            written = existing
            with open(part, mode) as out:
                while True:
                    chunk = resp.read(256 * 1024)
                    if not chunk:
                        break
                    written += len(chunk)
                    if written > MAX_APK_BYTES:
                        raise ValueError("Download exceeded 1.9 GB limit")
                    out.write(chunk)
                    with _upload_lock:
                        _fetch_state["downloaded"] = written
        if not validate_zip_header(part):
            os.remove(part)
            raise ValueError("Downloaded file is not a valid APK/ZIP (site may have returned an HTML page instead of the file)")
        os.replace(part, final)
        with _upload_lock:
            _fetch_state["active"] = False
            _fetch_state["error"] = ""
    except Exception as e:
        with _upload_lock:
            _fetch_state["active"] = False
            _fetch_state["error"] = str(e)


class RangeHandler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {
        **http.server.SimpleHTTPRequestHandler.extensions_map,
        ".wasm": "application/wasm",
        ".js": "application/javascript",
        ".mjs": "application/javascript",
        ".apk": "application/octet-stream",
    }

    def _send_json(self, code: int, payload: dict) -> None:
        body = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _check_upload_auth(self) -> bool:
        sec = upload_secret()
        if not sec:
            self._send_json(403, {"error": "Upload disabled (set UPLOAD_SECRET env var on server)"})
            return False
        got = self.headers.get("X-Upload-Secret", "")
        if not hmac.compare_digest(got, sec):
            self._send_json(401, {"error": "Invalid upload secret"})
            return False
        return True

    def translate_path(self, path: str) -> str:
        clean = urllib.parse.urlsplit(path).path
        if clean == f"/{APK_NAME}":
            return apk_final_path()
        if clean in ("/upload", "/upload/"):
            return os.path.abspath(os.path.join("tools", "upload.html"))
        return super().translate_path(path)

    def send_response(self, code, message=None):
        self._status_code = code
        super().send_response(code, message)

    def end_headers(self):
        self.send_header("Accept-Ranges", "bytes")
        clean = urllib.parse.urlsplit(getattr(self, "path", "") or "").path
        status = getattr(self, "_status_code", 0)
        if clean == f"/{APK_NAME}" and status in (200, 206, 304):
            self.send_header("Cache-Control", "public, max-age=86400")
        elif clean.startswith("/api/"):
            self.send_header("Cache-Control", "no-store")
        else:
            self.send_header("Cache-Control", "no-cache")
        super().end_headers()

    def do_GET(self):
        clean = urllib.parse.urlsplit(self.path).path
        if clean == "/api/upload/status":
            if not self._check_upload_auth():
                return
            final = apk_final_path()
            part = apk_part_path()
            with _upload_lock:
                fs = dict(_fetch_state)
            self._send_json(200, {
                "exists": os.path.isfile(final),
                "size": os.path.getsize(final) if os.path.isfile(final) else 0,
                "partial_size": os.path.getsize(part) if os.path.isfile(part) else 0,
                "fetch_active": fs["active"],
                "fetch_downloaded": fs["downloaded"],
                "fetch_total": fs["total"],
                "fetch_error": fs["error"],
            })
            return
        super().do_GET()

    def do_PUT(self):
        parsed = urllib.parse.urlsplit(self.path)
        if parsed.path != "/api/upload/chunk":
            self.send_error(404)
            return
        if not self._check_upload_auth():
            return
        qs = urllib.parse.parse_qs(parsed.query)
        try:
            offset = int(qs.get("offset", ["-1"])[0])
            length = int(self.headers.get("Content-Length", "-1"))
        except ValueError:
            self._send_json(400, {"error": "Invalid offset or Content-Length"})
            return
        if offset < 0 or length < 0 or length > MAX_CHUNK_BYTES or offset + length > MAX_APK_BYTES:
            self._send_json(400, {"error": "Chunk bounds out of range"})
            return

        data = self.rfile.read(length)
        if len(data) != length:
            self._send_json(400, {"error": "Truncated chunk body"})
            return

        part = apk_part_path()
        final = apk_final_path()
        with _upload_lock:
            if _fetch_state["active"]:
                self._send_json(409, {"error": "Server URL download currently in progress"})
                return
            os.makedirs(os.path.dirname(final) or ".", exist_ok=True)
            cur_size = os.path.getsize(part) if os.path.isfile(part) else 0
            if offset == 0:
                mode = "wb"
            elif offset == cur_size:
                mode = "ab"
            else:
                self._send_json(409, {"error": "Offset mismatch", "expected_offset": cur_size})
                return
            with open(part, mode) as out:
                out.write(data)
            new_size = offset + length

        self._send_json(200, {"partial_size": new_size})

    def do_POST(self):
        clean = urllib.parse.urlsplit(self.path).path
        if clean == "/api/upload/finish":
            if not self._check_upload_auth():
                return
            part = apk_part_path()
            final = apk_final_path()
            with _upload_lock:
                if not os.path.isfile(part):
                    self._send_json(400, {"error": "No partial upload found"})
                    return
                if not validate_zip_header(part):
                    self._send_json(400, {"error": "File does not have a valid APK/ZIP header"})
                    return
                os.replace(part, final)
                size = os.path.getsize(final)
            self._send_json(200, {"ok": True, "size": size})
            return

        if clean == "/api/upload/reset":
            if not self._check_upload_auth():
                return
            part = apk_part_path()
            with _upload_lock:
                if _fetch_state["active"]:
                    self._send_json(409, {"error": "Cannot reset while URL fetch is active"})
                    return
                if os.path.isfile(part):
                    os.remove(part)
                _fetch_state["error"] = ""
            self._send_json(200, {"ok": True})
            return

        if clean == "/api/upload/fetch":
            if not self._check_upload_auth():
                return
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if length <= 0 or length > 8192:
                    raise ValueError("Invalid request body")
                payload = json.loads(self.rfile.read(length).decode("utf-8"))
                url = str(payload.get("url", "")).strip()
            except Exception as e:
                self._send_json(400, {"error": f"Invalid JSON: {e}"})
                return
            ok, msg = is_public_url(url)
            if not ok:
                self._send_json(400, {"error": msg})
                return
            with _upload_lock:
                if _fetch_state["active"]:
                    self._send_json(409, {"error": "Download already in progress"})
                    return
                _fetch_state["active"] = True
                _fetch_state["downloaded"] = 0
                _fetch_state["total"] = 0
                _fetch_state["error"] = ""
            threading.Thread(target=_run_fetch_worker, args=(url,), daemon=True).start()
            self._send_json(202, {"started": True})
            return

        self.send_error(404)

    def send_head(self):
        range_hdr = self.headers.get("Range")
        if not range_hdr:
            return super().send_head()
        path = self.translate_path(self.path)
        if not os.path.isfile(path):
            return super().send_head()
        m = RANGE_RE.match(range_hdr.strip())
        if not m:
            self.send_error(416, "Invalid Range")
            return None
        size = os.path.getsize(path)
        start_s, end_s = m.group(1), m.group(2)
        if start_s == "" and end_s == "":
            self.send_error(416, "Empty Range")
            return None
        if start_s == "":
            length = min(int(end_s), size)
            start, end = size - length, size - 1
        else:
            start = int(start_s)
            end = int(end_s) if end_s else size - 1
        if start >= size or end < start:
            self.send_response(416)
            self.send_header("Content-Range", f"bytes */{size}")
            self.end_headers()
            return None
        end = min(end, size - 1)
        length = end - start + 1
        f = open(path, "rb")
        st = os.fstat(f.fileno())
        f.seek(start)
        self.send_response(206)
        self.send_header("Content-Type", self.guess_type(path))
        self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.send_header("Content-Length", str(length))
        self.send_header("Last-Modified", self.date_time_string(st.st_mtime))
        self.send_header("ETag", f'"{st.st_size}-{int(st.st_mtime)}"')
        self.end_headers()
        self._range_remaining = length
        return f

    def copyfile(self, source, outputfile):
        rem = getattr(self, "_range_remaining", None)
        if rem is None:
            return super().copyfile(source, outputfile)
        self._range_remaining = None
        while rem > 0:
            chunk = source.read(min(524288, rem))
            if not chunk:
                break
            outputfile.write(chunk)
            rem -= len(chunk)


class ThreadedServer(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8080
    bind = os.environ.get("BIND_ADDR", "127.0.0.1")
    print(f"Serving Infinity Blade Web (with HTTP Range) at http://{bind}:{port}/")
    ThreadedServer((bind, port), RangeHandler).serve_forever()
