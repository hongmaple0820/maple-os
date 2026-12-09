/**
 * Truth Honesty Invariant Gate for Magpie Deck (v2.1 pure Rust + TS contracts).
 * Validates:
 *   1. `cargo test -p magpie-contracts honesty` passes all Rust honesty invariants.
 *   2. `apps/cockpit-ui/src/contracts/types.ts` exists and exports the frozen TypeScript wire types.
 *
 * Usage: node scripts/check-honesty.mjs
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const failures = [];

// 1. Run Rust magpie-contracts honesty invariant suite
const cargo = spawnSync("cargo", ["test", "-p", "magpie-contracts", "honesty"], {
  cwd: root,
  stdio: "inherit",
});

if (cargo.error) {
  failures.push(`Failed to execute cargo: ${cargo.error.message}`);
} else if (cargo.status !== 0) {
  failures.push(`cargo test -p magpie-contracts honesty exited with code ${cargo.status}`);
}

// 2. Verify frozen TypeScript wire contract mirror
const tsContractsPath = join(root, "apps", "cockpit-ui", "src", "contracts", "types.ts");
if (!existsSync(tsContractsPath)) {
  failures.push(`Missing TypeScript wire contract mirror: ${tsContractsPath}`);
} else {
  const tsText = readFileSync(tsContractsPath, "utf8");
  for (const symbol of [
    "SourceKind",
    "SessionPhase",
    "UnknownReason",
    "RiskLevel",
    "StageToTauriMsg",
    "TauriToStageMsg",
  ]) {
    if (!tsText.includes(symbol)) {
      failures.push(`apps/cockpit-ui/src/contracts/types.ts is missing required contract symbol: ${symbol}`);
    }
  }
}

if (failures.length > 0) {
  console.error(`Honesty gate failed with ${failures.length} issue(s):`);
  for (const item of failures) console.error(`  - ${item}`);
  process.exit(1);
}

console.log("Honesty gate passed: Rust magpie-contracts invariants & TS wire contracts verified.");
