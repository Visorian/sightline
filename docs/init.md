# Start a threat model

Run this at the root of a Git checkout with at least one commit. Both builds work offline.

```nu
sightline init --repo .
```

Sightline reads the source at `HEAD` and uses the working copy of [`.sightline.toml`](conventions.md) if present. It keeps existing configuration files and creates missing ones.

The default `docs/threat-model/` directory contains a `README.md` for the whole system and one `TM-*.md` page per proposed decision. Each page includes a diagram derived from its flow table. Sightline leaves unknowns as `TBD` and omits connections with an unknown endpoint.

Use `--out policy/model` for another directory relative to the repository root. Pass `--threat-model policy/model` to subsequent commands from that root. If the output directory or the older `docs/threat-model.md` exists, `init` leaves the checkout unchanged.

## Review the draft

Start with the people who own each service and its data.

1. Compare the proposed services, gateways and calls with the deployed system. Add missing clients, queues, workers, data stores and third parties. Record who controls each side of a trust boundary, how callers prove their identity and which assumptions the design depends on.
2. Identify the data each flow carries. State its sensitivity, retention period and deletion policy. Split a page when a boundary needs separate decisions. Keep IDs stable once reviewers and rules use them.
3. For each threat, describe the unwanted outcome, likelihood, impact, mitigation and residual risk. Identify a test or other evidence that would reveal a broken control. Name the owner, set review dates and record changes or incidents that require earlier review. Follow the [model review guide](model.md) for accepted risks.
4. Check the [path mappings](impact.md). Sightline proposes `Code:` paths from graph citations and `Tests:` paths from the same package. A proposed test may exercise unrelated code. Replace it with the tests that verify this claim. A directory glob includes future files in that directory.

When Sightline finds no interfaces, it lists tracked paths for manual review. Narrow those mappings and add any [conventions](conventions.md) the graph needs. Check for unresolved calls with `sightline flows --repo . --conventions .sightline.toml --check`.

## Check the files before committing

```nu
sightline model --repo . --checks .sightline-checks.toml --sync
sightline flows --repo . --conventions .sightline.toml --check --checks .sightline-checks.toml
```

The first command refreshes the diagrams and linked index, then exits with `1` while drafts or missing decisions remain. Keep unconfirmed decisions in draft until an owner reviews them. The second runs the [checks](checks.md) against committed source using the local files. When Sightline finds multiple services, a new checks file proposes an advisory service cycle rule. Confirm trust zones before declaring them. The generator never accepts a risk or suppresses a finding.

Commit the reviewed files together. For subsequent changes, run [`sightline impact`](impact.md) against a target branch that already contains the model. Update affected decisions, tests and checks with the code.
