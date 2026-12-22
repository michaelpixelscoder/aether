import json
import os
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch
from urllib.request import Request, urlopen
from urllib.error import HTTPError

import asset_service


class Handler(asset_service.Assets, BaseHTTPRequestHandler):
    def do_GET(self):
        self.library()


class LibraryTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.enterContext(patch.object(asset_service, "ROOT", Path(folder.name)))
        self.enterContext(patch.dict(os.environ, AETHER_AUTH_PROXY="1", AETHER_PUBLISHERS="alice"))
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{server.server_port}/api/library"

    def request(self, path="", value=None, user="alice"):
        headers = {"X-Shipwright": "1", "X-Authenticated-User": user}
        data = None if value is None else json.dumps(value).encode()
        with urlopen(Request(self.url + path, data=data, headers=headers)) as r:
            return json.load(r)

    def test_isolation_and_promotion(self):
        record = ["Oak", [[[0, 0, 0], 1, 2]], None]
        key = self.request("/user", record)[0][1]
        self.assertEqual(self.request(user="bob"), [])
        with self.assertRaises(HTTPError) as err:
            self.request("/copy", key, user="bob")
        self.assertEqual(err.exception.code, 403)
        err.exception.close()
        self.request("/copy", key)
        self.assertEqual(self.request(user="bob"), [["code", key, record]])
        self.assertEqual(len(self.request()), 2)

    def test_tile_validation(self):
        pattern = {"width": 2, "height": 2, "tiles": [{"color": [1, 2, 3]}] * 4}
        record = ["Sail", [], pattern]
        self.assertEqual(self.request("/user", record)[0][2], record)
        pattern["dynamics"] = {"thickness": 0.2, "damping": 0.04, "gap": 0.12}
        asset_service.validate(record)
        pattern["dynamics"]["gap"] = 1.2
        with self.assertRaises(ValueError):
            asset_service.validate(record)
        del pattern["dynamics"]
        pattern["tiles"].pop()
        with self.assertRaises(HTTPError) as err:
            self.request("/user", record)
        self.assertEqual(err.exception.code, 400)
        err.exception.close()


if __name__ == "__main__":
    unittest.main()
