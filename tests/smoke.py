"""Run against the embedded binary with only Python's standard library."""

import json
import os
import signal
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


def initialize(proc):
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
    return rpc


def capture():
    with start("mcp") as proc:
        rpc = initialize(proc)
        names = {t["name"] for t in rpc("tools/list", {}, 2)["tools"]}
        assert names == {"add_entry", "get_workspace_info"}
        result = rpc("tools/call", {
            "name": "add_entry", "arguments": {"content": "Reviewed release"},
        }, 3)
        assert not result.get("isError"), result


def smart(root):
    os.environ["HOME"] = str(root)
    codex = root / "custom codex"
    os.environ["CODEX_HOME"] = str(codex)
    codex.mkdir()
    agents = codex / "AGENTS.md"
    config = codex / "config.toml"
    agents.write_text("Keep my instructions")
    config.write_text("[mcp_servers.other]\ncommand = 'other'\n")

    def run(*args, code=0):
        result = subprocess.run([binary, "-w", "work", *args], capture_output=True)
        assert result.returncode == code, result

    run("setup", "codex")
    assert "mode manual" in agents.read_text()
    for _ in range(2):
        run("setup", "codex", "--mode", "smart")
    assert agents.read_text().count("brago:start") == 1
    assert config.read_text().count("[mcp_servers.brago]") == 1
    assert "smart" in config.read_text()
    skill = root / ".agents/skills/brago/SKILL.md"
    assert "Backfill" in skill.read_text()
    repo = "github.com/team/payments"
    run("project", "link", "payments", "--repository", "git@github.com:Team/Payments.git")
    run("project", "link", "payments", "--repository", repo)
    run("project", "link", "other", "--repository", repo, code=6)
    run("project", "link", "other", "--repository", "github.com/team/other")
    with start("--agent", "codex", "mcp", "--access", "assistant", "--capture-mode", "smart") as proc:
        rpc = initialize(proc)

        def call(name, args, error=None):
            result = rpc("tools/call", {"name": name, "arguments": args}, 2)
            data = result["structuredContent"]
            if error:
                assert data["error"]["code"] == error, data
            else:
                assert not result.get("isError"), result
            return data

        assert call("resolve_context", {"repository": repo})["capture_enabled"]
        assert not call("resolve_context", {"repository": repo+"2"})["capture_enabled"]
        link = {"kind": "link", "url": "https://github.com/team/payments/pull/7"}
        entry = dict(content="Payment retry", projects=["payments"], repository=repo,
                     request_id="retry-7", evidence=[link])
        call("add_entry", dict(entry, repository=repo+"2"), "PERMISSION_DENIED")
        call("add_entry", dict(entry, projects=["other"]), "PERMISSION_DENIED")
        call("add_entry", dict(entry, request_id=None), "INVALID_INPUT")
        saved = call("add_entry", entry)
        assert saved["created"] and saved["status"] == "unreviewed"
        assert not call("add_entry", entry)["created"]
        variant = dict(link, url=link["url"]+"/files")
        call("add_entry", dict(entry, evidence=[variant], request_id="again"), "CONFLICT")
        matches = call("find_related_entries", dict(project="payments",
                       references=[link["url"]], keywords=["retry"]))
        assert not matches["exact_matches"]  # private by default
        row, = matches["candidates"]
        assert row["id"] == saved["id"]
        append = dict(entry_id=row["id"], revision=row["revision"], evidence=variant,
                      request_id="follow-up", repository=repo)
        call("add_evidence", append, "CONFLICT")
        append["evidence"] = dict(link, url=link["url"]+"1")
        call("add_evidence", dict(append, repository="github.com/team/other"), "PERMISSION_DENIED")
        assert call("add_evidence", append)["created"]
        assert not call("add_evidence", append)["created"]
        source = next(p for p in (root / "work/entries").rglob("*.md")
                      if saved["id"] in p.read_text())
        source.write_text(source.read_text().replace("access: private", "access: agent_allowed"))
        visible = call("find_related_entries", dict(project="payments", references=[variant["url"]]))
        assert visible["exact_matches"][0]["id"] == saved["id"], visible
        project = root / "work/projects/other.md"
        project.write_text(project.read_text().replace("github.com/team/other", repo))
        assert not call("resolve_context", {"repository": repo})["capture_enabled"]
        call("add_entry", entry, "PERMISSION_DENIED")

    original = skill.read_text()
    skill.write_text(original + "local changes")
    run("uninstall", "codex", code=6)
    assert "mode smart" in agents.read_text()
    skill.write_text(original)
    run("uninstall", "codex")
    assert agents.read_text() == "Keep my instructions"
    assert config.read_text() == "[mcp_servers.other]\ncommand = 'other'\n"
    assert not skill.exists()
    config.write_text("[mcp_servers.brago]\ncommand='custom'\n")
    run("setup", "codex", code=6)
    assert not skill.exists()


def backfill(post, request):
    """Two independent stdio servers and one owner HTTP server share the disk."""
    sample = json.loads((Path(__file__).parent.parent / "crates/brago-core/fixtures/backfill.json").read_text())
    repo = "github.com/team/payments"
    subprocess.run([binary, "-w", "work", "project", "link", "payments",
                    "--repository", repo], check=True)

    def client(proc):
        rpc = initialize(proc)
        def call(name, **args):
            r = rpc("tools/call", {"name": name, "arguments": args}, 4)
            assert not r.get("isError"), r
            return r["structuredContent"]
        return call

    def entries():
        return [e["value"] for e in json.loads(request("/api/v1/state"))["entries"]
                if "payments" in e["value"]["projects"]]

    with start("--agent", "codex", "mcp", "--access", "assistant", "--capture-mode", "smart") as daily, \
            start("--agent", "codex", "mcp", "--access", "backfill") as scan:
        capture, stage = client(daily), client(scan)
        initial = sample["sources"][:2]
        capture("add_entry", repository=repo, request_id="smoke-payments",
                projects=["payments"], date="2025-03-12", content="Original work",
                evidence=[dict(kind="link", url=s["url"]) for s in initial])
        before, = entries()
        session = post("backfill/create_backfill", sample["scope"])
        sid = session["id"]
        assert b"<script" in request("/backfill/" + sid + "?workspace=work")
        assert stage("get_backfill", id=sid)["scope"] == sample["scope"]
        hits = stage("upsert_sources", sources=sample["sources"])["sources"]
        assert [s["id"] for s in hits[:2]] == before["source_refs"]
        item = sample["candidate"]
        item["draft"]["source_refs"] = [s["id"] for s in hits]
        item["draft"]["evidence"] = [dict(kind="link", source_ref=hits[i]["id"],
                                      url=sample["sources"][i]["url"]) for i in [2, 4]]
        stage("upsert_candidates", id=sid, candidates=[item])
        stage("finish_backfill", id=sid)
        assert entries() == [before]
        preview = post("backfill/get_backfill", {"id": sid})
        assert preview["candidates"][0]["action"] == "enrich", preview
        args = dict(id=sid, revision=preview["revision"], keys=[item["key"]])
        result = post("backfill/import_backfill", args)
        assert result["results"][0]["status"] == "enriched", result
        post("backfill/import_backfill", args)
        after, = entries()
        assert len(after["source_refs"]) == 5 and len(after["evidence"]) == 4
        assert after["content"] == "Original work"
        post("backfill/undo_backfill", dict(args, revision=result["revision"]))
        restored, = entries()
        for key in ["source_refs", "content", "evidence", "status"]:
            assert restored[key] == before[key], key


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
        backfill(post, request)


def demo(root):
    # Even an explicit real workspace must not be exposed in the demo.
    registry = (root / "config/config.toml").read_bytes()
    scratch = root / "demo-temp"
    scratch.mkdir()
    env = dict(os.environ, TMPDIR=str(scratch), TEMP=str(scratch), TMP=str(scratch))
    with subprocess.Popen([binary, "-w", "work", "demo", "--no-open"],
                          env=env, stderr=subprocess.PIPE, text=True) as proc:
        try:
            address = proc.stderr.readline().strip().split("http://")[-1]
            assert address.startswith("127.0.0.1:"), address

            def request(path, body=None, status=200):
                conn = HTTPConnection(address, timeout=5)
                conn.request("GET" if body is None else "POST", path,
                             json.dumps(body) if body is not None else None,
                             {"Content-Type": "application/json", "X-Brago": "1"})
                response = conn.getresponse()
                data = response.read()
                assert response.status == status, data
                conn.close()
                return json.loads(data)

            state = request("/api/v1/state")
            assert state["demo"] and state["workspaces"] == ["demo"]
            assert len(state["people"]) == 3 and len(state["entries"]) == 5
            assert not state["warnings"] and any(e["value"]["evidence"] for e in state["entries"])
            request("/api/v1/state?workspace=work", status=404)
            assert {r["value"]["purpose"] for r in state["reports"]} == {"self_review", "peer_review"}
            for r in state["reports"]:
                preview = request("/api/v1/reports/preview?workspace=demo", {"report": r["value"]})
                assert preview["markdown"].startswith("# ")
            scan, = request("/api/v1/backfill/list_backfills?workspace=demo", {})["sessions"]
            assert scan["status"] == "ready" and len(scan["candidates"]) == 4
            assert request("/api/v1/entries?workspace=demo", {"content": "Disposable"})["created"]
        finally:
            proc.send_signal(signal.SIGINT)
            proc.wait(timeout=5)
    assert proc.returncode == 0
    assert not list(scratch.glob("brago-demo-*"))
    assert registry == (root / "config/config.toml").read_bytes()
    assert not list((root / "work/entries").rglob("*.md"))


with tempfile.TemporaryDirectory() as root:
    os.environ["BRAGO_CONFIG_DIR"] = str(Path(root) / "config")
    subprocess.run([binary, "init", Path(root) / "work"], check=True)
    demo(Path(root))
    verify(Path(root) / "work")
    smart(Path(root))
