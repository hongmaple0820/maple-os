/**
 * Cross-platform workspace test runner for Magpie Deck.
 * Discovers packages/*, apps/*, and plugins/* with a `test` script and runs `npm test`.
 * Usage: node scripts/test-all.mjs
 */
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const workspaceParents = ["packages", "apps", "plugins"];

const targets = [];
for (const parent of workspaceParents) {
  const parentDir = join(root, parent);
  if (!existsSync(parentDir)) continue;
  for (const entry of readdirSync(parentDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const pkgDir = join(parentDir, entry.name);
    const pkgPath = join(pkgDir, "package.json");
    if (existsSync(pkgPath)) {
      targets.push({ rel: `${parent}/${entry.name}`, dir: pkgDir, pkgPath });
    }
  }
}

if (targets.length === 0) {
  console.error("No workspace packages with package.json found under packages/* or apps/*");
  process.exit(1);
}

let ran = 0;
let failed = 0;

for (const target of targets) {
  const pkg = JSON.parse(readFileSync(target.pkgPath, "utf8"));
  const name = pkg.name || target.rel;
  if (!pkg.scripts || !pkg.scripts.test) {
    console.log(`==> ${name} (${target.rel}): skipped (no test script)`);
    continue;
  }
  ran += 1;
  console.log(`\n==> ${name} (${target.rel})`);
  const run = spawnSync("npm test", {
    cwd: target.dir,
    stdio: "inherit",
    shell: true,
  });
  if (run.status !== 0) {
    failed += 1;
  }
}

if (ran === 0) {
  console.error("No workspace packages declared a scripts.test command");
  process.exit(1);
}

if (failed > 0) {
  console.error(`\n${failed} workspace package(s) failed tests`);
  process.exit(1);
}

console.log(`\nAll ${ran} workspace package(s) passed tests.`);
