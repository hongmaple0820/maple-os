/**
 * @fileoverview End-to-end tests for hardened install, update rollback, status doctor,
 * SHA-256 tamper rejection, dangerous-path guardrail, and safe uninstall data preservation.
 */

import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { packOfflineBundles } from "./pack-offline.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(HERE, "..");
const INSTALL_PS1 = join(REPO_ROOT, "install.ps1");
const UNINSTALL_PS1 = join(REPO_ROOT, "uninstall.ps1");

function runPs1(scriptPath, args = [], extraEnv = {}) {
  const res = spawnSync(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", scriptPath, ...args],
    {
      cwd: tmpdir(), // prove arbitrary external CWD works cleanly
      env: { ...process.env, ...extraEnv },
      encoding: "utf8",
    },
  );
  return res;
}

test("hardened offline ZIP install -> status -> tampered rollback -> safe uninstall preserving user data", async () => {
  if (process.platform !== "win32") {
    return;
  }

  const work = mkdtempSync(join(tmpdir(), "magpie-lifecycle-"));
  const binDirMock = join(work, "mock-bins");
  const bundleOut = join(work, "bundle-out");
  const installDir = join(work, "ProgramInstall", "MagpieDeck");
  const shimBin = join(installDir, "bin");
  const deckHome = join(work, "IsolatedDeckHome");

  try {
    // Prepare mock Rust stage binaries & pack a real win32-x64 offline ZIP + SHA256SUMS.txt
    mkdirSync(binDirMock, { recursive: true });
    mkdirSync(deckHome, { recursive: true });
    writeFileSync(join(binDirMock, "magpie-deck-stage.exe"), "MZ-test-stage", "utf8");
    writeFileSync(join(binDirMock, "WebView2Loader.dll"), "MZ-test-wv2", "utf8");

    const packed = await packOfflineBundles({
      rootDir: REPO_ROOT,
      binariesDir: binDirMock,
      outDir: bundleOut,
      platforms: ["win32-x64"],
      skipTarballs: true,
    });
    assert.equal(packed.ok, true);
    const zipPath = packed.bundles[0].path;
    assert.equal(packed.bundles[0].verified, true);

    // 1. Dangerous root-path guardrail must refuse InstallDir=C:\ immediately
    const unsafeRes = runPs1(INSTALL_PS1, ["-Action", "install", "-InstallDir", "C:\\", "-NoPath"], {
      MAGPIE_DECK_HOME: deckHome,
    });
    assert.notEqual(unsafeRes.status, 0);
    assert.match(unsafeRes.stderr + unsafeRes.stdout, /dangerous|drive root/i);

    // 2. Offline ZIP install with automatic sibling SHA256SUMS.txt verification
    const instRes = runPs1(
      INSTALL_PS1,
      ["-Action", "install", "-OfflineZip", zipPath, "-InstallDir", installDir, "-BinDir", shimBin, "-NoPath"],
      { MAGPIE_DECK_HOME: deckHome },
    );
    assert.equal(instRes.status, 0, instRes.stderr || instRes.stdout);
    assert.match(instRes.stdout, /SHA-256 verified/i);
    assert.ok(existsSync(join(installDir, "install-manifest.json")));
    assert.ok(existsSync(join(shimBin, "magpie-deckd.cmd")));

    const manifest = JSON.parse(readFileSync(join(installDir, "install-manifest.json"), "utf8"));
    assert.equal(manifest.stageBinary, true);
    assert.equal(manifest.archiveSha256, packed.bundles[0].sha256);

    // Run installed CLI shim directly from external directory
    const shimExec = spawnSync(join(shimBin, "magpie-deckd.cmd"), ["--version"], {
      cwd: work,
      shell: true,
      encoding: "utf8",
    });
    assert.equal(shimExec.status, 0, shimExec.stderr || shimExec.stdout);
    assert.match(shimExec.stdout, /magpie-deckd v/);

    // 3. Health doctor status check
    const statusRes = runPs1(
      INSTALL_PS1,
      ["-Action", "status", "-InstallDir", installDir, "-BinDir", shimBin],
      { MAGPIE_DECK_HOME: deckHome },
    );
    assert.equal(statusRes.status, 0, statusRes.stderr || statusRes.stdout);
    assert.match(statusRes.stdout, /cliHealthy=True/);

    // 4. Tampered SHA-256 update rejection leaves existing installation 100% intact
    const badZip = join(bundleOut, "tampered.zip");
    writeFileSync(badZip, "not-a-valid-zip-tampered", "utf8");
    const badUpd = runPs1(
      INSTALL_PS1,
      [
        "-Action", "update",
        "-OfflineZip", badZip,
        "-ExpectedSha256", packed.bundles[0].sha256,
        "-InstallDir", installDir,
        "-BinDir", shimBin,
        "-NoPath",
      ],
      { MAGPIE_DECK_HOME: deckHome },
    );
    assert.notEqual(badUpd.status, 0);
    assert.match(badUpd.stderr + badUpd.stdout, /SHA-256 checksum mismatch/i);
    // Original CLI shim still works after aborted update
    const stillWorking = spawnSync(join(shimBin, "magpie-deckd.cmd"), ["--version"], {
      cwd: work,
      shell: true,
      encoding: "utf8",
    });
    assert.equal(stillWorking.status, 0);

    // 5. Safe uninstall preserves MAGPIE_DECK_HOME user files by default
    const userDataFile = join(deckHome, "user-settings.json");
    writeFileSync(userDataFile, '{"keepMe":true}', "utf8");

    const uninstSafe = runPs1(
      UNINSTALL_PS1,
      ["-InstallDir", installDir, "-BinDir", shimBin, "-NoPath", "-Yes"],
      { MAGPIE_DECK_HOME: deckHome },
    );
    assert.equal(uninstSafe.status, 0, uninstSafe.stderr || uninstSafe.stdout);
    assert.equal(existsSync(installDir), false);
    assert.equal(existsSync(userDataFile), true, "User data MUST be preserved without -PurgeData");

    // 6. Uninstall with -PurgeData -Yes deletes MAGPIE_DECK_HOME cleanly
    const uninstPurge = runPs1(
      UNINSTALL_PS1,
      ["-InstallDir", installDir, "-BinDir", shimBin, "-NoPath", "-Yes", "-PurgeData"],
      { MAGPIE_DECK_HOME: deckHome },
    );
    assert.equal(uninstPurge.status, 0, uninstPurge.stderr || uninstPurge.stdout);
    assert.equal(existsSync(deckHome), false);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});
