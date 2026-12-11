//! Evidence an accept entry rests on, and `sightline evidence`, which prints its digests.
//!
//! An `[[accept]]` entry may pin its reason to `evidence`: selectors of files and of the callers
//! of functions, each with the digest it recorded. A file's digest is its Git blob id. A
//! function's is a SHA-256 over the records of every module that may reach it (see
//! [`crate::graph::ts::Ctx::references`]): of a module the resolver proves reaches it only
//! through direct calls, each call's path, kind and argument shape; of any other, its path and
//! blob id; framed by length prefixes and sorted. When a digest differs at the revision checked,
//! or a selector names nothing there, the entry no longer holds its findings. Only a graph built
//! from a checkout's blobs (`--repo`) has digests; a `--db` workspace or a `--graph` file holds
//! no blobs or syntax trees, so an entry with evidence holds nothing there.

use crate::checks::{Accept, Checks};
use crate::flows::Repo;
use crate::graph::{
    BaseUrl, Found, Reference, SCRIPT_EXTS, TsConfigs, has_word, quotes_stem, unescape,
};
use crate::util::{Args, Spec};
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::{self, Write as _};
use std::process::{Command, ExitCode};

/// What an evidence selector names in one repository.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Selector {
    /// A tracked file, by its path from the repository root: digested as its Git blob id.
    File(String),
    /// The references to the function module `0` exports or declares at its top level as `1`.
    Callers(String, String),
}

/// `p` when it is a path from the repository root: no leading `/` and no empty, `.` or `..`
/// segment.
fn repo_path(p: &str) -> Result<String, String> {
    if p.starts_with('/') || p.split('/').any(|s| matches!(s, "" | "." | "..")) {
        return Err(format!(
            "takes a path from the repository root, without a leading `/` or empty, `.` or `..` \
             segments; {p:?} is none"
        ));
    }
    Ok(p.to_string())
}

impl Selector {
    /// `file:<path>` or `callers:<module path>#<function>`.
    fn parse(s: &str) -> Result<Self, String> {
        match s.split_once(':') {
            Some(("file", path)) if !path.trim().is_empty() => Ok(Self::File(repo_path(path)?)),
            Some(("callers", v)) => match v.rsplit_once('#') {
                Some((module, function)) if !module.is_empty() && !function.is_empty() => {
                    Ok(Self::Callers(repo_path(module)?, function.to_string()))
                }
                _ => Err("takes callers:<module path>#<function>".into()),
            },
            _ => Err("is no evidence selector: give file:<path> or \
                      callers:<module path>#<function>, each with an optional <repo>: prefix"
                .into()),
        }
    }
}

impl fmt::Display for Selector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "file:{path}"),
            Self::Callers(module, function) => write!(f, "callers:{module}#{function}"),
        }
    }
}

/// One evidence selector of an accept entry and the digest it recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The selector as the entry writes it.
    pub text: String,
    /// The repository a `<repo>:` prefix names.
    pub repo: Option<String>,
    pub selector: Selector,
    /// The recorded digest; empty when none is recorded yet.
    pub recorded: String,
}

impl Evidence {
    /// `[<repo>:]<selector>` with the digest recorded for it, lowercase hex or empty. A text
    /// starting `file:` or `callers:` is a selector without a prefix, so a repository named
    /// `file` or `callers` cannot be named by one.
    pub fn parse(text: &str, recorded: String) -> Result<Self, String> {
        let (repo, selector) = match text.split_once(':') {
            Some(("file" | "callers", _)) => (None, Selector::parse(text)?),
            Some((repo, rest)) if !repo.is_empty() => {
                (Some(repo.to_string()), Selector::parse(rest)?)
            }
            _ => (None, Selector::parse(text)?),
        };
        if !recorded
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(format!(
                "records {recorded:?}, which is no digest: `sightline evidence` prints it"
            ));
        }
        Ok(Self {
            text: text.to_string(),
            repo,
            selector,
            recorded,
        })
    }
}

/// What a selector pins at a revision: its digest, and for `callers:` the records it is taken
/// over.
#[derive(Clone, Debug)]
pub struct Pinned {
    pub digest: String,
    pub references: Vec<Reference>,
}

/// What each selector pins at a revision, or why it names nothing there.
pub type Digests = BTreeMap<Selector, Result<Pinned, String>>;

/// The name of the repository an entry's selector names: its prefix, else the repository whose
/// checks file carries the entry, else `first`.
fn repo_of<'a>(a: &'a Accept, e: &'a Evidence, first: Option<&'a str>) -> Option<&'a str> {
    e.repo.as_deref().or(a.owner.as_deref()).or(first)
}

/// The selectors the accept entries of `checks` name, by repository name; `first` names the
/// repository a selector of a `--checks` file without a prefix names.
pub fn wanted(checks: &Checks, first: Option<&str>) -> BTreeMap<String, BTreeSet<Selector>> {
    let mut out: BTreeMap<String, BTreeSet<Selector>> = BTreeMap::new();
    for a in &checks.accepts {
        for e in &a.evidence {
            if let Some(name) = repo_of(a, e, first) {
                out.entry(name.to_string())
                    .or_default()
                    .insert(e.selector.clone());
            }
        }
    }
    out
}

/// What `repos` pin now for evidence `e` of entry `a`, or why nothing.
pub fn current<'r>(repos: &'r [Repo], a: &Accept, e: &Evidence) -> Result<&'r Pinned, String> {
    let Some(name) = repo_of(a, e, repos.first().map(|r| r.name.as_str())) else {
        return Err("names no repository".into());
    };
    let Some(repo) = repos.iter().find(|r| r.name == name) else {
        return Err(format!("names {name}, which this run does not load"));
    };
    let Some(digests) = &repo.evidence else {
        return Err(format!(
            "cannot be checked: the graph of {name} comes from a --db workspace or a --graph \
             file, which hold no blobs or syntax trees; give it as --repo"
        ));
    };
    match digests.get(&e.selector) {
        Some(Ok(p)) => Ok(p),
        Some(Err(why)) => Err(format!("{why} at {}", repo.revision)),
        None => Err(format!("was not digested at {}", repo.revision)),
    }
}

/// A digest as findings show it.
fn short(d: &str) -> &str {
    d.get(..12).unwrap_or(d)
}

impl Accept {
    /// Why the entry's evidence does not hold in `repos`, naming each selector that changed or
    /// cannot be checked; `None` when every digest matches, or the entry carries no evidence.
    pub fn lapse(&self, repos: &[Repo]) -> Option<String> {
        let why: Vec<String> = self
            .evidence
            .iter()
            .filter_map(|e| {
                let what = match current(repos, self, e) {
                    Ok(now) if now.digest == e.recorded => return None,
                    Ok(now) if e.recorded.is_empty() => {
                        format!("records no digest; it is {} now", short(&now.digest))
                    }
                    Ok(now) => format!(
                        "changed: recorded {}, now {}",
                        short(&e.recorded),
                        short(&now.digest)
                    ),
                    Err(why) => why,
                };
                Some(format!("evidence `{}` {what}", e.text))
            })
            .collect();
        (!why.is_empty()).then(|| why.join("; "))
    }
}

/// The SHA-256, as lowercase hex, of records in sorted order: of each its path, kind and text,
/// each preceded by its length in bytes as 8 bytes big-endian, so no two lists of records frame
/// the same bytes. Lines and reasons are left out: moving code within a file keeps it.
fn callers_digest(refs: &[Reference]) -> String {
    let mut fields: Vec<[&str; 3]> = refs
        .iter()
        .map(|r| [r.path.as_str(), r.kind, r.text.as_str()])
        .collect();
    fields.sort_unstable();
    let mut h = Sha256::new();
    for field in fields.iter().flatten() {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field.as_bytes());
    }
    h.finalize()
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// What `selectors` pin at revision `sha` of the checkout `repo`. `found` holds the records of
/// each `callers:` selector, by module path and function, or why it names no function.
pub fn digests(repo: &str, sha: &str, selectors: &[Selector], found: &Found) -> Result<Digests> {
    let paths: Vec<&str> = selectors
        .iter()
        .filter_map(|s| match s {
            Selector::File(p) => Some(p.as_str()),
            Selector::Callers(..) => None,
        })
        .collect();
    let blobs = blob_ids(repo, sha, &paths)?;
    let mut out = Digests::new();
    for s in selectors {
        let d = match s {
            Selector::File(p) => blobs
                .get(p.as_str())
                .map(|oid| Pinned {
                    digest: oid.clone(),
                    references: Vec::new(),
                })
                .ok_or_else(|| "names no tracked file".to_string()),
            Selector::Callers(module, function) => {
                match found.get(&(module.clone(), function.clone())) {
                    Some(Ok(refs)) => Ok(Pinned {
                        digest: callers_digest(refs),
                        references: refs.clone(),
                    }),
                    Some(Err(why)) => Err(why.clone()),
                    None => bail!("no records were read for {s}"),
                }
            }
        };
        out.insert(s.clone(), d);
    }
    Ok(out)
}

/// The tracked files of [`SCRIPT_EXTS`] at `sha` that `parsed` does not take, declaration files
/// aside, that hold one of `names` as a whole word or quote a module specifier of one of `stems`
/// (see [`quotes_stem`]), identifier escapes read (`\u0073end` is `send`), with their blob ids,
/// in path order. `escaped` keeps the texts of the files that hold an escape, read on the first
/// call.
pub fn mentions(
    repo: &str,
    sha: &str,
    names: &BTreeSet<String>,
    stems: &BTreeSet<String>,
    parsed: &dyn Fn(&str) -> bool,
    escaped: &mut Option<Vec<(String, String)>>,
) -> Result<Vec<(String, String)>> {
    if names.is_empty() && stems.is_empty() {
        return Ok(Vec::new());
    }
    let listed: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut paths: BTreeSet<String> = if listed.is_empty() {
        BTreeSet::new()
    } else {
        grep_files(repo, sha, true, &listed)?
            .into_iter()
            .filter(|p| !parsed(p))
            .collect()
    };
    if !stems.is_empty() {
        // A stem counts only in a quoted module specifier, which the search cannot tell.
        let listed: Vec<&str> = stems.iter().map(String::as_str).collect();
        let found: Vec<String> = grep_files(repo, sha, false, &listed)?
            .into_iter()
            .filter(|p| !parsed(p) && !paths.contains(p))
            .collect();
        for (p, text) in found.iter().zip(texts_at(repo, sha, &found)?) {
            let text = unescape(&text);
            if stems.iter().any(|s| quotes_stem(&text, s)) {
                paths.insert(p.clone());
            }
        }
    }
    if escaped.is_none() {
        let files: Vec<String> = grep_files(repo, sha, false, &["\\u"])?
            .into_iter()
            .filter(|p| !parsed(p))
            .collect();
        let texts = texts_at(repo, sha, &files)?;
        *escaped = Some(
            files
                .into_iter()
                .zip(texts)
                .map(|(p, text)| (p, unescape(&text).into_owned()))
                .collect(),
        );
    }
    for (p, text) in escaped.iter().flatten() {
        if names.iter().any(|w| has_word(text, w)) || stems.iter().any(|s| quotes_stem(text, s)) {
            paths.insert(p.clone());
        }
    }
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let ids = blob_ids(repo, sha, &refs)?;
    paths
        .iter()
        .map(|p| {
            let oid = ids
                .get(p.as_str())
                .context("a file git grep found has no blob id")?;
            Ok((p.clone(), oid.clone()))
        })
        .collect()
}

/// The texts of the files at `paths` tracked at `sha`, in order.
fn texts_at(repo: &str, sha: &str, paths: &[String]) -> Result<Vec<String>> {
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let ids = blob_ids(repo, sha, &refs)?;
    let oids = refs
        .iter()
        .map(|p| {
            ids.get(p)
                .map(String::as_str)
                .context("a file git grep found has no blob id")
        })
        .collect::<Result<Vec<&str>>>()?;
    crate::checkout::blob_texts(repo, &oids)
}

/// What the tsconfig files (`tsconfig*.json`) tracked at `sha` among `paths` say about module
/// specifiers: their `compilerOptions.paths` keys, the project aliases an import that resolves to
/// nothing tracked may use, and their `compilerOptions.baseUrl` directories. A tsconfig is read
/// as JSON with comments and trailing commas; one that mentions `"paths"` or `"baseUrl"` and does
/// not parse fails the search, since what it says would go unseen.
pub fn tsconfigs(repo: &str, sha: &str, paths: &[String]) -> Result<TsConfigs> {
    let found: Vec<String> = paths
        .iter()
        .filter(|p| {
            let name = p.rsplit('/').next().unwrap_or(p);
            name.starts_with("tsconfig") && name.ends_with(".json")
        })
        .cloned()
        .collect();
    let mut keys = BTreeSet::new();
    let mut base_urls = BTreeSet::new();
    for (path, text) in found.iter().zip(texts_at(repo, sha, &found)?) {
        if !text.contains("\"paths\"") && !text.contains("\"baseUrl\"") {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&strip_jsonc(&text))
            .with_context(|| format!("read compilerOptions of {path} at {sha}"))?;
        let options = &value["compilerOptions"];
        if let Some(map) = options["paths"].as_object() {
            keys.extend(map.keys().cloned());
        }
        if let Some(base) = options["baseUrl"].as_str() {
            let scope = path.rsplit_once('/').map_or("", |(d, _)| d);
            base_urls.insert(BaseUrl {
                scope: scope.to_string(),
                dir: format!("{scope}/{base}"),
            });
        }
    }
    Ok(TsConfigs {
        aliases: keys.into_iter().collect(),
        base_urls: base_urls.into_iter().collect(),
    })
}

/// JSON with comments `text` as JSON: comments and trailing commas outside strings left out, and
/// a byte order mark.
fn strip_jsonc(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut string = false;
    while let Some(c) = chars.next() {
        if string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|&n| n != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut star = false;
                for n in chars.by_ref() {
                    if star && n == '/' {
                        break;
                    }
                    star = n == '*';
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    // Trailing commas: a comma that only whitespace separates from `}` or `]`.
    let mut kept = String::with_capacity(out.len());
    let mut string = false;
    let mut escape = false;
    for (i, c) in out.char_indices() {
        if string {
            string = escape || c != '"';
            escape = !escape && c == '\\';
        } else if c == '"' {
            string = true;
        } else if c == ',' && out[i + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        kept.push(c);
    }
    kept
}

/// The tracked files of [`SCRIPT_EXTS`] at `sha` that hold one of `patterns` as fixed text, as
/// a whole word when `word`, declaration files aside. Colour and path quoting are off whatever
/// Git's configuration says, and any line of output that is no path at `sha` fails the search
/// rather than being dropped.
fn grep_files(repo: &str, sha: &str, word: bool, patterns: &[&str]) -> Result<Vec<String>> {
    let mut c = Command::new("git");
    c.arg("-C")
        .arg(repo)
        .args(["grep", "--no-color", "-l", "-z", "-a", "-F", "--full-name"]);
    if word {
        c.arg("-w");
    }
    for p in patterns {
        c.arg("-e").arg(p);
    }
    c.arg(sha).arg("--");
    for e in SCRIPT_EXTS {
        c.arg(format!(":(top,glob)**/*{e}"));
    }
    let out = c.output().context("run git")?;
    // Status 1: no file matches.
    if !out.status.success() && out.status.code() != Some(1) {
        bail!("git grep: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let prefix = format!("{sha}:");
    let mut entries: Vec<&[u8]> = out.stdout.split(|&b| b == 0).collect();
    // Each path ends with a NUL, so the last piece is empty.
    if entries.pop().is_some_and(|last| !last.is_empty()) {
        bail!("git grep printed output that does not end with a NUL");
    }
    let mut found = Vec::with_capacity(entries.len());
    for e in entries {
        let path = std::str::from_utf8(e)
            .ok()
            .and_then(|s| s.strip_prefix(&prefix))
            .filter(|p| !p.is_empty())
            .with_context(|| {
                format!(
                    "git grep printed {:?}, which is no path at {sha}",
                    String::from_utf8_lossy(e)
                )
            })?;
        if ![".d.ts", ".d.mts", ".d.cts"]
            .iter()
            .any(|d| path.ends_with(d))
        {
            found.push(path.to_string());
        }
    }
    Ok(found)
}

/// The blob ids of the files at `paths` tracked at `sha`, by path.
fn blob_ids<'p>(repo: &str, sha: &str, paths: &[&'p str]) -> Result<HashMap<&'p str, String>> {
    if paths.is_empty() {
        return Ok(HashMap::new());
    }
    let mut args = vec![
        "--literal-pathspecs",
        "ls-tree",
        "-z",
        "--full-tree",
        sha,
        "--",
    ];
    args.extend(paths);
    let out = crate::checkout::git_bytes(repo, &args)?;
    let mut found: HashMap<&str, String> = HashMap::new();
    for entry in out.split(|&b| b == 0).filter(|e| !e.is_empty()) {
        let Some(tab) = entry.iter().position(|&b| b == b'\t') else {
            bail!("malformed ls-tree entry");
        };
        let head = std::str::from_utf8(&entry[..tab])?;
        let path = &entry[tab + 1..];
        let [_, "blob", oid] = head.split_whitespace().collect::<Vec<_>>()[..] else {
            continue;
        };
        if let Some(&p) = paths.iter().find(|p| p.as_bytes() == path) {
            found.insert(p, oid.to_string());
        }
    }
    Ok(found)
}

const SPEC: Spec = Spec {
    usage: "usage: sightline evidence --repo [<name>=]<checkout>[@<rev>] ... [--conventions [<name>=]<file>]
                         [--checks <file>] [--accept <id>]
  Prints the digests the revision has now for the evidence of each [[accept]] entry that
  carries some, or of the one --accept names: the entry's id and an `evidence = { ... }` line to
  put in it, with a comment listing the modules each callers: selector pins. The checks are
  those `flows --check` reads: the .sightline-checks.toml each revision carries, or --checks
  <file>; --repo and --conventions are read as `flows` reads them.
  A selector is file:<path>, digested as the file's Git blob id, or
  callers:<module path>#<function>, which names a function declaration or a const bound to an
  arrow or function expression that the module exports through an ESM binding or not at all;
  one exported through CommonJS alone names nothing. It is digested as a SHA-256 over every
  module that may reach the function: the defining module, the importers and loaders of every
  module that leaks it, and modules and files with a way to it the resolver cannot follow that
  mention it. Such a way is an import or load of a repository file nothing tracked resolves or
  of a project alias (#, ~, $ or @/ first, or a tsconfig paths key), of any other bare or
  scoped specifier that names no tracked file under a tsconfig baseUrl, a load of anything but
  a string literal, createRequire, a syntax error, or a file it does not parse; a package a
  tracked package.json declares as a dependency and a Node builtin are none. A mention is a
  name the function is exported under as a whole word, or the stem of a module that leaks it
  as the last segment of such a module specifier. A module whose every way to the function is
  an import resolved to it, its own name or an auto-import used in direct calls, or a
  namespace used in direct member calls, contributes each call's path and argument shape:
  literal values by value, names, member chains, keys and structure, a function as <fn/N>
  without its body; any other module is pinned by blob id. A module leaks the function when it
  re-exports it, or is pinned and passes on what may be it: a value use of a binding that is
  or may be it, a namespace or loaded value used other than read as a member or called, or a
  re-export it cannot follow. Test paths, oversized files, .tsx, .jsx, .cts and .cjs are
  parsed for this alone; .vue, .svelte, .astro, .mdx and .html files are pinned by blob when
  they mention the function.
  A <repo>: prefix names another repository; without one, a selector names the repository
  whose checks file carries the entry, or for --checks the first --repo. A repository named
  file or callers cannot be named by a prefix.
  Exit status: 0; 1 when a selector names nothing at the revision; 2 on any error.",
    options: &["repo", "conventions", "checks", "accept"],
    switches: &[],
    positional: 0,
};

/// How many modules of each kind, and lines of each module, the comment of a `callers:`
/// selector lists.
const SHOWN: usize = 20;

/// `n` and the noun `one` takes, plural when `n` is not 1.
fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// The comment lines listing what `p` pins for selector `text`: how many modules by shape and
/// files by blob, then up to [`SHOWN`] of each, a module by shape with its references' lines and
/// a file by blob with why it is pinned whole.
fn listing(out: &mut String, text: &str, p: &Pinned) {
    let mut shaped: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut blobs: Vec<&Reference> = Vec::new();
    for r in &p.references {
        if r.kind == "blob" {
            blobs.push(r);
        } else {
            shaped.entry(r.path.as_str()).or_default().push(r.line);
        }
    }
    let _ = writeln!(
        out,
        "# {text} pins {} by shape ({}) and {} by blob",
        count(shaped.len(), "module"),
        count(p.references.len() - blobs.len(), "reference"),
        count(blobs.len(), "file"),
    );
    for (path, lines) in shaped.iter_mut().take(SHOWN) {
        lines.sort_unstable();
        let mut shown: Vec<String> = lines.iter().take(SHOWN).map(usize::to_string).collect();
        if lines.len() > SHOWN {
            shown.push(format!("+{} more", lines.len() - SHOWN));
        }
        let _ = writeln!(
            out,
            "#   {path} shape: {} at line{} {}",
            count(lines.len(), "reference"),
            if lines.len() == 1 { "" } else { "s" },
            shown.join(", ")
        );
    }
    if shaped.len() > SHOWN {
        let _ = writeln!(out, "#   +{} more by shape", shaped.len() - SHOWN);
    }
    for r in blobs.iter().take(SHOWN) {
        let _ = writeln!(
            out,
            "#   {} pinned by blob: {}",
            r.path,
            r.why.unwrap_or("pinned")
        );
    }
    if blobs.len() > SHOWN {
        let _ = writeln!(out, "#   +{} more by blob", blobs.len() - SHOWN);
    }
}

/// `sightline evidence`: the current digests of accept entries' evidence.
pub fn run(raw: &[String]) -> Result<ExitCode> {
    let Some(a) = Args::parse(raw, &SPEC)? else {
        return Ok(ExitCode::SUCCESS);
    };
    let named = crate::sources::parse_of(&a, &["repo"])?;
    if named.is_empty() {
        bail!("give at least one --repo");
    }
    let file = a.opt("checks");
    let (repos, checks) =
        crate::sources::load(&named, Some(&|r| crate::flows::checks_of(file, r)))?;
    let entries: Vec<&Accept> = match a.opt("accept") {
        Some(id) => {
            let Some(e) = checks.accepts.iter().find(|x| x.id == id) else {
                bail!("no accept entry of the checks has the id {id:?}");
            };
            if e.evidence.is_empty() {
                bail!(
                    "{} carries no evidence; add `evidence = {{ \"<selector>\" = \"\" }}` to it",
                    e.at
                );
            }
            vec![e]
        }
        None => checks
            .accepts
            .iter()
            .filter(|x| !x.evidence.is_empty())
            .collect(),
    };
    if entries.is_empty() {
        eprintln!("no accept entry carries evidence");
    }
    // A TOML basic string: JSON's escapes are TOML's.
    let quote = |s: &str| serde_json::to_string(s).context("quote a string for TOML");
    let mut missing = false;
    let mut out = String::new();
    for e in entries {
        let _ = writeln!(out, "# {}\nid = {}", e.at, quote(&e.id)?);
        let mut pairs = Vec::new();
        for x in &e.evidence {
            let now = match current(&repos, e, x) {
                Ok(p) => {
                    if matches!(x.selector, Selector::Callers(..)) {
                        listing(&mut out, &x.text, p);
                    }
                    p.digest.as_str()
                }
                Err(why) => {
                    missing = true;
                    let _ = writeln!(out, "# {} {why}", quote(&x.text)?);
                    ""
                }
            };
            pairs.push(format!("{} = {}", quote(&x.text)?, quote(now)?));
        }
        let _ = writeln!(out, "evidence = {{ {} }}", pairs.join(", "));
    }
    print!("{out}");
    Ok(if missing {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::{Evidence, Selector};
    use crate::graph::Reference;

    #[test]
    fn selectors_read_a_repository_prefix_and_a_module_function_pair() {
        let e = Evidence::parse("shop:callers:src/a.ts#open", String::new()).unwrap();
        assert_eq!(e.repo.as_deref(), Some("shop"));
        assert_eq!(
            e.selector,
            Selector::Callers("src/a.ts".into(), "open".into())
        );
        let e = Evidence::parse("file:src/a.ts", "0a".into()).unwrap();
        assert_eq!(
            (e.repo, e.selector),
            (None, Selector::File("src/a.ts".into()))
        );
        assert!(Evidence::parse("callers:open", String::new()).is_err());
        assert!(Evidence::parse("path:/x", String::new()).is_err());
        assert!(Evidence::parse("file:a", "XYZ".into()).is_err());
    }

    #[test]
    fn selectors_take_paths_from_the_repository_root_only() {
        for bad in [
            "file:../x",
            "file:/etc/passwd",
            "file:a/./b",
            "file:a//b",
            "shop:callers:../lib/a.ts#f",
        ] {
            let why = Evidence::parse(bad, String::new()).unwrap_err();
            assert!(
                why.contains("path from the repository root"),
                "{bad}: {why}"
            );
        }
    }

    fn r(path: &str, kind: &'static str, text: &str, line: usize) -> Reference {
        Reference {
            path: path.into(),
            kind,
            text: text.into(),
            line,
            why: None,
        }
    }

    #[test]
    fn a_callers_digest_covers_path_kind_and_text_framed_but_not_order_or_lines() {
        let d = |refs: &[Reference]| super::callers_digest(refs);
        let a = d(&[r("a.ts", "call", "(1)", 1), r("b.ts", "call", "(2)", 9)]);
        assert_eq!(
            a,
            d(&[r("b.ts", "call", "(2)", 2), r("a.ts", "call", "(1)", 5)])
        );
        assert_eq!(a.len(), 64);
        // A call moved to another module, another kind, a field boundary moved.
        assert_ne!(
            a,
            d(&[r("c.ts", "call", "(1)", 1), r("b.ts", "call", "(2)", 9)])
        );
        assert_ne!(
            a,
            d(&[r("a.ts", "blob", "(1)", 1), r("b.ts", "call", "(2)", 9)])
        );
        assert_ne!(d(&[r("ab", "call", "", 1)]), d(&[r("a", "bcall", "", 1)]));
        assert_ne!(d(&[]), d(&[r("", "", "", 0)]));
    }
}
