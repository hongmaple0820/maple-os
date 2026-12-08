import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  DEFAULT_REGISTRY,
  REPO_ROOT,
  inspectLightweightDaemonTarball,
  parseArgs,
  readRepoVersions,
  resolveWindowsSystemProxy,
  runWithRetry,
  syncRepoVersions,
  validateVersionSync,
  withInheritedSystemProxy,
} from "./release.mjs";
import { packOfflineBundles, parseOfflineArgs } from "./pack-offline.mjs";

test("parseArgs parses all release modes, aliases, and rejects invalid flags", () => {
  const def = parseArgs([]);
  assert.equal(def.mode, "split");
  assert.equal(def.registry, DEFAULT_REGISTRY);

  assert.equal(parseArgs(["--mode=ci"]).mode, "split");
  assert.equal(parseArgs(["--mode", "local"]).mode, "npm-only");
  assert.equal(parseArgs(["--mode=github-only"]).mode, "github");
  assert.equal(parseArgs(["--mode", "pack"]).mode, "pack");

  const custom = parseArgs(["--mode=npm-only", "--version", "v0.2.0", "--dry-run", "--otp=654321"]);
  assert.equal(custom.version, "0.2.0");
  assert.equal(custom.dryRun, true);
  assert.equal(custom.otp, "654321");

  assert.throws(() => parseArgs(["--mode", "invalid"]));
  assert.throws(() => parseArgs(["--version", "not-semver"]));
});

test("resolveWindowsSystemProxy & withInheritedSystemProxy inherit active system proxy cleanly", () => {
  const mockReg = () => "ProxyEnable    REG_DWORD    0x1\nProxyServer    REG_SZ    127.0.0.1:7897\n";
  const resolved = resolveWindowsSystemProxy({ platform: "win32", readReg: mockReg });
  assert.equal(resolved, "http://127.0.0.1:7897");

  const injected = withInheritedSystemProxy({}, { platform: "win32", readReg: mockReg });
  assert.equal(injected.HTTP_PROXY, "http://127.0.0.1:7897");
  assert.equal(injected.HTTPS_PROXY, "http://127.0.0.1:7897");

  const preserved = withInheritedSystemProxy(
    { HTTP_PROXY: "http://custom:8080", HTTPS_PROXY: "https://custom:8443" },
    { platform: "win32", readReg: mockReg },
  );
  assert.equal(preserved.HTTP_PROXY, "http://custom:8080");
});

test("readRepoVersions, syncRepoVersions & validateVersionSync align packages, Rust, Android, Vela & Harmony", () => {
  const tmp = mkdtempSync(join(tmpdir(), "magpie-deck-ver-"));
  try {
    mkdirSync(join(tmp, "packages", "core"), { recursive: true });
    mkdirSync(join(tmp, "apps", "desktop-rust"), { recursive: true });
    mkdirSync(join(tmp, "apps", "mobile", "android", "app"), { recursive: true });
    mkdirSync(join(tmp, "apps", "wear-vela"), { recursive: true });
    mkdirSync(join(tmp, "apps", "wear-harmony", "AppScope"), { recursive: true });

    writeFileSync(join(tmp, "package.json"), JSON.stringify({ name: "magpie-deck", version: "0.1.0" }));
    writeFileSync(join(tmp, "packages", "core", "package.json"), JSON.stringify({ name: "@magpie-deck/core", version: "0.1.1" }));
    writeFileSync(join(tmp, "apps", "desktop-rust", "Cargo.toml"), '[package]\nname = "magpie-deck-stage"\nversion = "0.1.0"\n');
    writeFileSync(join(tmp, "apps", "mobile", "android", "app", "build.gradle.kts"), 'android { defaultConfig { versionName = "0.1.0" } }\n');
    writeFileSync(join(tmp, "apps", "wear-vela", "manifest.json"), JSON.stringify({ package: "top.hongmaple.vela", versionName: "0.1.0" }));
    writeFileSync(join(tmp, "apps", "wear-harmony", "AppScope", "app.json5"), '{ "app": { "versionName": "0.1.0" } }\n');

    assert.equal(validateVersionSync(readRepoVersions(tmp)).ok, false);
    const synced = syncRepoVersions("0.2.0", tmp);
    assert.equal(validateVersionSync(synced).ok, true);
    assert.equal(synced.root, "0.2.0");
    assert.equal(synced.rust, "0.2.0");
    assert.equal(synced.android, "0.2.0");
    assert.equal(synced.vela, "0.2.0");
    assert.equal(synced.harmony, "0.2.0");
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("inspectLightweightDaemonTarball rejects heavy prebuilt binaries or oversized packages", () => {
  assert.equal(
    inspectLightweightDaemonTarball(["package/LICENSE", "package/src/cli.mjs"], 120_000).ok,
    true,
  );
  assert.equal(
    inspectLightweightDaemonTarball(["package/LICENSE", "package/src/cli.mjs", "package/magpie-deck-stage.exe"], 2_000_000).ok,
    false,
  );
});

test("runWithRetry succeeds idempotently after transient failures", async () => {
  let calls = 0;
  const out = await runWithRetry(
    () => {
      calls += 1;
      if (calls < 2) throw new Error("transient gh network error");
      return "ok";
    },
    { attempts: 3, delayMs: 5 },
  );
  assert.equal(calls, 2);
  assert.equal(out, "ok");
});

test("packOfflineBundles builds real win32-x64 zip archive and SHA256SUMS.txt", async () => {
  const parsed = parseOfflineArgs(["--version=v0.1.0", "--platforms=win32-x64", "--skip-tarballs"]);
  assert.equal(parsed.version, "0.1.0");
  const work = mkdtempSync(join(tmpdir(), "magpie-deck-pack-"));
  const binDir = join(work, "bins");
  const outDir = join(work, "out");
  try {
    mkdirSync(binDir, { recursive: true });
    writeFileSync(join(binDir, "magpie-deck-stage.exe"), "MZ-mock-stage");
    writeFileSync(join(binDir, "WebView2Loader.dll"), "MZ-mock-wv2");

    const res = await packOfflineBundles({
      binariesDir: binDir,
      outDir,
      platforms: ["win32-x64"],
      skipTarballs: true,
    });
    assert.equal(res.ok, true);
    assert.equal(res.bundles.length, 1);
    const zipPath = res.bundles[0].path;
    assert.ok(existsSync(zipPath));
    const expectedHash = createHash("sha256").update(readFileSync(zipPath)).digest("hex").toLowerCase();
    const sums = readFileSync(res.sums.path, "utf8");
    assert.ok(sums.includes(`${expectedHash}  ${res.bundles[0].file}`));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("release.mjs runs cleanly when invoked by absolute path from an external CWD", () => {
  const extCwd = mkdtempSync(join(tmpdir(), "magpie-ext-cwd-"));
  try {
    const res = spawnSync(
      process.execPath,
      [join(REPO_ROOT, "scripts", "release.mjs"), "--mode", "pack", "--dry-run", "--skip-tests", "--allow-dirty"],
      { cwd: extCwd, encoding: "utf8" },
    );
    assert.equal(res.status, 0, res.stderr || res.stdout);
    assert.match(res.stdout, /Dual-track release flow complete/);
  } finally {
    rmSync(extCwd, { recursive: true, force: true });
    rmSync(join(REPO_ROOT, "dist"), { recursive: true, force: true });
  }
});
