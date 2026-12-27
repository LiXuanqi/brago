"""Run against the embedded binary with only Python's standard library."""

import json
import os
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from http.client import HTTPConnection
from pathlib import Path

binary = Path(sys.argv[1]).resolve()


@contextmanager
def start(*args):
    with subprocess.Popen(
        [binary, "-w", "work", *args], stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    ) as proc:
        try:
            yield proc
        finally:
            proc.terminate()
            proc.wait(timeout=5)


def capture():
    with start("mcp") as proc:
        def rpc(method, params, seq=None):
            packet = {"jsonrpc": "2.0", "method": method, "params": params}
            if seq is not None:
                packet["id"] = seq
            print(json.dumps(packet), file=proc.stdin, flush=True)
            if seq is not None:
                return json.loads(proc.stdout.readline())["result"]

        rpc("initialize", {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "smoke", "version": "1"},
        }, 1)
        rpc("notifications/initialized", {})
        names = {t["name"] for t in rpc("tools/list", {}, 2)["tools"]}
        assert names == {"add_entry", "get_workspace_info"}
        result = rpc("tools/call", {
            "name": "add_entry", "arguments": {"content": "Reviewed release"},
        }, 3)
        assert not result.get("isError"), result


def verify():
    with start("serve", "--port", "0") as proc:
        address = proc.stderr.readline().strip().split("http://")[-1]
        assert address.startswith("127.0.0.1:"), address

        def request(path, status=200, body=None, **headers):
            conn = HTTPConnection(address, timeout=5)
            if body is not None:
                headers["Content-Type"] = "application/json"
                body = json.dumps(body)
            conn.request("POST" if body else "GET", path, body, headers)
            res = conn.getresponse()
            data = res.read()
            conn.close()
            assert res.status == status, (path, res.status, data[:200])
            return data

        state = "/api/v1/state"
        assert b"<script" in request("/")
        request(state, 403, Host="foreign.example")
        request(state, 403, Origin="https://foreign.example")
        request(state + "?workspace=/tmp", 404)
        assert not json.loads(request(state))["entries"]
        capture()
        entry, = json.loads(request(state))["entries"]
        assert entry["value"]["status"] == "unreviewed"
        edit = "/api/v1/entries/" + entry["value"]["id"] + "?workspace=work"
        confirm = {"action": "confirm", "revision": entry["revision"]}
        request(edit, 403, confirm)
        request(edit, 200, confirm, **{"X-Brago": "1"})
        request(edit, 412, confirm, **{"X-Brago": "1"})
        result = subprocess.check_output([binary, "-w", "work", "list", "--json"])
        assert json.loads(result)["data"][0]["status"] == "confirmed"


with tempfile.TemporaryDirectory() as root:
    os.environ["BRAGO_CONFIG_DIR"] = str(Path(root) / "config")
    subprocess.run([binary, "init", Path(root) / "work"], check=True)
    verify()
