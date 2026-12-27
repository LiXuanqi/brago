# Record a contribution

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
