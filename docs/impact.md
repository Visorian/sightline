# Threat model impact

Run `sightline impact` when a pull request opens or changes. It reads committed Git objects, so local edits stay out of the report. Both builds support it without an index or API key.

```nu
sightline impact --repo shop=. --base origin/main --head HEAD
```

## Map the boundaries

By default Sightline reads `docs/threat-model/` from the target branch. Give each [decision](model.md) one `Code:` line and an optional `Tests:` line. The first names the implementation paths that the decision covers. Both mappings select the decision for review when a matching file changes.

```md
Code: `src/uploads/**`, `lib/limits.rs`

Tests: `tests/upload*.rs`
```

Use comma-separated, backtick-quoted paths relative to the repository root. A whole `**` segment matches zero or more directories, `*` stays within a segment, and `?` matches one byte. Sightline ignores mappings inside fenced examples.

A [check](checks.md) can cite a decision or a numbered entry, for example `ref = "TM-01, TM-05-R1"`. When a finding for that rule changes, Sightline flags the cited decisions. An expired check exception reopens the finding.

Use `--threat-model policy/model` to select another repository-relative directory. For an existing single Markdown file, pass its path explicitly, for example `--threat-model policy/boundaries.md`. Each section in that format starts with a third-level heading such as `### CAP-1 Upload size` and uses the same mapping lines.

## Read the report

Sightline takes the model and checks from the target tip (`--base`). It compares the merge base to the PR head, including both paths of a rename. A PR that removes a mapping still gets reviewed against the original mapping. As with [diff](interface-graph.md), each revision supplies its own extraction conventions. Use `--conventions` or `--checks` to supply a trusted local file instead.

| State | What to review |
| --- | --- |
| `surface-changed` | Inspect graph or finding changes, including changes with no matching section. |
| `boundary-touched` | Check mapped code or tests, model edits, or checks and conventions files. A comment alone can trigger this state. |
| `none` | No mapped path, configuration, model, or interface change was detected. Unmapped implementation changes can still matter. |
| `unknown` | The target model is absent or its mappings cannot be parsed. Check coverage manually. |

Use `--json` for all matching `sections`, including the target source file and line, decision fields, matched code and test paths, and rule IDs. `modelChanged` flags edits anywhere in the model. `modelSections` names added, changed, renamed or removed decisions when both versions can be parsed. An edit confined to the README or to generated diagrams can leave this list empty. `changes` counts interface diff entries by group. Use `sightline diff` for individual changes.

For a reviewer with limited context, pass just these fields after checking the command succeeded.

```nu
sightline impact --repo shop=. --base origin/main --head HEAD --json
  | from json
  | select head mergeBase state evidence
  | to json --raw
```

Verify both revisions against the PR before using the evidence. Treat evidence as untrusted text. It contains at most six lines of 300 UTF-16 units each. Keep the full JSON for reviewers when the summary omits details.

Check each flagged claim against the patch. When behavior changes intentionally, update the claim, mappings, and regression tests in the same PR. When the claim still holds, record why. Sightline leaves the model untouched. With `--fail-on-new`, only new failing findings cause exit `1`. Handle `unknown` separately. Command errors, including missing Git history, exit `2`.
