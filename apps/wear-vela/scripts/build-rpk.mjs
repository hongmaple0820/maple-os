/**
 * @fileoverview Xiaomi Vela QuickApp `.rpk` validator & packager for Magpie Deck.
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const VELA_ROOT = resolve(HERE, "..");

export function validateVelaQuickApp(velaRoot = VELA_ROOT) {
  const manifestPath = join(velaRoot, "manifest.json");
  const srcManifestPath = join(velaRoot, "src", "manifest.json");
  const indexUxPath = join(velaRoot, "src", "pages", "index", "index.ux");
  const logoPath = join(velaRoot, "src", "common", "logo.png");
  const errors = [];

  if (!existsSync(manifestPath)) errors.push("Missing apps/wear-vela/manifest.json");
  if (!existsSync(srcManifestPath)) errors.push("Missing apps/wear-vela/src/manifest.json");
  if (!existsSync(indexUxPath)) errors.push("Missing apps/wear-vela/src/pages/index/index.ux");
  if (!existsSync(logoPath)) errors.push("Missing apps/wear-vela/src/common/logo.png");

  let manifest = null;
  if (existsSync(srcManifestPath)) {
    manifest = JSON.parse(readFileSync(srcManifestPath, "utf8"));
    if (manifest?.config?.designWidth !== 192) {
      errors.push(`Expected designWidth 192, got ${String(manifest?.config?.designWidth)}`);
    }
    const feats = new Set((manifest.features ?? []).map((f) => f.name));
    if (!feats.has("system.interconnect")) errors.push("Missing system.interconnect feature");
    if (!feats.has("system.vibrator")) errors.push("Missing system.vibrator feature");
  }

  if (existsSync(indexUxPath)) {
    const ux = readFileSync(indexUxPath, "utf8");
    if (!ux.includes("#000000")) errors.push("index.ux must use OLED #000000 background");
    if (!ux.includes('if="{{canApproveOnWrist}}"')) errors.push("index.ux must hide Allow button via canApproveOnWrist guard");
  }

  return { ok: errors.length === 0, errors, manifest };
}

export function buildRpk({ velaRoot = VELA_ROOT, outDir = join(velaRoot, "dist") } = {}) {
  const check = validateVelaQuickApp(velaRoot);
  if (!check.ok) {
    throw new Error(`Vela QuickApp validation failed: ${check.errors.join("; ")}`);
  }

  const version = (check.manifest.versionName || "0.1.0").replace(/^v/i, "");
  const rpkFile = `${check.manifest.package}-v${version}.rpk`;
  mkdirSync(outDir, { recursive: true });
  const rpkPath = join(outDir, rpkFile);
  rmSync(rpkPath, { force: true });

  const srcDir = join(velaRoot, "src");
  if (process.platform === "win32") {
    const tmpZip = join(outDir, `${check.manifest.package}-v${version}.zip`);
    rmSync(tmpZip, { force: true });
    const srcEsc = join(srcDir, "*").replace(/'/g, "''");
    const zipEsc = tmpZip.replace(/'/g, "''");
    execFileSync(
      "powershell",
      ["-NoProfile", "-Command", `Compress-Archive -Path '${srcEsc}' -DestinationPath '${zipEsc}' -Force`],
      { stdio: "pipe" },
    );
    writeFileSync(rpkPath, readFileSync(tmpZip));
    rmSync(tmpZip, { force: true });
  } else {
    execFileSync("zip", ["-rq", rpkPath, "."], { cwd: srcDir, stdio: "pipe" });
  }

  const sha256 = createHash("sha256").update(readFileSync(rpkPath)).digest("hex").toLowerCase();
  return {
    ok: true,
    file: rpkFile,
    path: rpkPath,
    size: statSync(rpkPath).size,
    sha256,
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const out = buildRpk();
  console.log(`Built Xiaomi Vela QuickApp package: ${out.path} (${out.size} bytes, sha256=${out.sha256})`);
}
