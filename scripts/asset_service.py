"""Append-only Shipwright library. Mount behind an authenticated reverse proxy."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
from urllib.parse import urlsplit

ROOT = Path(os.environ.get("AETHER_LIBRARY", Path(__file__).resolve().parents[1] / "library"))
API = "/api/library"
LIMIT = 32 * 1024 * 1024


def validate(record):
    if not isinstance(record, list) or len(record) != 3:
        raise ValueError()
    name, cells, pattern = record
    if not isinstance(name, str) or not 1 <= len(name) <= 256 or not isinstance(cells, list):
        raise ValueError()
    if not cells and not pattern:
        raise ValueError()
    for cell in cells:
        if not isinstance(cell, list) or len(cell) != 3 or not isinstance(cell[0], list):
            raise ValueError()
        pos, k, axis = cell
        if len(pos) != 3 or not all(type(v) is int and abs(v) <= 100000 for v in pos):
            raise ValueError()
        if type(k) is not int or k not in range(27) or type(axis) is not int or axis not in range(3):
            raise ValueError()
    if pattern is not None:
        if not isinstance(pattern, dict) or not isinstance(pattern.get("tiles"), list):
            raise ValueError()
        w, h = pattern["width"], pattern["height"]
        if type(w) is not int or type(h) is not int or not (2 <= w <= 64 and 1 <= h <= 64):
            raise ValueError()
        if len(pattern["tiles"]) != w*h or cells:
            raise ValueError()
        dynamics = pattern.get("dynamics", {})
        if not isinstance(dynamics, dict):
            raise ValueError()
        for key, low, high in (("thickness", 0.01, 1), ("gap", 0, 0.8),
                               ("damping", 0, 0.5), ("wind", 0, 4), ("gravity", 0, 4)):
            value = dynamics.get(key, low)
            if type(value) not in (int, float) or not low <= value <= high:
                raise ValueError()
        for tile in pattern["tiles"]:
            if not isinstance(tile, dict) or not isinstance(tile.get("color"), list) or len(tile["color"]) != 3 or not all(type(c) is int and c in range(256) for c in tile["color"]):
                raise ValueError()


def store(folder, record):
    validate(record)
    data = json.dumps(record, separators=(",", ":"), allow_nan=False).encode()
    key = hashlib.sha256(data).hexdigest()
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=folder, delete=False) as tmp:
        tmp.write(data)
    os.replace(tmp.name, folder / (key + ".json"))
    return key


class Assets:
    def library(self):
        path = urlsplit(self.path).path
        if not path.startswith(API):
            return False
        # The proxy must strip client identity headers and set its own verified user.
        proxy = os.environ.get("AETHER_AUTH_PROXY") == "1"
        user = self.headers.get("X-Authenticated-User") if proxy else "developer"
        host = self.headers.get("Host", "").split(":")[0].lower()
        local_dev = host in ("127.0.0.1", "localhost") and not self.headers.get("X-Forwarded-For")
        if not user or self.client_address[0] not in ("127.0.0.1", "::1") or not (proxy or local_dev):
            self.send_error(403)
            return True
        folders = {"code": ROOT / "code", "user": ROOT / "user" / hashlib.sha256(user.encode()).hexdigest()}
        try:
            if self.command == "GET" and path == API:
                payload = [[scope, p.stem, json.loads(p.read_bytes())] for scope, folder in folders.items()
                           for p in sorted(folder.glob("*.json"))]
            elif self.command == "POST":
                origin = self.headers.get("Origin")
                if (origin and urlsplit(origin).netloc != self.headers.get("Host")) or self.headers.get("X-Shipwright") != "1":
                    self.send_error(403)
                    return True
                length = int(self.headers.get("Content-Length", 0))
                if not 0 < length <= LIMIT:
                    raise ValueError()
                data = json.loads(self.rfile.read(length))
                if path == API + "/user":
                    record, scope = data, "user"
                elif path == API + "/copy" and isinstance(data, str) and len(data) == 64 and all(c in "0123456789abcdef" for c in data):
                    if proxy and user not in os.environ.get("AETHER_PUBLISHERS", "").split(","):
                        self.send_error(403)
                        return True
                    record, scope = json.loads((folders["user"] / (data + ".json")).read_bytes()), "code"
                else:
                    raise ValueError()
                payload = [[scope, store(folders[scope], record), record]]
            else:
                raise ValueError()
            raw = json.dumps(payload, separators=(",", ":")).encode()
        except (ValueError, KeyError, TypeError, RecursionError):
            self.send_error(400)
            return True
        except OSError:
            self.send_error(500)
            return True
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "private, no-store")
        self.end_headers()
        self.wfile.write(raw)
        return True

    def do_POST(self):
        if not self.library():
            self.send_error(404)
