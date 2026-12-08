/**
 * @fileoverview Pure offline multi-platform bundle builder for Magpie Deck (鹊枢).
 * Produces self-contained zero-network archives for win32-x64, darwin-arm64, darwin-x64,
 * and linux-x64, optional @magpie-deck/daemon tarball, and unified SHA256SUMS.txt.
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(HERE, "..");

export const OFFLINE_PLATFORMS = Object.freeze({
  "win32-x64": Object.freeze({
    id: "win32-x64",
    platform: "win32",
    arch: "x64",
    format: "zip",
    binName: "magpie-deck-stage.exe",
    extras: Object.freeze(["WebView2Loader.dll"]),
  }),
  "darwin-arm64": Object.freeze({
    id: "darwin-arm64",
    platform: "darwin",
    arch: "arm64",
    format: "tar.gz",
    binName: "magpie-deck-stage-darwin-arm64",
    extras: Object.freeze([]),
  }),
  "darwin-x64": Object.freeze({
    id: "darwin-x64",
    platform: "darwin",
    arch: "x64",
    format: "tar.gz",
    binName: "magpie-deck-stage-darwin-x64",
    extras: Object.freeze([]),
  }),
  "linux-x64": Object.freeze({
    id: "linux-x64",
    platform: "linux",
    arch: "x64",
    format: "tar.gz",
    binName: "magpie-deck-stage-linux-x64",
    extras: Object.freeze([]),
  }),
});

export function parseOfflineArgs(argv = []) {
  const opts = {
    version: "",
    binariesDir: "",
    outDir: "",
    platforms: Object.keys(OFFLINE_PLATFORMS),
    skipTarballs: false,
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    const nextVal = () => {
      if (i + 1 >= argv.length) throw new Error(`Argument ${a} missing value`);
      return argv[++i];
    };
    if (a === "-h" || a === "--help") opts.help = true;
    else if (a === "--version") opts.version = nextVal();
    else if (a.startsWith("--version=")) opts.version = a.slice("--version=".length);
    else if (a === "--binaries-dir") opts.binariesDir = nextVal();
    else if (a.startsWith("--binaries-dir=")) opts.binariesDir = a.slice("--binaries-dir=".length);
    else if (a === "--out-dir") opts.outDir = nextVal();
    else if (a.startsWith("--out-dir=")) opts.outDir = a.slice("--out-dir=".length);
    else if (a === "--platforms") opts.platforms = nextVal().split(",").map((s) => s.trim()).filter(Boolean);
    else if (a.startsWith("--platforms=")) opts.platforms = a.slice("--platforms=".length).split(",").map((s) => s.trim()).filter(Boolean);
    else if (a === "--skip-tarballs") opts.skipTarballs = true;
    else throw new Error(`Unknown argument: ${a}`);
  }

  for (const p of opts.platforms) {
    if (!OFFLINE_PLATFORMS[p]) {
      throw new Error(`Unsupported platform "${p}", expected one of: ${Object.keys(OFFLINE_PLATFORMS).join(", ")}`);
    }
  }
  opts.version = opts.version.replace(/^v/i, "");
  return opts;
}

function sha256File(filePath) {
  return createHash("sha256").update(readFileSync(filePath)).digest("hex").toLowerCase();
}

function createZipArchive(sourceDir, folderName, destZip) {
  rmSync(destZip, { force: true });
  if (process.platform === "win32") {
    const srcEsc = join(sourceDir, folderName).replace(/'/g, "''");
    const dstEsc = destZip.replace(/'/g, "''");
    execFileSync(
      "powershell",
      ["-NoProfile", "-Command", `Compress-Archive -Path '${srcEsc}' -DestinationPath '${dstEsc}' -Force`],
      { stdio: "pipe" },
    );
  } else {
    execFileSync("zip", ["-rq", destZip, folderName], { cwd: sourceDir, stdio: "pipe" });
  }
}

function createTarGzArchive(sourceDir, folderName, destTarGz) {
  rmSync(destTarGz, { force: true });
  execFileSync("tar", ["-czf", destTarGz, "-C", sourceDir, folderName], { stdio: "pipe" });
}

function copyWorkspaceRuntimeDirs(rootDir, stageDir) {
  for (const parent of ["packages", "plugins"]) {
    const srcParent = join(rootDir, parent);
    if (!existsSync(srcParent)) continue;
    for (const ent of readdirSync(srcParent, { withFileTypes: true })) {
      if (!ent.isDirectory()) continue;
      cpSync(join(srcParent, ent.name), join(stageDir, parent, ent.name), {
        recursive: true,
        filter: (p) => !/node_modules|\.git|dist|coverage/.test(basename(p)),
      });
    }
  }
  for (const appName of ["daemon", "web-cockpit"]) {
    const appSrc = join(rootDir, "apps", appName);
    if (existsSync(appSrc)) {
      cpSync(appSrc, join(stageDir, "apps", appName), {
        recursive: true,
        filter: (p) => !/node_modules|\.git|dist|coverage/.test(basename(p)),
      });
    }
  }
}

function packNpmTarball(workspaceDir, destDir) {
  mkdirSync(destDir, { recursive: true });
  const raw = execFileSync("npm", ["pack", "--json", "--pack-destination", destDir], {
    cwd: workspaceDir,
    encoding: "utf8",
    shell: process.platform === "win32",
  });
  const info = JSON.parse(raw || "[]")[0];
  if (!info?.filename) throw new Error(`npm pack did not return filename for ${workspaceDir}`);
  return join(destDir, info.filename);
}

function verifyStagedOfflineTree(stageDir, spec, hasBinaries) {
  const required = [
    "package.json",
    "LICENSE",
    "install.ps1",
    "uninstall.ps1",
    "install.sh",
    "uninstall.sh",
    "apps/daemon/src/cli.mjs",
    "packages/core/src/index.mjs",
    "packages/contracts/src/index.mjs",
  ];
  for (const rel of required) {
    if (!existsSync(join(stageDir, rel))) {
      throw new Error(`Offline bundle for ${spec.id} missing required file: ${rel}`);
    }
  }
  if (hasBinaries) {
    for (const asset of [spec.binName, ...spec.extras]) {
      const p = join(stageDir, "apps", "desktop-rust", asset);
      if (!existsSync(p)) {
        throw new Error(`Offline bundle for ${spec.id} missing staged native binary: apps/desktop-rust/${asset}`);
      }
    }
  }
}

/**
 * Build zero-network offline bundles + SHA256SUMS.txt.
 */
export async function packOfflineBundles({
  rootDir = REPO_ROOT,
  version,
  binariesDir = "",
  outDir,
  platforms = Object.keys(OFFLINE_PLATFORMS),
  skipTarballs = false,
  skipVerify = false,
} = {}) {
  const rootPkg = JSON.parse(readFileSync(join(rootDir, "package.json"), "utf8"));
  const resolvedVer = (version || rootPkg.version || "0.1.0").replace(/^v/i, "");
  const resolvedOut = resolve(outDir || join(rootDir, "dist"));
  mkdirSync(resolvedOut, { recursive: true });

  const work = mkdtempSync(join(tmpdir(), "magpie-deck-offline-"));
  const bundles = [];
  const artifacts = [];

  try {
    for (const platformId of platforms) {
      const spec = OFFLINE_PLATFORMS[platformId];
      if (!spec) throw new Error(`Unknown platform ${platformId}`);

      const folderName = `magpie-deck-v${resolvedVer}-${spec.id}`;
      const stageDir = join(work, folderName);
      mkdirSync(stageDir, { recursive: true });

      copyWorkspaceRuntimeDirs(rootDir, stageDir);

      for (const file of ["package.json", "LICENSE", "THIRD-PARTY-NOTICES.md", "install.ps1", "uninstall.ps1", "install.sh", "uninstall.sh"]) {
        const src = join(rootDir, file);
        if (existsSync(src)) cpSync(src, join(stageDir, file));
      }

      if (binariesDir && existsSync(binariesDir)) {
        const rustDest = join(stageDir, "apps", "desktop-rust");
        mkdirSync(rustDest, { recursive: true });
        for (const asset of [spec.binName, ...spec.extras]) {
          const srcAsset = join(binariesDir, asset);
          if (existsSync(srcAsset)) {
            cpSync(srcAsset, join(rustDest, asset));
          }
        }
      }

      const offlineReadme = [
        `Magpie Deck (鹊枢) Offline Release Bundle v${resolvedVer} (${spec.id})`,
        "====================================================================",
        "Includes microkernel daemon, 29-client scanner, HUD/Multi-Pet stage, lazy T3 workbench,",
        "wearable bridge, IM bot bus, zero-build Web cockpit, and install scripts.",
        "",
        "Windows PowerShell: .\\install.ps1",
        "macOS / Linux sh  : ./install.sh",
      ].join("\n");
      writeFileSync(join(stageDir, "OFFLINE-README.txt"), `${offlineReadme}\n`, "utf8");

      if (!skipVerify) {
        verifyStagedOfflineTree(stageDir, spec, Boolean(binariesDir && existsSync(binariesDir)));
      }

      const archiveFile = `${folderName}.${spec.format}`;
      const archivePath = join(resolvedOut, archiveFile);
      if (spec.format === "zip") {
        createZipArchive(work, folderName, archivePath);
      } else {
        createTarGzArchive(work, folderName, archivePath);
      }

      const record = {
        platform: spec.id,
        file: archiveFile,
        path: archivePath,
        size: statSync(archivePath).size,
        sha256: sha256File(archivePath),
        verified: !skipVerify,
      };
      bundles.push(record);
      artifacts.push(record);
    }

    const tarballs = [];
    if (!skipTarballs) {
      const daemonTgz = packNpmTarball(join(rootDir, "apps", "daemon"), resolvedOut);
      const tgzName = basename(daemonTgz);
      const tgzRec = {
        name: "@magpie-deck/daemon",
        file: tgzName,
        path: daemonTgz,
        size: statSync(daemonTgz).size,
        sha256: sha256File(daemonTgz),
      };
      tarballs.push(tgzRec);
      artifacts.push(tgzRec);
    }

    const sumsLines = artifacts.map((a) => `${a.sha256}  ${a.file}`);
    const sumsPath = join(resolvedOut, "SHA256SUMS.txt");
    writeFileSync(sumsPath, `${sumsLines.join("\n")}\n`, "utf8");

    return {
      ok: true,
      version: resolvedVer,
      outDir: resolvedOut,
      bundles,
      tarballs,
      sums: { path: sumsPath, lines: sumsLines },
    };
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const opts = parseOfflineArgs(process.argv.slice(2));
  if (opts.help) {
    console.log("Usage: node scripts/pack-offline.mjs [--version <ver>] [--binaries-dir <dir>] [--out-dir <dir>] [--platforms win32-x64,...] [--skip-tarballs]");
    process.exit(0);
  }
  packOfflineBundles(opts)
    .then((res) => {
      console.log(`Offline bundles created (v${res.version}) at ${res.outDir}:`);
      for (const b of res.bundles) console.log(`  - ${b.file} (${Math.round(b.size / 1024)} KB)`);
      for (const t of res.tarballs) console.log(`  - ${t.file} (${Math.round(t.size / 1024)} KB)`);
      console.log(`  - ${res.sums.path}`);
    })
    .catch((err) => {
      console.error(err?.message || err);
      process.exit(1);
    });
}
