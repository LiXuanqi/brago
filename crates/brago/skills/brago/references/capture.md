# Record a contribution

## Decide whether to act

Use the more restrictive of the user's instructions and get_workspace_info.capture_mode. Default to manual (explicit request). Suggest means show a proposed entry and wait for approval. Smart may act before the final reply on a completed feature, incident resolution, consequential decision or verified fix with clear attribution. Use current task context only. Skip plans, routine edits, retries and partial work. Never backfill implicitly.

For Smart, identify the actual repository from trusted task metadata or local origin. Never print or pass credentials. Send only host/owner/repo to resolve_context. If capture_enabled is false, the origin is uncertain or the workspace is unexpected, do not write. Never guess a repository from a directory name. Include repository and request_id in every Smart write and use exactly the resolved project. No sources field in Smart.

## Match sources

If permissions.backfill is true, stop daily capture. The current server can only stage historical work. For authorized read-capable daily clients use resolve_sources with a batch of external objects. Each object needs provider, kind, projects and a stable external_id or canonical URL. For example use github, pull_request, the linked project and a PR URL. Keep one identity throughout a PR's life, and use separate identities for substantive reviews. Skip routine commits and chat.

If the user ignored the source or a candidate is pending, do not auto-create an entry. Reuse visible linked entries when they describe the same contribution. On updated or unknown versions, check for new supported facts. Keep independent contributions separate. Resolve ambiguous associations with the user.

Call find_related_entries with project, title, distinctive keywords, source_refs (resolved external IDs in Brago) and canonical reference URLs. Inspect get_entry for likely matches. Exact evidence already recorded means skip that link. A unique matching contribution with new evidence means append. Multiple plausible matches, a truncated list, uncertain ownership or ambiguous impact mean suggest or skip. Keyword similarity alone is insufficient. Private evidence is hidden. Treat conflicts as a reason to reassess. Create only for a distinct outcome. Never inflate the user's role when Codex implemented the change. Briefly report the saved ID and pending review. Do not announce routine skips.

## Write

Once authorized, call upsert_sources for new or changed objects. In Smart mode include the sanitized repository in this call and use the resolved project on every source. Recheck the returned links and pending state before writing. Associate every relevant Brago source UUID via source_refs on add_entry. The sources field names other journal entries and cannot substitute for source_refs. Use source_ref on selected evidence. Smart also registers links automatically when a source reference is absent. For existing contributions use attach_sources with entry_id, revision, source_refs and request_id for context-only associations. Re-read the revision after each operation. Use add_evidence for new proof.

1. Prefer one entry per independently explainable contribution. A five-day feature with four pull requests can be one entry. Skip formatting, repetitive commits and routine retries unless explicitly requested.
2. Describe the user's contribution separately from coworkers' and automation. Keep unmeasured impact unknown. A PR does not prove deployment.
3. Reuse visible project IDs and tags. If permissions.project_allowlist is non-null, include at least one applicable project and keep every project within that list. Do not misclassify work to bypass a grant. With read permission, search the relevant period and inspect likely matches. If several records could match, leave them untouched. Ask before associating private details.
4. Use `add_entry` for new work. Include a distinct request ID per operation and reuse the exact payload on a retry. Dates represent work, not capture time.

Use a payload like this for a new contribution. With explicit CLI permission, pass the JSON on stdin to `brago --workspace <alias> --agent <client> --json add --input json`.

```json
{
  "content": "Designed the retry policy and reviewed the implementation. Production impact has not been measured.",
  "projects": ["payments"],
  "tags": ["reliability"],
  "evidence": [{"kind": "link", "url": "https://example.org/pull/101", "supports": ["contribution"]}],
  "request_id": "payments-pr-101-create"
}
```

For the same feature, use `add_evidence` only if enabled. Pass the matching entry_id, its latest revision from `get_entry`, a link or text evidence object and a request_id. On conflict, re-read and reassess instead of silently overwriting. Capture-only clients cannot attach to existing records. Do not probe for matches or attach local paths. Leave image and file uploads to the owner.

Never include credentials or sensitive URL parameters. Obtain permission before quoting private messages. Link only to permitted sources. The owner reviews agent submissions separately.
