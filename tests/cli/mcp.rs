//! `threatmap mcp` driven over stdio with raw JSON-RPC frames, as an MCP client sends them.

use super::*;
use std::process::{ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, channel};

/// A running `threatmap mcp`; killed when dropped, so a failing test leaves no server behind.
pub(crate) struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stderr: PathBuf,
    next_id: u64,
    /// Responses that arrived while another one was awaited, by request id.
    pending: std::collections::HashMap<u64, Value>,
    /// The server's instructions from the initialize handshake.
    instructions: String,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Mcp {
    /// Starts the server for `db` and completes the initialize handshake.
    fn start(db: &Path, tmp: &TempDir) -> Self {
        Self::start_with(&["--db", db.to_str().unwrap()], tmp)
    }

    /// Starts the server with `args` after `mcp` and completes the initialize handshake.
    pub(crate) fn start_with(args: &[&str], tmp: &TempDir) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let stderr = tmp.path(&format!("mcp-{}.stderr", N.fetch_add(1, Ordering::Relaxed)));
        let mut all = vec!["mcp"];
        all.extend(args);
        let mut child = plain(&all)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&stderr).unwrap())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut m = Self {
            child,
            stdin,
            lines,
            stderr,
            next_id: 0,
            pending: Default::default(),
            instructions: String::new(),
        };
        let init = m.request(
            "initialize",
            serde_json::json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "threatmap-test", "version": "0" }
            }),
        );
        let result = &init["result"];
        assert_eq!(result["serverInfo"]["name"], "threatmap", "{init}");
        assert!(result["capabilities"]["tools"].is_object(), "{init}");
        m.instructions = result["instructions"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        m.send(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        m
    }

    fn send(&mut self, frame: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{frame}").unwrap();
        stdin.flush().unwrap();
    }

    /// Sends a request and returns its response.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params);
        self.response(id, Duration::from_secs(60))
            .unwrap_or_else(|| panic!("no response to {method}; stderr: {}", self.stderr()))
    }

    /// Sends a request without waiting for its response; returns its id.
    fn send_request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        }));
        id
    }

    /// The response to request `id`, or `None` if none arrives within `wait`. Responses to
    /// other requests are kept for later. Every line the server writes must be a JSON-RPC
    /// frame: stdout carries nothing else.
    fn response(&mut self, id: u64, wait: Duration) -> Option<Value> {
        let deadline = Instant::now() + wait;
        loop {
            if let Some(frame) = self.pending.remove(&id) {
                return Some(frame);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            let line = self.lines.recv_timeout(left).ok()?;
            let frame: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("stdout line is not JSON ({e}): {line}"));
            assert_eq!(frame["jsonrpc"], "2.0", "{line}");
            if let Some(n) = frame["id"].as_u64() {
                self.pending.insert(n, frame);
            }
        }
    }

    /// The result of a successful `tools/call`.
    pub(crate) fn call(&mut self, tool: &str, args: Value) -> Value {
        let r = self.request(
            "tools/call",
            serde_json::json!({ "name": tool, "arguments": args }),
        );
        let result = r["result"].clone();
        assert_eq!(result["isError"], false, "{r}");
        result
    }

    /// The text of a tool error.
    pub(crate) fn call_fails(&mut self, tool: &str, args: Value) -> String {
        let r = self.request(
            "tools/call",
            serde_json::json!({ "name": tool, "arguments": args }),
        );
        assert_eq!(r["result"]["isError"], true, "{r}");
        text(&r["result"]).to_string()
    }

    /// Closes stdin, as a client does to end the session, and waits for the server to exit.
    fn close(&mut self) -> std::process::ExitStatus {
        drop(self.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "the server ignored the end of stdin"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn stderr(&self) -> String {
        std::fs::read_to_string(&self.stderr).unwrap()
    }
}

/// The single text block of a tool result.
pub(crate) fn text(result: &Value) -> &str {
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 1, "{result}");
    assert_eq!(content[0]["type"], "text");
    content[0]["text"].as_str().unwrap()
}

fn pack_args(query: &str, change: bool, budget: usize, json: bool) -> Value {
    serde_json::json!({
        "query": query,
        "change": change,
        "budget": budget,
        "format": if json { "json" } else { "markdown" },
    })
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn mcp_tells_callers_to_ask_each_workspace_its_part_of_a_question() {
    let tmp = TempDir::new("mcp-split");
    let (shop, billing) = (tmp.path("shop-ws"), tmp.path("billing-ws"));
    let mut mcp = Mcp::start_with(
        &[
            "--db",
            &format!("shop={}", shop.to_str().unwrap()),
            "--db",
            &format!("billing={}", billing.to_str().unwrap()),
        ],
        &tmp,
    );
    let listed = mcp.request("tools/list", serde_json::json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    for name in ["context_pack", "search_code"] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        let text = tool["description"].as_str().unwrap();
        assert!(
            text.contains("split a question that spans repositories into one call per workspace"),
            "{tool}"
        );
    }
    // The instructions name the workspaces a call's `repo` can pick.
    assert!(
        mcp.instructions
            .contains("one context_pack or search_code call per workspace")
            && mcp
                .instructions
                .ends_with(" The workspaces are shop, billing."),
        "{}",
        mcp.instructions
    );
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn mcp_lists_both_tools_and_context_pack_returns_the_ask_output() {
    let tmp = TempDir::new("mcp");
    let (repo, db) = (tmp.path("repo"), tmp.path("ws"));
    let stub = Stub::start();
    let sha = change_fixture(&repo);
    index(&repo, &sha, &db, &stub);
    let mut mcp = Mcp::start(&db, &tmp);

    let listed = mcp.request("tools/list", serde_json::json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["context_pack", "interfaces", "search_code"],
        "{listed}"
    );
    for t in tools.iter().filter(|t| t["name"] != "interfaces") {
        let schema = &t["inputSchema"];
        assert_eq!(schema["type"], "object", "{t}");
        assert_eq!(schema["required"], serde_json::json!(["query"]), "{t}");
        assert_eq!(schema["additionalProperties"], false, "{t}");
        assert_eq!(schema["properties"]["change"]["type"], "boolean", "{t}");
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{t}");
    }
    let pack = tools.iter().find(|t| t["name"] == "context_pack").unwrap();
    let props = &pack["inputSchema"]["properties"];
    assert_eq!(props["budget"]["default"], 2000, "{pack}");
    assert_eq!(props["budget"]["maximum"], 16000, "{pack}");
    assert_eq!(props["format"]["default"], "markdown", "{pack}");
    let search = tools.iter().find(|t| t["name"] == "search_code").unwrap();
    assert_eq!(search["inputSchema"]["properties"]["limit"]["default"], 20);
    assert!(
        search["outputSchema"]["properties"]["hits"].is_object(),
        "{search}"
    );

    // The same workspace, query, format and budget give the CLI's bytes, questions and
    // change descriptions alike.
    for (query, change) in [("visitor pass signing", false), (CHANGE, true)] {
        for budget in [300, 2000] {
            for json in [false, true] {
                let cli = if change {
                    run(change_cmd(query, &db, budget, json)).stdout
                } else {
                    run(ask_cmd(query, &db, budget, json)).stdout
                };
                let r = mcp.call("context_pack", pack_args(query, change, budget, json));
                assert_eq!(
                    text(&r),
                    String::from_utf8(cli).unwrap(),
                    "{query} change={change} budget={budget} json={json}"
                );
            }
        }
    }
    // Defaults: markdown at 2,000 tokens, a question.
    let r = mcp.call(
        "context_pack",
        serde_json::json!({ "query": "visitor pass signing" }),
    );
    let cli = run(ask_cmd("visitor pass signing", &db, 2000, false)).stdout;
    assert_eq!(text(&r).as_bytes(), cli);
    // A list after the excerpts, as `ask --list` prints it.
    let mut listing = pack_args("visitor pass signing", false, 300, true);
    listing["list"] = 3.into();
    let r = mcp.call("context_pack", listing);
    let mut cmd = ask_cmd("visitor pass signing", &db, 300, true);
    cmd.args(["--list", "3"]);
    let cli = run(cmd).stdout;
    assert_eq!(text(&r).as_bytes(), cli);
    let pack: Value = serde_json::from_str(text(&r)).unwrap();
    assert!(
        pack["listed"].as_array().is_some_and(|l| !l.is_empty()),
        "{pack}"
    );
    // The snapshot was loaded once for all calls, and the session ends with stdin.
    assert!(mcp.close().success(), "{}", mcp.stderr());
    assert_eq!(mcp.stderr().matches("loaded snapshot").count(), 1);
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn search_code_ranks_files_as_the_pack_does_with_full_citations() {
    let tmp = TempDir::new("mcp-search");
    let (repo, db) = (tmp.path("repo"), tmp.path("ws"));
    let stub = Stub::start();
    let sha = change_fixture(&repo);
    index(&repo, &sha, &db, &stub);
    let mut mcp = Mcp::start(&db, &tmp);

    // A change description: the fused order and ranks the CLI pack reports.
    let r = mcp.call(
        "search_code",
        serde_json::json!({ "query": CHANGE, "change": true, "limit": 5 }),
    );
    let out = &r["structuredContent"];
    assert_eq!(serde_json::from_str::<Value>(text(&r)).unwrap(), *out);
    assert_eq!(out["revision"], sha);
    assert_eq!(out["change"], true);
    assert_eq!(out["files"], 17);
    let hits = out["hits"].as_array().unwrap();
    let ranked: Vec<(&str, u64, u64, Value)> = hits
        .iter()
        .map(|h| {
            (
                h["path"].as_str().unwrap(),
                h["rank"].as_u64().unwrap(),
                h["fused"]["dense"].as_u64().unwrap(),
                h["fused"]["lexical"].clone(),
            )
        })
        .collect();
    assert_eq!(
        ranked,
        [
            ("docs/speed.md", 1, 1, Value::from(1)),
            ("docs/notes.md", 2, 2, Value::from(5)),
            ("docs/printer.md", 3, 3, Value::from(4)),
            ("src/cache.ts", 4, 17, Value::from(2)),
            ("src/lunar/print.ts", 5, 16, Value::from(3)),
        ]
    );
    let pack: Value =
        serde_json::from_slice(&run(change_cmd(CHANGE, &db, 8000, true)).stdout).unwrap();
    for (h, e) in hits.iter().zip(pack["excerpts"].as_array().unwrap()) {
        for k in ["rank", "path", "start_line", "end_line", "commit", "score"] {
            assert_eq!(h[k], e[k], "{k}: {h} vs {e}");
        }
    }

    // A question: cosine order, no fused ranks, the default limit, and the pack's leading files.
    let r = mcp.call(
        "search_code",
        serde_json::json!({ "query": "notes on speed" }),
    );
    let out = &r["structuredContent"];
    assert!(
        out["ranking"]
            .as_str()
            .unwrap()
            .starts_with("best window cosine after adding ")
    );
    let hits = out["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 17);
    let r = mcp.call(
        "search_code",
        serde_json::json!({ "query": "notes on speed", "limit": 3 }),
    );
    let top = r["structuredContent"]["hits"].as_array().unwrap().clone();
    assert_eq!(top[..], hits[..3]);
    assert!(
        top.iter()
            .all(|h| h.get("fused").is_none() && h["commit"] == sha)
    );
    let pack: Value =
        serde_json::from_slice(&run(ask_cmd("notes on speed", &db, 8000, true)).stdout).unwrap();
    for (h, e) in top.iter().zip(pack["excerpts"].as_array().unwrap()) {
        for k in ["rank", "path", "start_line", "end_line", "commit", "score"] {
            assert_eq!(h[k], e[k], "{k}: {h} vs {e}");
        }
    }
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn the_server_answers_from_a_revision_indexed_while_it_runs() {
    let tmp = TempDir::new("mcp-refresh");
    let (repo, db) = (tmp.path("repo"), tmp.path("ws"));
    let stub = Stub::start();
    let first = fixture(&repo);
    index(&repo, &first, &db, &stub);
    let mut mcp = Mcp::start(&db, &tmp);
    let question = "quasar telemetry relay";
    let r = mcp.call("context_pack", pack_args(question, false, 2000, true));
    let before: Value = serde_json::from_str(text(&r)).unwrap();
    assert_eq!(before["revision"], first);
    assert!(!text(&r).contains("src/relay.ts"));

    // Another process indexes a revision with a new file while the server runs.
    write(
        &repo,
        "src/relay.ts",
        "// quasar telemetry relay forwards frames\nexport const relay = quasarTelemetryRelay()\n",
    );
    let second = commit_all(&repo, "add relay");
    index(&repo, &second, &db, &stub);

    let r = mcp.call("context_pack", pack_args(question, false, 8000, true));
    let after: Value = serde_json::from_str(text(&r)).unwrap();
    assert_eq!(after["revision"], second);
    let relay = after["excerpts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "src/relay.ts")
        .unwrap_or_else(|| panic!("the new file is not in the pack: {after}"));
    assert_eq!(relay["commit"], second);
    assert!(
        relay["text"]
            .as_str()
            .unwrap()
            .contains("quasarTelemetryRelay()")
    );
    assert_eq!(
        text(&r).as_bytes(),
        run(ask_cmd(question, &db, 8000, true)).stdout
    );
    let r = mcp.call(
        "search_code",
        serde_json::json!({ "query": question, "limit": 100 }),
    );
    let hits = r["structuredContent"]["hits"].as_array().unwrap();
    assert!(hits.iter().all(|h| h["commit"] == second));
    assert!(hits.iter().any(|h| h["path"] == "src/relay.ts"));
    let log = mcp.stderr();
    assert_eq!(log.matches("loaded snapshot").count(), 2, "{log}");
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn tool_errors_are_reported_and_the_server_keeps_serving() {
    let tmp = TempDir::new("mcp-errors");
    let (repo, db) = (tmp.path("repo"), tmp.path("ws"));
    let stub = Stub::start();
    let sha = fixture(&repo);
    let mut mcp = Mcp::start(&db, &tmp);

    // No snapshot yet.
    let err = mcp.call_fails(
        "context_pack",
        serde_json::json!({ "query": "visitor pass" }),
    );
    assert!(err.contains("run `threatmap index` first"), "{err}");
    index(&repo, &sha, &db, &stub);

    // Budgets the pack cannot honour, before any provider request.
    let requests = stub.total_requests();
    let err = mcp.call_fails("context_pack", pack_args("visitor pass", false, 5, false));
    assert!(err.contains("budget 5 is below the"), "{err}");
    let err = mcp.call_fails("context_pack", pack_args("visitor pass", false, 0, false));
    assert!(err.contains("budget 0 is outside 1..=16000"), "{err}");
    let err = mcp.call_fails(
        "context_pack",
        pack_args("visitor pass", false, 16001, true),
    );
    assert!(err.contains("outside 1..=16000"), "{err}");
    let mut listing = pack_args("visitor pass", false, 2000, true);
    listing["list"] = 101.into();
    let err = mcp.call_fails("context_pack", listing);
    assert!(err.contains("list 101 is above 100 files"), "{err}");
    let err = mcp.call_fails(
        "context_pack",
        serde_json::json!({ "query": "visitor pass", "budget": -3 }),
    );
    assert!(
        err.contains("invalid arguments") && err.contains("-3"),
        "{err}"
    );
    let err = mcp.call_fails(
        "search_code",
        serde_json::json!({ "query": "visitor pass", "limit": 0 }),
    );
    assert!(err.contains("limit 0 is outside 1..=100"), "{err}");
    let err = mcp.call_fails(
        "search_code",
        serde_json::json!({ "query": "visitor pass", "budjet": 10 }),
    );
    assert!(err.contains("unknown field `budjet`"), "{err}");
    let err = mcp.call_fails("search_code", serde_json::json!({}));
    assert!(err.contains("missing field `query`"), "{err}");
    assert_eq!(stub.total_requests(), requests);

    // A provider answer that does not fit the snapshot.
    stub.set(|s| s.dims_override = Some(("wrong dims marker".into(), 3)));
    let err = mcp.call_fails(
        "search_code",
        serde_json::json!({ "query": "wrong dims marker" }),
    );
    assert!(err.contains("3-dimensional query vector"), "{err}");

    // An unknown tool is a protocol error.
    let r = mcp.request(
        "tools/call",
        serde_json::json!({ "name": "nope", "arguments": {} }),
    );
    assert!(
        r["error"]["message"].as_str().unwrap().contains("nope"),
        "{r}"
    );

    // The server still answers.
    let r = mcp.call(
        "context_pack",
        pack_args("visitor pass", false, 2000, false),
    );
    assert_eq!(
        text(&r).as_bytes(),
        run(ask_cmd("visitor pass", &db, 2000, false)).stdout
    );
    assert!(mcp.child.try_wait().unwrap().is_none());
}

#[test]
#[cfg_attr(not(feature = "full"), ignore = "needs the full build")]
fn a_call_with_a_cached_vector_answers_while_another_waits_for_the_provider() {
    let tmp = TempDir::new("mcp-concurrent");
    let (repo, db) = (tmp.path("repo"), tmp.path("ws"));
    let stub = Stub::start();
    let sha = fixture(&repo);
    index(&repo, &sha, &db, &stub);

    // The server reuses the query-cache entry the CLI wrote.
    let cached = "where is the proof verified before trust";
    let cli = run(ask_cmd(cached, &db, 2000, true)).stdout;
    assert_eq!(stub.requests_with(cached), 1);
    let mut mcp = Mcp::start(&db, &tmp);
    let r = mcp.call("context_pack", pack_args(cached, false, 2000, true));
    assert_eq!(text(&r).as_bytes(), cli);
    assert_eq!(stub.requests_with(cached), 1);

    // One call waits for the provider; a call whose vector is cached still answers.
    stub.hold("held marker");
    let slow = mcp.send_request(
        "tools/call",
        serde_json::json!({ "name": "search_code", "arguments": { "query": "held marker question" } }),
    );
    stub.wait_held(1);
    let fast = mcp.send_request(
        "tools/call",
        serde_json::json!({ "name": "context_pack", "arguments": pack_args(cached, false, 2000, true) }),
    );
    let answered = mcp.response(fast, Duration::from_secs(20));
    let still_waiting = mcp.response(slow, Duration::ZERO).is_none();
    stub.release();
    let r = answered.expect("a cached call waited for another call's provider request");
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(text(&r["result"]).as_bytes(), cli);
    assert!(
        still_waiting,
        "the held call answered before its provider request was released"
    );
    let r = mcp
        .response(slow, Duration::from_secs(60))
        .expect("the held call never answered");
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(stub.requests_with(cached), 1);
}
