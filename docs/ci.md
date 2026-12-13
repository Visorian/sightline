# CI pipelines

Interface checks run directly on Git checkouts and portable graph files without an index, embedding key, or network access beyond downloading Sightline and published graph artifacts.

## Release binaries

GitHub releases attach two Linux x86_64 binaries built on Ubuntu 22.04, each with a `.sha256` file. Both require glibc 2.34 or newer (Ubuntu 22.04, Debian 12, RHEL 9, and later).

- **`sightline-ci-x86_64-linux`** is the slim CI build, roughly one-fifth the size of the full binary. Version 0.6.0 includes `graph`, `flows`, `diff`, `init`, `model`, `diagram`, `impact` and `evidence`. Check the commands in your pinned release with `sightline --help`. Unsupported commands (`index`, `ask`, `mcp`, `replay`, benchmark commands) and `--db` exit `2` with a message naming the full build. Releases include this binary from `v0.2.0` onward (`v0.1.0` shipped the full build only).
- **`sightline-x86_64-linux`** is the full build with every command.

To build from source, run `cargo build --release` for the full binary or `cargo build --release --no-default-features` for the slim binary.

## Pull request checks and interface diff

This workflow checks a consumer repository (`shop`) against a portable graph published by `billing`. `SIGHTLINE_TOKEN` needs read access to Sightline releases, and `BILLING_TOKEN` needs read access to `billing`'s workflow artifacts.

The job compares the pull request merge commit (`github.sha`) against its first parent (`HEAD^1`, the base branch tip) using `fetch-depth: 2`. Both commits contain everything already merged to the base branch, so base changes never appear as removals and conflicts with recent base commits surface immediately. Using the base tip's report as `--baseline` keeps existing findings out of the gate unless an exception has expired. Run [model review](model.md#run-the-review) and the check job periodically to catch deadlines between commits.

Fork pull requests lack secrets and receive a read-only token, so `if:` skips the job for forks instead of exposing secrets via `pull_request_target`. Run checks on the base branch after merging fork pull requests.

```yaml
name: Interfaces
on: pull_request
permissions:
  contents: read
  pull-requests: write
concurrency:
  group: interfaces-${{ github.event.pull_request.number }}
  cancel-in-progress: true
jobs:
  interfaces:
    if: github.event.pull_request.head.repo.full_name == github.repository
    runs-on: ubuntu-24.04
    timeout-minutes: 10
    env:
      SIGHTLINE_VERSION: v0.6.0
      HEAD: ${{ github.sha }}
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          fetch-depth: 2
          persist-credentials: false
      - name: Take the base branch tip the merge commit sits on
        run: echo "BASE=$(git rev-parse HEAD^1)" >> "$GITHUB_ENV"
      - name: Install sightline
        env:
          GH_TOKEN: ${{ secrets.SIGHTLINE_TOKEN }}
        run: |
          mkdir -p "$RUNNER_TEMP/bin"
          gh release download "$SIGHTLINE_VERSION" --repo Visorian/sightline --dir "$RUNNER_TEMP" \
            --pattern 'sightline-ci-x86_64-linux*'
          (cd "$RUNNER_TEMP" && sha256sum -c sightline-ci-x86_64-linux.sha256)
          install -m 755 "$RUNNER_TEMP/sightline-ci-x86_64-linux" "$RUNNER_TEMP/bin/sightline"
          echo "$RUNNER_TEMP/bin" >> "$GITHUB_PATH"
      - name: Fetch the billing graph this release reads
        env:
          GH_TOKEN: ${{ secrets.BILLING_TOKEN }}
        run: |
          name="sightline-graph-$(sightline graph --format-id)"
          id=$(gh api "repos/example/billing/actions/artifacts?name=$name&per_page=100" --jq \
            '[.artifacts[] | select((.expired | not) and .workflow_run.head_branch == "main")]
             | max_by(.created_at) | .id // empty')
          if [ -z "$id" ]; then
            echo "example/billing publishes no $name; see the upgrade order in sightline's CI docs" >&2
            exit 1
          fi
          gh api "repos/example/billing/actions/artifacts/$id/zip" > "$RUNNER_TEMP/graph.zip"
          unzip -q "$RUNNER_TEMP/graph.zip" -d "$RUNNER_TEMP"
      - name: Check
        run: |
          sightline flows --repo "shop=.@$BASE" --graph "billing=$RUNNER_TEMP/billing.graph" \
            --check --json > "$RUNNER_TEMP/base.json" || [ $? -eq 1 ]
          sightline flows --repo "shop=.@$HEAD" --graph "billing=$RUNNER_TEMP/billing.graph" \
            --check --baseline "$RUNNER_TEMP/base.json"
      - name: Interface diff
        if: ${{ !cancelled() }}
        env:
          GH_TOKEN: ${{ github.token }}
          PR: ${{ github.event.pull_request.number }}
        run: |
          sightline diff --repo shop=. --base "$BASE" --head "$HEAD" \
            --graph "billing=$RUNNER_TEMP/billing.graph" > interface-diff.md
          cat interface-diff.md >> "$GITHUB_STEP_SUMMARY"
          gh pr comment "$PR" --repo "$GITHUB_REPOSITORY" --body-file interface-diff.md \
            --edit-last --create-if-none
```

Notes on customizing this workflow:

- Name every repository explicitly (`shop=`, `billing=`) unless its `.sightline.toml` sets `name`, because finding IDs embed the repository name.
- `flows --check` applies each revision's own `.sightline-checks.toml`, while `diff` applies base's file to both revisions. Protect `.sightline-checks.toml` with `CODEOWNERS` so rule edits require review.
- `|| [ $? -eq 1 ]` allows existing findings in the base report while still failing the step on errors (exit `2`). To keep findings baselined permanently across runs, commit a baseline report and pass it to `--baseline`.
- Drop the `gh pr comment` command to write the diff to the job summary only, or pass `--fail-on-new` to `sightline diff` to make `diff` the gating step instead of `flows --check`. Use `diff --json` when feeding an automated reviewer or artifact.

## Threat model review

Run `sightline model --repo .` on a checked-out revision to check `docs/threat-model/` for draft decisions, expired approvals and stale generated content. Pass `--checks .sightline-checks.toml` if the project uses rule references. Keep `--sync` for authoring.

For [`sightline impact`](impact.md), fetch the target tip, the PR head, and enough of both histories to reach their merge base. Pass the original PR head and target SHAs. The merge commit and its first parent used above describe a different comparison.

To share a review, export a [standalone HTML diagram](diagram.md) with the merge base and PR head. Use a trusted copy of diagram-canvas 1.8.0. The viewer embeds repository paths and design decisions. Restrict the artifact to readers of the repository.

## Publishing a graph for other repositories

A repository whose interfaces other repositories join publishes its portable graph on every push to its default branch, named after `sightline graph --format-id`.

```yaml
name: Interface graph
on:
  push:
    branches: [main]
permissions:
  contents: read
concurrency:
  group: interface-graph
  cancel-in-progress: true
jobs:
  graph:
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      # Install sightline-ci-x86_64-linux as in the PR workflow above.
      - id: graph
        run: |
          sightline graph --repo billing=. --out billing.graph
          echo "format=$(sightline graph --format-id)" >> "$GITHUB_OUTPUT"
      - uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: sightline-graph-${{ steps.graph.outputs.format }}
          path: billing.graph
```

The graph file records its full commit SHA, so citations into it name the exact commit it came from and `diff` displays that revision in its header. Consumers that check out the other repository directly can pass `--repo` instead of `--graph`.

### Upgrading across format changes

Consumers fetch only artifacts matching their own `--format-id`, so publishers and consumers upgrade independently whenever the format ID stays unchanged. When a Sightline release changes `--format-id`, upgrade in this order:

1. Update the publisher workflow to publish with both the old and new Sightline versions (for example via a strategy matrix) so both artifact names stay fresh.
2. Upgrade each consumer repository to the new release.
3. Remove the old version from the publisher once no consumer uses it.

If a consumer upgrades first, it fails with a message naming the missing artifact instead of reading an incompatible graph. If a publisher drops the old version too early, consumers still on the older release keep reading the last old-format artifact until GitHub's artifact retention period expires. Run the publisher workflow at least once within the repository's artifact retention period.

## Indexing and asking in CI

Indexing and asking require the full binary (`sightline-x86_64-linux`). Keep the workspace outside the checkout, cache it with `actions/cache` keyed per commit with a prefix restore key, and pass the embedding API key via `--key-env`. `index` reuses unchanged vectors from retained snapshots in the cached workspace, and `ask` reads the variable name recorded in the snapshot.

Snapshots written by `v0.1.0` contain an older full-text index format that newer releases cannot read. Reading such a workspace prompts a re-index, and the first `index` run re-embeds the corpus once.

```yaml
      - uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: ${{ runner.temp }}/sightline-ws
          key: sightline-ws-${{ github.sha }}
          restore-keys: sightline-ws-
      - name: Index and ask
        env:
          EMBEDDING_KEY: ${{ secrets.EMBEDDING_KEY }}
        run: |
          sightline index --repo . --db "$RUNNER_TEMP/sightline-ws" --key-env EMBEDDING_KEY
          sightline ask --change "$(git log -1 --format=%B)" --db "$RUNNER_TEMP/sightline-ws" --json \
            > context.json
```
