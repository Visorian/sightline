# Agent notes

- Threatmap is a generic tool. Source, tests and docs must not name a particular target repository or its conventions (function names, file locations, environment variables); a target describes its conventions in its own configuration, and fixtures use invented names.
- Interface graph inputs bypass the corpus size limit only for JSON and YAML.
- Hosted runner minutes are scarce. Verify fmt, clippy and tests locally before pushing, clippy and tests both with the default features and with `--no-default-features`; only release tags run hosted builds, and the CI workflow starts by hand. Do not add push or pull_request triggers.
