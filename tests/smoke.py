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


def verify(workspace):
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

        def post(route, body, status=200):
            return json.loads(request("/api/v1/" + route + "?workspace=work", status,
                                      body, **{"X-Brago": "1"}))

        # A malformed optional project must not hide valid entries or projects.
        projects = workspace / "projects"
        projects.mkdir(exist_ok=True)
        (projects / "draft.md").write_text("# unfinished")
        (projects / "bad.md").write_text("---\nid: different\n---\n")
        (projects / "valid.md").write_text("---\nid: valid\n---\n")
        data = json.loads(request(state))
        assert len(data["entries"]) == 1
        assert [p["id"] for p in data["projects"]] == ["valid"]
        assert list(data["project_revisions"]) == ["valid"]
        for cmd in ("doctor", "reindex"):
            result = subprocess.check_output([binary, "-w", "work", cmd, "--json"])
            warnings = json.loads(result)["data"]["warnings"]
            for name in ("bad.md", "draft.md"):
                assert any(name in w for w in warnings)
                assert any(name in w for w in data["warnings"])
        post("projects", {"id": "draft", "content": "replacement"}, 412)
        assert (projects / "draft.md").read_text() == "# unfinished"

        # A retried create must leave later curation intact.
        create = {"content": "Launch", "highlight": True, "request_id": "launch-1"}
        receipt = post("entries", create)
        def created_entry():
            return next(r for r in json.loads(request(state))["entries"]
                        if r["value"]["id"] == receipt["id"])
        original = created_entry()
        assert original["value"]["highlight"]
        post("entries/" + receipt["id"], {"action": "unhighlight",
                                          "revision": original["revision"]})
        assert not post("entries", create)["created"]
        assert not created_entry()["value"]["highlight"]
        post("entries", dict(create, highlight=False), 412)

        # The source can change in a different process after a person saw it.
        date = original["value"]["date"]
        report = post("reports/generate", {"from": date, "to": date,
                                           "entry_ids": [receipt["id"]]})
        report["content"] = "Reviewed " + report["content"]
        checked = post("reports/check", {"report": report})
        assert checked["issues"] and checked["review_token"]
        assert checked["entry_revisions"][receipt["id"]] == created_entry()["revision"]
        approval = {"report": report, "review_token": checked["review_token"]}
        source = next(p for p in (workspace / "entries").rglob("*.md")
                      if receipt["id"] in p.read_text())
        source.write_text(source.read_text().replace("Launch", "Delayed launch"))
        post("reports/review", approval, 412)
        post("reports/review", {"report": report}, 412)
        fresh = post("reports/check", {"report": report})
        approval["review_token"] = fresh["review_token"]
        accepted = post("reports/review", approval)
        assert not post("reports/check", {"report": accepted})["issues"]


with tempfile.TemporaryDirectory() as root:
    os.environ["BRAGO_CONFIG_DIR"] = str(Path(root) / "config")
    subprocess.run([binary, "init", Path(root) / "work"], check=True)
    verify(Path(root) / "work")
