// Prints the CHANGELOG.md section of one version (default: package.json's) for the GitHub release body.
import { readFileSync } from "node:fs";

const version = (process.argv[2] ?? JSON.parse(readFileSync("package.json", "utf8")).version).replace(/^v/, "");
const text = readFileSync("CHANGELOG.md", "utf8");
const start = text.indexOf(`## [${version}]`);
if (start < 0) {
  console.error(`no CHANGELOG section for ${version}`);
  process.exit(1);
}
const rest = text.slice(start).split("\n").slice(1);
const end = rest.findIndex((l) => l.startsWith("## ["));
console.log((end < 0 ? rest : rest.slice(0, end)).join("\n").trim());
