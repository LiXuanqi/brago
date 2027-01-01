# M1 handoff

Copy both synthetic workspaces to a temporary directory before mutation.
The PNG is a one-pixel attachment fixture, not proof of a measured reduction.

| Owner | Contract | Acceptance case |
| --- | --- | --- |
| A | Store and CLI | Rebuild work with three entries and two projects. A missing keyword returns empty.json with exit 0. |
| B | Journal, Curation and MCP | Assistant reads retry with no visible evidence. Capture gets only a receipt. Neither sees PERSONAL_SENTINEL. |
| C | Reports | Default self-review for the two confirmed entries matches review.md. No PRIVATE_SLACK_SENTINEL, URL, path or 30% claim. |
| D | HTTP and Web | GET /api/v1/entries uses the CLI list envelope. POST /api/v1/entries accepts CreateEntry and returns Receipt in data. Map stale If-Match to 412. |

Use the traits and DTOs in crates/brago-core/src/ports.rs. For changes use
a separate shared contract PR first. Keep untrusted input separate from the
bound principal. Exercise these negative cases on disposable copies:

- Replace the image bytes after review. Only affected citations need rechecking.
- Change summary.sources to a nonexistent UUID. Keep the file and flag the link.
- Revoke entry access before export. Reject previously authorized references.

These are M1 acceptance targets. M0 only checks fixture decoding and model invariants.
