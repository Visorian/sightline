// Generates radix3.json, the reference table `src/graph/router.rs` is tested against.
//
// It runs the router a Nitro server uses: Nitro 2.13.4 names and orders route files
// (`scanServerRoutes`, `scanDir`, `scanHandlers` in nitropack/dist/core/index.mjs, copied below),
// and h3 1.15.11 `createRouter({ preemptive: true })` registers them as Nitro's runtime app does
// (`router.use(route, handler, method)`) and matches requests with radix3 1.1.2. Each request is
// sent to a freshly built app, because h3 caches a method fallback on the matched route.
//
// Usage: node tests/router/generate.mjs <node_modules/.bun of a checkout that has h3@1.15.11
//        and ufo@1.6.4> > tests/router/radix3.json
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const bun = process.argv[2];
if (!bun) {
  console.error("usage: node generate.mjs <node_modules/.bun>");
  process.exit(2);
}
const pkg = (name, version, file) =>
  join(bun, `${name}@${version}`, "node_modules", name, file);
const version = (name, v) =>
  JSON.parse(readFileSync(pkg(name, v, "package.json"), "utf8")).version;
const h3 = await import(pathToFileURL(pkg("h3", "1.15.11", "dist/index.mjs")));
const ufo = await import(pathToFileURL(pkg("ufo", "1.6.4", "dist/index.mjs")));
const radix3 = JSON.parse(
  readFileSync(join(bun, "h3@1.15.11", "node_modules", "radix3", "package.json"), "utf8"),
).version;

// nitropack 2.13.4 scanServerRoutes, for the relative path of a file below the directory.
const suffixRegex =
  /(\.(?<method>connect|delete|get|head|options|patch|post|put|trace))?(\.(?<env>dev|prod|prerender))?$/;
function scanServerRoute(path, prefix) {
  let route = path
    .replace(/\.[A-Za-z]+$/, "")
    .replace(/\(([^(/\\]+)\)[/\\]/g, "")
    .replace(/\[\.{3}]/g, "**")
    .replace(/\[\.{3}(\w+)]/g, "**:$1")
    .replace(/\[([^/\]]+)]/g, ":$1");
  route = ufo.withLeadingSlash(ufo.withoutTrailingSlash(ufo.withBase(route, prefix)));
  const suffixMatch = route.match(suffixRegex);
  let method;
  let env;
  if (suffixMatch?.index && suffixMatch?.index >= 0) {
    route = route.slice(0, suffixMatch.index);
    method = suffixMatch.groups?.method;
    env = suffixMatch.groups?.env;
  }
  route = route.replace(/\/index$/, "") || "/";
  return { file: path, route, method, env };
}

// scanDir sorts with localeCompare; scanHandlers puts the api directory first and keeps the
// first of each route, method and env; a production build drops dev and prerender handlers.
function handlers(set) {
  const scan = (files, dir, prefix) =>
    [...files]
      .sort((a, b) => a.localeCompare(b))
      .map((f) => ({ ...scanServerRoute(f, prefix), file: `${dir}/${f}` }));
  const all = [...scan(set.api ?? [], "api", "/api"), ...scan(set.routes ?? [], "routes", "/")];
  return all
    .filter(
      (h, i, arr) =>
        arr.findIndex((o) => o.route === h.route && o.method === h.method && o.env === h.env) ===
        i,
    )
    .filter((h) => !h.env || h.env === "prod");
}

async function serve(hs, method, path) {
  const app = h3.createApp();
  const router = h3.createRouter({ preemptive: true });
  for (const h of hs) {
    router.use(h.route, h3.defineEventHandler(() => h.file), h.method);
  }
  app.use(router);
  const res = await h3.toWebHandler(app)(new Request(`http://x${path}`, { method }));
  const body = await res.text();
  return res.status === 200 ? { status: 200, file: body } : { status: res.status };
}

const SETS = [
  {
    name: "index beside a named catch-all",
    api: ["files/index.get.ts", "files/[...path].get.ts"],
    requests: [
      ["GET", "/api/files"],
      ["GET", "/api/files/"],
      ["GET", "/api/files/a"],
      ["GET", "/api/files/a/b"],
      ["POST", "/api/files"],
      ["POST", "/api/files/a"],
    ],
  },
  {
    name: "root catch-all beside the root index",
    routes: ["[...].ts", "index.get.ts"],
    requests: [
      ["GET", "/"],
      ["POST", "/"],
      ["GET", "/x"],
      ["GET", "/x/y"],
    ],
  },
  {
    name: "catch-all only",
    routes: ["files/[...path].get.ts"],
    requests: [
      ["GET", "/files"],
      ["GET", "/files/"],
      ["GET", "/files/a"],
      ["GET", "/files/a/b"],
      ["GET", "/"],
      ["GET", "/other"],
    ],
  },
  {
    name: "named root catch-all",
    routes: ["[...slug].ts"],
    requests: [
      ["GET", "/"],
      ["GET", "/a"],
      ["DELETE", "/a/b/c"],
    ],
  },
  {
    name: "no backtracking",
    routes: ["a/b/c.get.ts", "a/[x]/d.get.ts"],
    requests: [
      ["GET", "/a/b/c"],
      ["GET", "/a/b/d"],
      ["GET", "/a/z/d"],
      ["GET", "/a/b"],
      ["GET", "/a/z/c"],
    ],
  },
  {
    name: "literal siblings of a parameter",
    api: [
      "things/[id].get.ts",
      "things/special.get.ts",
      "things/[id]/sub.get.ts",
      "things/index.get.ts",
      "things/index.post.ts",
    ],
    requests: [
      ["GET", "/api/things/special"],
      ["GET", "/api/things/x"],
      ["GET", "/api/things/x/sub"],
      ["GET", "/api/things/special/sub"],
      ["POST", "/api/things/x"],
      ["GET", "/api/things"],
      ["POST", "/api/things/"],
      ["PUT", "/api/things"],
      ["GET", "/api/things/x?y=1"],
      ["GET", "/api/things/x/"],
      ["GET", "/api/things//sub"],
      ["GET", "/api/things/x/sub/more"],
    ],
  },
  {
    name: "method fallback through matchAll",
    routes: ["w/[id].get.ts", "w/special.post.ts", "w/[id]/sub.ts"],
    requests: [
      ["GET", "/w/special"],
      ["POST", "/w/special"],
      ["DELETE", "/w/special"],
      ["POST", "/w/x"],
      ["PATCH", "/w/x/sub"],
    ],
  },
  {
    name: "method fallback to unnamed and named catch-alls",
    routes: ["m/[...].get.ts", "m/special.post.ts", "n/[...rest].get.ts", "n/special.post.ts"],
    requests: [
      ["GET", "/m/special"],
      ["GET", "/m/other"],
      ["GET", "/n/special"],
      ["GET", "/n/other"],
      ["POST", "/n/special"],
    ],
  },
  {
    name: "placeholders chosen by depth",
    routes: ["p/[a].get.ts", "p/[b]/x.get.ts", "p/[c]/y/z.get.ts"],
    requests: [
      ["GET", "/p/1"],
      ["GET", "/p/1/x"],
      ["GET", "/p/1/y/z"],
      ["GET", "/p/1/y"],
      ["GET", "/p/1/q"],
      ["GET", "/p/1/x/z"],
    ],
  },
  {
    name: "depth recorded only on new nodes",
    routes: ["q/[id]/a.get.ts", "q/[id]/b/c.get.ts", "q/[slug].get.ts"],
    requests: [
      ["GET", "/q/1"],
      ["GET", "/q/1/a"],
      ["GET", "/q/1/b/c"],
    ],
  },
  {
    name: "groups, index files, duplicates and the api directory",
    api: ["x.get.ts", "nested/index.ts"],
    routes: [
      "(admin)/users.get.ts",
      "foo.get.ts",
      "foo/index.get.ts",
      "api/x.get.ts",
      "all.ts",
      "Users2.get.ts",
      "e.get.dev.ts",
      "e.post.prod.ts",
      "v1/index.ts",
    ],
    requests: [
      ["GET", "/users"],
      ["GET", "/foo"],
      ["GET", "/api/x"],
      ["DELETE", "/api/nested"],
      ["GET", "/all"],
      ["PATCH", "/all"],
      ["GET", "/users2"],
      ["GET", "/e"],
      ["POST", "/e"],
      ["GET", "/v1"],
      ["GET", "/v1/"],
    ],
  },
  {
    name: "two-parameter routes beside literals",
    api: [
      "garden/[kind]/[id].get.ts",
      "garden/beds/[id].get.ts",
      "garden/beds/[id]/seeds.get.ts",
      "garden/[kind]/list.get.ts",
    ],
    requests: [
      ["GET", "/api/garden/beds/1"],
      ["GET", "/api/garden/beds/list"],
      ["GET", "/api/garden/plot/1"],
      ["GET", "/api/garden/beds/1/seeds"],
      ["GET", "/api/garden/plot/list"],
      ["GET", "/api/garden/plot/1/seeds"],
    ],
  },
];

const SORT = [
  "things/index.get.ts",
  "things/[id].get.ts",
  "things/[id]/sub.get.ts",
  "things.get.ts",
  "things/special.get.ts",
  "things/Special.get.ts",
  "things/_hidden.get.ts",
  "things/-dash.get.ts",
  "things/(group)/a.get.ts",
  "things/[...rest].get.ts",
  "things/[...].ts",
  "things/1.get.ts",
  "things/a-b.get.ts",
  "things/a_b.get.ts",
  "things/aB.get.ts",
  "things/ab.get.ts",
  "things/a.b.get.ts",
  "Things.get.ts",
];

const sets = [];
for (const set of SETS) {
  const hs = handlers(set);
  const requests = [];
  for (const [method, path] of set.requests) {
    requests.push({ method, path, ...(await serve(hs, method, path)) });
  }
  sets.push({
    name: set.name,
    api: set.api ?? [],
    routes: set.routes ?? [],
    handlers: hs.map((h) => ({ route: h.route, method: h.method ?? null, file: h.file })),
    requests,
  });
}
const out = {
  provenance: {
    generator: "tests/router/generate.mjs",
    node: process.version,
    h3: version("h3", "1.15.11"),
    radix3,
    ufo: version("ufo", "1.6.4"),
    nitropack: "2.13.4 (scanServerRoutes, scanDir, scanHandlers copied into the generator)",
  },
  sort: { input: SORT, sorted: [...SORT].sort((a, b) => a.localeCompare(b)) },
  sets,
};
process.stdout.write(`${JSON.stringify(out, null, 2)}\n`);
