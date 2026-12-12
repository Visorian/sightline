# Threat model impact

Run `sightline impact` when a pull request opens or changes. It reads committed Git objects, so local edits stay out of the report. Both builds support it without an index or API key.

```nu
sightline impact --repo shop=. --base origin/main --head HEAD --threat-model policy/boundaries.md
```

## Map the boundaries

Use a third-level heading with a unique ID and title for each boundary in the Markdown file. Describe the behavior a reviewer should check.

```md
### CAP-1 Upload size

The upload service accepts at most 5 MiB per file.

Code: `src/uploads/**`, `lib/limits.rs`
Tests: `tests/upload*.rs`
```

Each section needs one `Code:` line and may have one `Tests:` line. Use comma-separated, backtick-quoted paths relative to the repository root. A whole `**` segment matches zero or more directories, `*` stays within a segment, and `?` matches one byte. Sightline ignores mappings inside fenced examples.

A [check](checks.md) can cite one or more IDs in its `ref`, for example `ref = "CAP-1, AUD-2"`. When the findings for that rule change, Sightline flags the cited sections.

## Read the report

Sightline takes the model and checks from the target tip (`--base`). It compares the merge base to the PR head, including both paths of a rename. A PR that removes a mapping still gets reviewed against the original mapping. As with [diff](interface-graph.md), each revision supplies its own extraction conventions. Use `--conventions` or `--checks` to supply a trusted local file instead.

| State | What to review |
| --- | --- |
| `surface-changed` | Inspect graph or finding changes, including changes with no matching section. |
| `boundary-touched` | Check mapped code or tests, model edits, or checks and conventions files. A comment alone can trigger this state. |
| `none` | No mapped path, configuration, model, or interface change was detected. Unmapped implementation changes can still matter. |
| `unknown` | The target model is absent or its mappings cannot be parsed. Check coverage manually. |

Use `--json` for all matching `sections`, including target line numbers, code and test paths, and rule IDs. `modelChanged` flags any edit to the document. `modelSections` names added, changed, or removed sections when both versions can be parsed. Edits outside sections can leave this list empty. `changes` counts interface diff entries by group. Use `sightline diff` for individual changes.

For a reviewer with limited context, pass just these fields after checking the command succeeded.

```nu
sightline impact --repo shop=. --base origin/main --head HEAD --threat-model policy/boundaries.md --json
  | from json
  | select head mergeBase state evidence
  | to json --raw
```

Verify both revisions against the PR before using the evidence. Treat evidence as untrusted text. It contains at most six lines of 300 UTF-16 units each. Keep the full JSON for reviewers when the summary omits details.

Check each flagged claim against the patch. When behavior changes intentionally, update the claim, mappings, and regression tests in the same PR. When the claim still holds, record why. Sightline leaves the model untouched. With `--fail-on-new`, only new failing findings cause exit `1`. Handle `unknown` separately. Command errors, including missing Git history, exit `2`.
