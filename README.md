# Brago

A local-first career journal for people and coding agents. Capture a contribution, collect evidence as work progresses, then turn confirmed records into a self-review or promotion draft. The CLI, browser app and MCP server share one Rust core. No account, API key or model is required.

## Try it

Download the artifact for your system from a successful [Brago workflow run on main](https://github.com/LiXuanqi/brago/actions/workflows/check.yml?query=branch%3Amain). GitHub requires sign-in. Choose `aarch64-apple-darwin` for Apple Silicon, `x86_64-apple-darwin` for Intel Mac, `x86_64-pc-windows-msvc` for Windows or `x86_64-unknown-linux-gnu` for Linux. These are unsigned development builds retained for 14 days.

Extract the ZIP, open a terminal in that folder and run the following on macOS or Linux. On Windows use `.\brago.exe` in PowerShell and skip chmod. If your system blocks an unsigned binary, build from source below.

```sh
chmod +x ./brago
./brago init "$HOME/Brago" --name work
./brago -w work serve
```

Open [127.0.0.1:4820](http://127.0.0.1:4820). Keep the terminal open while using the UI. Use Ctrl+C to stop it. For subsequent sessions run only the last command. To try sample data in a clone, copy `fixtures/work` to a new folder and use `./brago -w /path/to/copy serve`.

### A five-minute walkthrough

In a second terminal, record one feature with two PRs. The examples assume the executable is on your PATH. Otherwise use its full path.

```sh
brago -w work --agent codex add "Added bounded retries for failed checkouts" --project payments --evidence https://example.org/pull/41 --request-id checkout-41
brago -w work inbox
brago -w work --agent codex evidence add ENTRY_ID --url https://example.org/pull/42 --request-id checkout-42
```

Replace `ENTRY_ID` with the UUID from the first command or its last eight hex digits. In Inbox, review the entry and each piece of evidence independently. Add a screenshot or a permitted Slack excerpt. Highlight the entry, then create a report covering today. Check the sources, edit the text and preview the Markdown before sharing. Changing a cited claim or its supporting material triggers another check.

Human entries are confirmed on capture. Agent submissions start unreviewed. Several days of work can share one entry with `--date` and `--end-date`. Repeat `--project` for cross-project work. For a synthesis of existing entries, pass `--source ID` for each original. A project can start as a slug and gain a description later.

```sh
brago -w work list --since 6m --json
brago -w work search checkout
brago -w work report create --from 2026-01-01 --to 2026-12-31
brago -w work export REPORT_ID > review.md
```

Use dates covering your confirmed work. Reports use offline templates and put highlights first. Export omits evidence by default. With `--include-evidence`, only eligible evidence with an explicit export policy can appear. Sharing an image excerpt and sharing the full image are separate choices. Older `embed` grants on images with a caption export only the caption. If the source changes while you are reviewing it, check the latest version before approval. Check prose for private details and verify metrics yourself. Brago does not fetch PRs, Slack messages or remote images.

## People and peer reviews

In **People**, add a teammate and link their email addresses, GitHub accounts and Slack workspace identities. Search by name, alias, handle or account ID. A handle alone is a search hint. Brago checks for duplicate emails, GitHub IDs and Slack workspace/member pairs on save. Direct entry linking and backfill matching work offline once source data is available.

In **New entry** or **Edit**, choose a teammate under **Collaborators**. Write what you observed in their contribution note. Leave it blank to record participation only. Profiles live in `people/<uuid>.md`. Entries reference the UUID so account changes preserve the history.

Open a teammate in **People**, choose **Create peer review**, then select a period and activities. The draft collects that person's notes from confirmed entries with a citation per activity. Edit the wording, check the sources and preview the Markdown. Changing a cited note requires another check. Store these private notes and backups carefully. They are plaintext.

To preview the workflow with synthetic December 2026 records, run the following after building with the UI. Use the December 2026 date range in Reports.

```sh
demo=$(mktemp -d)
cp -R fixtures/peer-review "$demo/work"
cargo run --locked -p brago-core --example people_preview -- "$demo/work"
BRAGO_CONFIG_DIR="$demo/config" ./target/release/brago -w "$demo/work" serve --port 4821
```

For a CLI draft, use `brago -w work report create --peer PERSON_UUID --from 2026-01-01 --to 2026-12-31`.

## Connect an agent

### Codex Smart Capture

Run from the Git repository after initializing a workspace. Keep the binary at its installed path.

```sh
brago -w work project link payments
brago -w work setup codex --mode smart
```

The first command links the local origin to a project slug. Alternatively use `--repository github.com/team/payments`. Setup installs the embedded skill under `~/.agents/skills/brago` and manages marked blocks in Codex's config.toml and AGENTS.md under CODEX_HOME (default ~/.codex). Restart Codex. One installation selects one workspace. Daily modes grant assistant access to the workspace, including reads of all agent-visible entries. Use a separate workspace to isolate sensitive work.

- `manual` waits for an explicit request such as `$brago record this fix`. This is the noninteractive default.
- `suggest` proposes a milestone and asks before writing.
- `smart` asks Codex to record clear milestones as unreviewed. The server requires a request ID and a repository matching exactly one project for writes. The client supplies the repository identity. This is a routing check, not proof of origin.

Invocation and approval prompts depend on Codex following instructions. There is no hook, activity log or background process. Re-run setup to change modes or refresh the skill. Run `brago uninstall codex` to remove managed content. Existing unmanaged settings or local edits to managed content cause a conflict. Preserve those changes separately before retrying.

### Backfill previous work

Switch the managed Codex installation to the restricted historical workflow and restart Codex. Start Brago on the same machine with the same workspace.

```sh
brago -w work setup codex --mode backfill
brago -w work serve
```

1. Open **Backfill** and choose the date range, timezone, providers and projects. Include allowed repositories, channel names, account aliases and exclusions. Copy the session prompt into Codex. Alternatively ask Codex to start a session and open its local review link.
2. Codex uses [the backfill skill](skills/brago/references/backfill.md) and available authorized connectors. It can read granted entries, register sources and stage proposals. Only the local owner can import. Check source coverage for missing months or permissions. Pause or resume in the browser and give Codex the same session prompt if a run stops.
3. For GitHub and Slack scans, review **People**. Brago groups observations by account, matches known IDs and unique emails, and suggests names or handles. A Slack account is scoped to its workspace. Use **Link account** or **Create person** to save a directory change immediately, **Use for this scan** to avoid a persistent change, or **Ignore for scan** to exclude an account. Directory changes are separate from import and can be edited in People.
4. Check the source and wording of each proposed collaborator contribution and choose **Approve note**. Unresolved and unapproved notes stay out of the journal. Only approved notes are added to selected activities. New entries still require confirmation before they can appear in a peer review. Undo restores the previous collaborator notes on unchanged entries.
5. Review the proposed records. **Create** adds an unreviewed entry. **Enrich** keeps the original text and status, adding source references and unreviewed evidence. Resolve ambiguous matches or skip them. Select **Review import** to check the totals before approval. Undo protects records changed since import.
4. Restore daily mode with `brago -w work setup codex --mode smart` (or `manual` or `suggest`) and restart Codex. Backfill mode replaces the managed daily grant while active. Separately configured MCP servers or direct filesystem access are outside this boundary.

Source records are scoped to one workspace. Use stable provider IDs and canonical links. A PR and its Files view map to the same source. A substantive review may have its own identity. Entry `sources` still refers to other entries, `source_refs` tracks the external objects used to group work, and optional evidence `source_ref` identifies the object behind one proof. A source reference is visible to agents with access to the associated project and entry. Evidence content remains subject to its own access and export rules. Existing Markdown needs no bulk migration.

### Manual MCP configuration

Point your MCP client at the executable using stdio. For example, a Codex configuration can include the following.

```toml
[mcp_servers.brago]
command = "/absolute/path/to/brago"
args = ["-w", "work", "--agent", "codex", "mcp", "--access", "capture"]
```

- `capture` lets the agent submit new entries and inspect capabilities.
- `read-only` allows scoped browsing and search.
- `backfill` allows source registration and historical proposals with no direct journal writes.
- `assistant` also allows adding entries and appending pending evidence. Repeat `--project SLUG` after `mcp` to restrict access.

Install [skills/brago](skills/brago/SKILL.md) as a complete directory in your agent's skills folder. Ask it to record a milestone or help draft a review. Automatic capture requires opt-in. No hook is installed. Agent-visible evidence and report export use separate grants.

MCP enforces these limits within its tools. A process with direct filesystem or shell access can bypass them. Use a sandbox for untrusted clients. CLI `--agent` identifies a cooperating caller. For structured input use `--json add --input json` with [this payload](skills/brago/references/capture.md) on stdin. Retry the same operation with the same request ID and payload. Changing the initial highlight flag with a reused ID is a conflict. Older records did not store this flag in the request digest, so retrying an old highlighted creation with `--highlight` may also return a conflict. Check the original entry before submitting another request.

## Storage and privacy

A workspace contains `.brago/config.toml`, Markdown in `entries/YYYY/`, optional `projects/`, `attachments/` and `reports/`. The in-memory index refreshes from files on reads. Brago processes use a workspace lock, atomic replacements and revision checks. External editors and cloud sync tools do not participate in the lock. Avoid simultaneous edits to the same file. Use `brago doctor` to inspect entry and project warnings. Invalid project files stay on disk for manual repair and are skipped when loading the workspace.

Choose an alias or path with `-w`, or set `BRAGO_WORKSPACE`. Without either, Brago looks for a workspace in the current directory or its ancestors, then uses the registered default. Use `brago workspace list` and `brago workspace use NAME`. Override the registry directory with `BRAGO_CONFIG_DIR`.

The local web server exposes owner access to registered workspaces on this computer. Run it only on a trusted machine. Do not forward its port. Files and backups are plaintext. Keep them out of public repositories and shared folders. The browser accepts attachments up to 10 MiB each. The CLI accepts up to 16 MiB.

```sh
brago -w work backup private-backup.json
brago restore private-backup.json ./restored
brago workspace register ./restored --name restored
```

Use a new backup filename and a new or empty destination. The backup includes private records, drafts, attachments, source metadata in `.brago/sources/` and sessions (including progress and import receipts) in `.brago/backfills/`. Existing Git-backed workspaces should exclude both directories from public sync. It excludes the machine's registry and agent configuration.

## Build from source

Install stable Rust with rustfmt and Clippy, plus Node.js 24. From the repository root run the following.

```sh
npm ci --prefix web
npm run build --prefix web
cargo build --release --locked --features ui
./target/release/brago --version
```

The binary embeds the built UI. Rebuild the web assets after changing TypeScript or CSS. A plain `cargo build --locked` supports the CLI, MCP and HTTP API without the UI.

```sh
npm test --prefix web
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
python3 tests/smoke.py target/release/brago
```
