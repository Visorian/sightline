#!/usr/bin/env bash
# Recreates the snapshot in this workspace: the schema of a snapshot written by the release that
# scored change descriptions with Turso full-text search, without any rows. Turso parses the
# schema when it opens the file, so the `USING fts` index alone makes it fail with
# "unknown module name: 'fts'".
#
# Needs the sqlite3 CLI, e.g. `nix shell nixpkgs#sqlite -c tests/fixtures/fts-workspace/make.sh`.
set -euo pipefail

dir=$(cd "$(dirname "$0")" && pwd)
out="$dir/snapshots/$(tr -d '\n' <"$dir/current").db"
tmp=$(mktemp -p /tmp sightline-fts.XXXXXX)
trap 'rm -f "$tmp" "$tmp-journal"' EXIT

# The tables of that release, in their original order. The FTS directory table and its index
# were created by Turso; sqlite3 builds the index as an ordinary B-tree, and the schema rewrite
# below restores Turso's `USING backing_btree` text and adds the FTS index, which owns no page.
sqlite3 "$tmp" >/dev/null <<'SQL'
.bail on
PRAGMA journal_mode = DELETE;
CREATE TABLE meta ("key" TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE chunks (id INTEGER PRIMARY KEY, path TEXT NOT NULL, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL, truncated INTEGER NOT NULL, text TEXT NOT NULL, vector BLOB NOT NULL);
CREATE TABLE leaves (id INTEGER PRIMARY KEY, leaf INTEGER NOT NULL);
CREATE TABLE lexical (id INTEGER PRIMARY KEY, terms TEXT NOT NULL);
CREATE TABLE graph_nodes (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, "key" TEXT NOT NULL, service TEXT, method TEXT, path TEXT, name TEXT, blob TEXT, file TEXT NOT NULL, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL, rule TEXT NOT NULL, detail TEXT NOT NULL);
CREATE TABLE graph_edges (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, src INTEGER NOT NULL, dst INTEGER NOT NULL, rule TEXT NOT NULL, file TEXT NOT NULL, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL, detail TEXT NOT NULL);
CREATE TABLE graph_unresolved (id INTEGER PRIMARY KEY, rule TEXT NOT NULL, file TEXT NOT NULL, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL, reason TEXT NOT NULL, detail TEXT NOT NULL, caller TEXT, callee TEXT, scope TEXT, candidates TEXT);
CREATE TABLE __turso_internal_fts_dir_lexical_fts (path TEXT NOT NULL, chunk_no INTEGER NOT NULL, bytes BLOB NOT NULL);
CREATE INDEX __turso_internal_fts_dir_lexical_fts_key ON __turso_internal_fts_dir_lexical_fts (path, chunk_no, bytes);
.dbconfig defensive off
PRAGMA writable_schema = ON;
UPDATE sqlite_schema
   SET sql = 'CREATE INDEX IF NOT EXISTS __turso_internal_fts_dir_lexical_fts_key ON __turso_internal_fts_dir_lexical_fts USING backing_btree (path, chunk_no, bytes)'
 WHERE name = '__turso_internal_fts_dir_lexical_fts_key';
INSERT INTO sqlite_schema (type, name, tbl_name, rootpage, sql)
VALUES ('index', 'lexical_fts', 'lexical', 0,
        'CREATE INDEX lexical_fts ON lexical USING fts (terms) WITH (tokenizer = ''whitespace'')');
SQL

chmod 644 "$tmp"
mv "$tmp" "$out"
