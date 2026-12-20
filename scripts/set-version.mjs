#!/usr/bin/env node
// Sets the release version everywhere it is written, so they cannot drift:
//
//   node scripts/set-version.mjs 0.2.0
//   node scripts/set-version.mjs 0.2.0-rc.1     (a rehearsal; the tag is v0.2.0-rc.1)
//
// The tag you push must match this version exactly (docs/releasing.md).
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const version = process.argv[2];
if (!version || !/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error("usage: node scripts/set-version.mjs MAJOR.MINOR.PATCH[-suffix]");
  process.exit(2);
}
const root = path.resolve(import.meta.dirname, "..");
const file = (rel) => path.join(root, rel);

/** Replaces exactly one match of `pattern` in `rel`, or stops: a miss means the file changed shape. */
function edit(rel, pattern, replacement) {
  const text = fs.readFileSync(file(rel), "utf8");
  const hits = text.match(new RegExp(pattern.source, pattern.flags.includes("g") ? pattern.flags : pattern.flags + "g"));
  if (hits?.length !== 1) {
    console.error(`${rel}: expected one match for ${pattern}, found ${hits?.length ?? 0}`);
    process.exit(1);
  }
  fs.writeFileSync(file(rel), text.replace(pattern, replacement));
  console.log(`set ${rel}`);
}

edit("Cargo.toml", /^version = "[^"]+"/m, `version = "${version}"`);
edit("crates/tunwarden-cli/Cargo.toml", /(tunwarden-core = \{ path = "\.\.\/tunwarden-core", version = ")[^"]+(")/, `$1${version}$2`);
for (const rel of ["apps/desktop/package.json", "apps/web/package.json", "apps/desktop/src-tauri/tauri.conf.json"]) {
  edit(rel, /^(\s*"version": ")[^"]+(")/m, `$1${version}$2`);
}
// The website builds the desktop download file names from this version.
edit("apps/web/src/site.ts", /^(\s*version: ")[^"]+(",)/m, `$1${version}$2`);

// Cargo.lock lists the workspace crates by version; update only those.
execFileSync("cargo", ["update", "--workspace"], { cwd: root, stdio: "inherit" });

console.log(`
Version is now ${version}. Next:
  1. add or check the "## ${version.replace(/-.*/, "")}" section of CHANGELOG.md
  2. commit, push, and wait for CI to pass
  3. git tag v${version} && git push origin v${version}
  4. when the Release exists, run "Desktop app release" with the tag v${version}
`);
