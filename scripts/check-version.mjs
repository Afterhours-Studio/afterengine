// Fails when package.json, tauri.conf.json and Cargo.toml disagree on the version, or when a
// release tag (vX.Y.Z, passed as the first argument) does not match them.
import { readFileSync } from "node:fs";

const pkg = JSON.parse(readFileSync("package.json", "utf8")).version;
const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).version;
const cargo = readFileSync("src-tauri/Cargo.toml", "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1];
const tag = process.argv[2];

const problems = [];
if (pkg !== conf || pkg !== cargo) problems.push(`versions differ: package.json ${pkg}, tauri.conf.json ${conf}, Cargo.toml ${cargo}`);
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(pkg)) problems.push(`not SemVer: ${pkg}`);
if (tag && tag.replace(/^refs\/tags\//, "") !== `v${pkg}`) problems.push(`tag ${tag} does not match version v${pkg}`);
if (!readFileSync("CHANGELOG.md", "utf8").includes(`## [${pkg}]`)) problems.push(`CHANGELOG.md has no "## [${pkg}]" section`);

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`version ${pkg} OK${tag ? ` (tag ${tag})` : ""}`);
