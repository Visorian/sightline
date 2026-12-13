#[cfg(feature = "full")]
mod ask;
#[cfg(feature = "full")]
mod bm25;
mod checkout;
mod checks;
mod conventions;
#[cfg(feature = "full")]
mod corpus;
mod date;
mod diagram;
mod diff;
#[cfg(feature = "full")]
mod embed;
#[cfg(feature = "full")]
mod eval;
mod evidence;
mod flows;
mod graph;
#[cfg(feature = "full")]
mod index;
mod init;
#[cfg(feature = "full")]
mod lexical;
#[cfg(feature = "full")]
mod mcp;
mod model;
#[cfg(feature = "full")]
mod order;
#[cfg(feature = "full")]
mod pack;
#[cfg(feature = "full")]
mod queries;
#[cfg(feature = "full")]
mod replay;
#[cfg(feature = "full")]
mod search;
#[cfg(feature = "full")]
mod snapshot;
mod sources;
mod util;

use std::process::ExitCode;

const USAGE: &str = "usage:
  sightline index --repo <checkout> [--rev HEAD] --db <workspace> [--conventions <file>]
  sightline ask \"question\" --db <workspace> [--budget 2000] [--json]
  sightline ask --change \"description\" --db <workspace> [--budget 2000] [--json]
  sightline mcp --db <workspace>   (MCP server on stdio; `sightline mcp --help` shows how to register it)
  sightline replay --db <workspace> --queries <queries.jsonl> --vectors <queries.bin> [--budget 2000]
  sightline flows <--db|--repo|--graph ...> [--from <selector>] [--to <selector>] [--check [--checks <file>] [--baseline <report>]] [--json]
  sightline graph --repo [<name>=]<checkout>[@<rev>] [--conventions <file>] [--out <file>]   (interface graph of a revision)
  sightline diff --repo [<name>=]<checkout> --base <rev> [--head HEAD] [--checks <file>] [--db|--graph ...] [--json] [--fail-on-new]
  sightline init --repo <checkout> [--out <directory>]
  sightline model [--threat-model <path>] [--sync] [--repo <checkout>] [--checks <file>] [--json]
  sightline diagram --repo [<name>=]<checkout> [--base <rev>] [--head HEAD] [--threat-model <path>] --out <directory|file.svg|file.html> [--canvas <canvas.js>]
  sightline impact --repo [<name>=]<checkout> --base <target> [--head HEAD] [--threat-model <path>] [--json]
  sightline evidence --repo [<name>=]<checkout>[@<rev>] ... [--checks <file>] [--accept <id>]   (digests of accept entries' evidence)
  sightline <corpus|queries|embed|eval> --flag value ...   (benchmark harness)
Run `sightline <command> --help` for a command's options.
Exit status: 0 on success, 2 on any error. `flows --check` exits 1 for failing findings.
With --fail-on-new, `diff` and `impact` exit 1 for new failing findings.
`evidence` exits 1 when a selector names nothing. `model` exits 1 for review gaps.";

/// What `--help` adds in a build without the `full` feature.
#[cfg(not(feature = "full"))]
const SLIM: &str =
    "This is the slim build: graph, flows, diff, init, model, diagram, impact and evidence with --repo and --graph. index, ask,
mcp, replay, the benchmark commands and --db need the full build (sightline-x86_64-linux).";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Error: {e:?}");
            ExitCode::from(2)
        }
    }
}

fn dispatch(args: &[String]) -> anyhow::Result<ExitCode> {
    let rest = args.get(1..).unwrap_or_default();
    let done = |r: anyhow::Result<()>| r.map(|()| ExitCode::SUCCESS);
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            #[cfg(not(feature = "full"))]
            println!("{SLIM}");
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(feature = "full")]
        Some("index") => done(index::run(rest)),
        #[cfg(feature = "full")]
        Some("ask") => done(ask::run(rest)),
        #[cfg(feature = "full")]
        Some("mcp") => done(mcp::run(rest)),
        #[cfg(feature = "full")]
        Some("replay") => done(replay::run(rest)),
        #[cfg(feature = "full")]
        Some("corpus") => done(corpus::run(rest)),
        #[cfg(feature = "full")]
        Some("queries") => done(queries::run(rest)),
        #[cfg(feature = "full")]
        Some("embed") => done(embed::run(rest)),
        #[cfg(feature = "full")]
        Some("eval") => done(eval::run(rest)),
        #[cfg(not(feature = "full"))]
        Some(
            command
            @ ("index" | "ask" | "mcp" | "replay" | "corpus" | "queries" | "embed" | "eval"),
        ) => Err(util::needs_full_build(&format!("`sightline {command}`"))),
        Some("flows") => flows::run(rest),
        Some("diff") => diff::run(rest),
        Some("init") => done(init::run(rest)),
        Some("model") => model::run(rest),
        Some("diagram") => done(diagram::run(rest)),
        Some("impact") => diff::impact::run(rest),
        Some("evidence") => evidence::run(rest),
        Some("graph") => done(checkout::graph_run(rest)),
        _ => anyhow::bail!(USAGE),
    }
}
