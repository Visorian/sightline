# Fuzz the interface graph reader

Run this command at the repository root. It uses the pinned Rust toolchain and runs 100,000 inputs through both the JSON and YAML readers. The target checks that every parsed value has a positive first line and ends on or after that line.

```nu
nix develop .#ci -c nix shell --inputs-from . nixpkgs#cargo-fuzz -c cargo fuzz run --sanitizer none documents fuzz/corpus/documents fuzz/seeds -- -create_missing_dirs=1 -runs=100000
```

The stable compiler supports coverage feedback with `--sanitizer none`. The fuzzer starts with the examples in `fuzz/seeds` and stores new inputs in `fuzz/corpus/documents`. If it finds a crash, it saves the input in `fuzz/artifacts/documents` and prints the command to reproduce it.
