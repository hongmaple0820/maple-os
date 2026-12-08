/**
 * @fileoverview Dual-track release suite for Magpie Deck (鹊枢).
 * Track A: Lightweight npm tarball (<1MB, browser Web 2FA auth, zero prebuilt binaries).
 * Track B: GitHub Actions 4-platform Rust native stage + offline bundles + SHA256SUMS.txt.
 * Supports arbitrary CWD invocation, full-repo version sync, Windows proxy inheritance,
 * and idempotent gh retries.
 */

import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(HERE, "..");
export const DEFAULT_REGISTRY = "https://registry.npmjs.org/";
export const GITHUB_REPO = "hongmaple0820/magpie-deck";

const MODE_ALIAS = {
  split: "split",
  ci: "split",
  github: "github",
  "github-only": "github",
  "rust-only": "github",
  "npm-only": "npm-only",
  local: "npm-only",
  pack: "pack",
};

export function parseArgs(argv = []) {
  const opts = {
    mode: "split",
    version: "",
    dryRun: false,
    buildRust: false,
    skipRust: false,
    skipTests: false,
    skipGit: false,
    waitCi: false,
    allowDirty: false,
    keepDist: false,
    otp: "",
    registry: DEFAULT_REGISTRY,
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    const nextVal = () => {
      if (i + 1 >= argv.length) throw new Error(`Argument ${a} missing value`);
      return argv[++i];
    };
    if (a === "-h" || a === "--help") opts.help = true;
    else if (a === "--mode") opts.mode = nextVal();
    else if (a.startsWith("--mode=")) opts.mode = a.slice(7);
    else if (a === "--version") opts.version = nextVal();
    else if (a.startsWith("--version=")) opts.version = a.slice(10);
    else if (a === "--dry-run") opts.dryRun = true;
    else if (a === "--build-rust") opts.buildRust = true;
    else if (a === "--skip-rust") opts.skipRust = true;
    else if (a === "--skip-tests") opts.skipTests = true;
    else if (a === "--skip-git") opts.skipGit = true;
    else if (a === "--wait-ci") opts.waitCi = true;
    else if (a === "--allow-dirty") opts.allowDirty = true;
    else if (a === "--keep-dist") opts.keepDist = true;
    else if (a === "--otp") opts.otp = nextVal();
    else if (a.startsWith("--otp=")) opts.otp = a.slice(6);
    else if (a === "--registry") opts.registry = nextVal();
    else if (a.startsWith("--registry=")) opts.registry = a.slice(11);
    else throw new Error(`Unknown option: ${a}`);
  }

  const canonical = MODE_ALIAS[opts.mode];
  if (!canonical) {
    throw new Error(`Unsupported --mode "${opts.mode}" (expected split | github | npm-only | pack)`);
  }
  opts.mode = canonical;

  if (opts.version && !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(opts.version.replace(/^v/i, ""))) {
    throw new Error(`Invalid semver version: ${opts.version}`);
  }
  opts.version = opts.version.replace(/^v/i, "");
  return opts;
}

/**
 * Resolve Windows user Internet Settings proxy URL if enabled.
 * Exported for unit testing with mock registry values.
 */
export function resolveWindowsSystemProxy({ platform = process.platform, readReg } = {}) {
  if (platform !== "win32") return null;
  try {
    let rawOut = "";
    if (typeof readReg === "function") {
      rawOut = String(readReg() ?? "");
    } else {
      rawOut = execFileSync(
        "reg",
        ["query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings", "/v", "Proxy*"],
        { encoding: "utf8", windowsHide: true },
      );
    }
    const enableMatch = /ProxyEnable\s+REG_DWORD\s+(0x[0-9a-f]+|\d+)/i.exec(rawOut);
    if (!enableMatch) return null;
    const enabled = Number(enableMatch[1]) === 1;
    if (!enabled) return null;
    const serverMatch = /ProxyServer\s+REG_SZ\s+([^\r\n]+)/i.exec(rawOut);
    if (!serverMatch || !serverMatch[1]) return null;
    const rawServer = serverMatch[1].trim();
    if (!rawServer) return null;
    // Handle `http=127.0.0.1:7897;https=127.0.0.1:7897` or plain `127.0.0.1:7897`
    let hostPort = rawServer;
    if (rawServer.includes("=")) {
      const httpsPart = /https=([^;\s]+)/i.exec(rawServer);
      const httpPart = /http=([^;\s]+)/i.exec(rawServer);
      hostPort = httpsPart?.[1] || httpPart?.[1] || "";
    }
    if (!hostPort) return null;
    return hostPort.includes("://") ? hostPort : `http://${hostPort}`;
  } catch {
    return null;
  }
}

export function withInheritedSystemProxy(baseEnv = process.env, opts = {}) {
  const hasHttp = Boolean(baseEnv.HTTP_PROXY || baseEnv.http_proxy);
  const hasHttps = Boolean(baseEnv.HTTPS_PROXY || baseEnv.https_proxy);
  if (hasHttp && hasHttps) return baseEnv;
  const proxyUrl = resolveWindowsSystemProxy(opts);
  if (!proxyUrl) return baseEnv;
  return {
    ...baseEnv,
    ...(!hasHttp ? { HTTP_PROXY: proxyUrl } : {}),
    ...(!hasHttps ? { HTTPS_PROXY: proxyUrl } : {}),
  };
}

function discoverWorkspacePackageJsonPaths(root) {
  const rels = ["package.json"];
  for (const parent of ["packages", "apps", "plugins"]) {
    const parentDir = join(root, parent);
    if (!existsSync(parentDir)) continue;
    for (const ent of readdirSync(parentDir, { withFileTypes: true })) {
      if (!ent.isDirectory()) continue;
      const pkgPath = join(parentDir, ent.name, "package.json");
      if (existsSync(pkgPath)) {
        rels.push(`${parent}/${ent.name}/package.json`);
      }
    }
  }
  return rels;
}

export function readRepoVersions(root = REPO_ROOT) {
  const pkgVersions = {};
  for (const rel of discoverWorkspacePackageJsonPaths(root)) {
    const data = JSON.parse(readFileSync(join(root, rel), "utf8"));
    pkgVersions[rel] = data.version ?? null;
  }

  const cargoPath = join(root, "apps", "desktop-rust", "Cargo.toml");
  let rust = null;
  if (existsSync(cargoPath)) {
    const cargo = readFileSync(cargoPath, "utf8");
    const m = /^version\s*=\s*"([^"]+)"/m.exec(cargo);
    rust = m ? m[1] : null;
  }

  const gradlePath = join(root, "apps", "mobile", "android", "app", "build.gradle.kts");
  let android = null;
  if (existsSync(gradlePath)) {
    const gradle = readFileSync(gradlePath, "utf8");
    const m = /versionName\s*=\s*"([^"]+)"/.exec(gradle);
    android = m ? m[1] : null;
  }

  const velaPath = join(root, "apps", "wear-vela", "manifest.json");
  let vela = null;
  if (existsSync(velaPath)) {
    vela = JSON.parse(readFileSync(velaPath, "utf8")).versionName ?? null;
  }

  const harmonyPath = join(root, "apps", "wear-harmony", "AppScope", "app.json5");
  let harmony = null;
  if (existsSync(harmonyPath)) {
    const appJson5 = readFileSync(harmonyPath, "utf8");
    const m = /"versionName"\s*:\s*"([^"]+)"/.exec(appJson5);
    harmony = m ? m[1] : null;
  }

  return {
    root: pkgVersions["package.json"] ?? null,
    packages: pkgVersions,
    rust,
    android,
    vela,
    harmony,
  };
}

export function validateVersionSync(versions) {
  const all = new Set();
  for (const v of Object.values(versions.packages ?? {})) {
    if (v) all.add(v);
  }
  for (const extra of [versions.rust, versions.android, versions.vela, versions.harmony]) {
    if (extra) all.add(extra);
  }
  return { ok: all.size === 1, versions };
}

export function syncRepoVersions(newVersion, root = REPO_ROOT) {
  for (const rel of discoverWorkspacePackageJsonPaths(root)) {
    const full = join(root, rel);
    const data = JSON.parse(readFileSync(full, "utf8"));
    data.version = newVersion;
    writeFileSync(full, `${JSON.stringify(data, null, 2)}\n`, "utf8");
  }

  const cargoPath = join(root, "apps", "desktop-rust", "Cargo.toml");
  if (existsSync(cargoPath)) {
    const cargo = readFileSync(cargoPath, "utf8");
    writeFileSync(cargoPath, cargo.replace(/^(version\s*=\s*)"[^"]+"/m, `$1"${newVersion}"`), "utf8");
  }

  const gradlePath = join(root, "apps", "mobile", "android", "app", "build.gradle.kts");
  if (existsSync(gradlePath)) {
    const gradle = readFileSync(gradlePath, "utf8");
    writeFileSync(gradlePath, gradle.replace(/(versionName\s*=\s*)"[^"]+"/, `$1"${newVersion}"`), "utf8");
  }

  for (const velaRel of ["apps/wear-vela/manifest.json", "apps/wear-vela/src/manifest.json"]) {
    const velaPath = join(root, velaRel);
    if (existsSync(velaPath)) {
      const data = JSON.parse(readFileSync(velaPath, "utf8"));
      data.versionName = newVersion;
      writeFileSync(velaPath, `${JSON.stringify(data, null, 2)}\n`, "utf8");
    }
  }

  const harmonyPath = join(root, "apps", "wear-harmony", "AppScope", "app.json5");
  if (existsSync(harmonyPath)) {
    const raw = readFileSync(harmonyPath, "utf8");
    writeFileSync(harmonyPath, raw.replace(/("versionName"\s*:\s*)"[^"]+"/, `$1"${newVersion}"`), "utf8");
  }

  return readRepoVersions(root);
}

/**
 * Verify lightweight npm tarball contains CLI + LICENSE, < 1MB, and zero prebuilt binaries.
 */
export function inspectLightweightDaemonTarball(entries = [], sizeBytes = 0) {
  const set = new Set(entries.map((s) => s.trim()).filter(Boolean));
  const heavy = [...set].filter((n) => /\.(exe|dll|apk|hap|rpk)$/i.test(n) || /magpie-deck-stage/.test(n));
  const hasEntry = set.has("package/src/cli.mjs") && set.has("package/LICENSE");
  const sizeOk = sizeBytes > 0 && sizeBytes < 1024 * 1024;
  return {
    ok: hasEntry && heavy.length === 0 && sizeOk,
    hasEntry,
    heavy,
    sizeOk,
  };
}

export async function runWithRetry(fn, { attempts = 3, delayMs = 1500 } = {}) {
  let lastErr = null;
  for (let i = 1; i <= attempts; i += 1) {
    try {
      return await fn(i);
    } catch (err) {
      lastErr = err;
      if (i < attempts) {
        await new Promise((r) => setTimeout(r, delayMs * i));
      }
    }
  }
  throw lastErr;
}

function listTarEntries(tgzPath) {
  const dir = dirname(tgzPath);
  const name = basename(tgzPath);
  const raw = execFileSync("tar", ["-tzf", name], {
    cwd: dir,
    encoding: "utf8",
    shell: process.platform === "win32",
  });
  return raw.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
}

function runCmd(cmd, args, { cwd = REPO_ROOT, env = withInheritedSystemProxy(process.env), inherit = true, shell = false, allowFail = false } = {}) {
  const res = spawnSync(cmd, args, {
    cwd,
    env,
    stdio: inherit ? "inherit" : "pipe",
    encoding: "utf8",
    shell,
    windowsHide: !inherit,
  });
  if (res.status !== 0 && !allowFail) {
    const detail = res.stderr ? `\n${String(res.stderr).trim()}` : "";
    throw new Error(`Command failed: ${cmd} ${args.join(" ")} (exit=${res.status})${detail}`);
  }
  return res;
}

function npmCmd(args, opts = {}) {
  return runCmd("npm", args, { ...opts, shell: process.platform === "win32" });
}

function rustEnv(baseEnv) {
  const env = withInheritedSystemProxy(baseEnv);
  if (process.platform !== "win32") return env;
  const cargoBin = join(homedir(), ".cargo", "bin");
  if (!existsSync(cargoBin)) return env;
  return { ...env, PATH: `${cargoBin};${env.PATH || env.Path || ""}` };
}

function ensureNpmAuth(registry) {
  const check = npmCmd(["whoami", `--registry=${registry}`], { inherit: false, allowFail: true });
  if (check.status === 0 && check.stdout?.trim()) {
    return check.stdout.trim();
  }
  npmCmd(["login", "--auth-type=web", `--registry=${registry}`], { inherit: true });
  const verify = npmCmd(["whoami", `--registry=${registry}`], { inherit: false });
  return String(verify.stdout || "").trim();
}

export async function runRelease(argv = process.argv.slice(2), root = REPO_ROOT) {
  const opts = parseArgs(argv);
  if (opts.help) {
    console.log("Usage: node scripts/release.mjs [--mode split|github|npm-only|pack] [--version x.y.z] [--dry-run] [--build-rust] [--skip-tests] [--allow-dirty]");
    return { ok: true, help: true };
  }

  const env = withInheritedSystemProxy(process.env);
  let versions = readRepoVersions(root);
  if (opts.version) {
    console.log(`==> [Version] Syncing workspace versions to ${opts.version}...`);
    versions = syncRepoVersions(opts.version, root);
  }

  const syncCheck = validateVersionSync(versions);
  if (!syncCheck.ok) {
    throw new Error(`Version mismatch across workspace packages/manifests; pass --version <x.y.z> to align.`);
  }
  const version = versions.root;
  console.log(`=== Magpie Deck Release [${opts.mode}] version=${version}${opts.dryRun ? " (DRY-RUN)" : ""} ===`);

  if (opts.mode !== "pack" && !opts.allowDirty && !opts.skipGit && !opts.dryRun) {
    const st = runCmd("git", ["status", "--porcelain"], { cwd: root, inherit: false, env });
    if (String(st.stdout || "").trim()) {
      throw new Error("Working tree has uncommitted changes; commit first or pass --allow-dirty / --dry-run");
    }
  }

  if (opts.buildRust && !opts.skipRust) {
    const rustDir = join(root, "apps", "desktop-rust");
    if (existsSync(rustDir)) {
      const rEnv = rustEnv(env);
      runCmd("cargo", ["test", "--release"], { cwd: rustDir, env: rEnv });
      runCmd("cargo", ["build", "--release"], { cwd: rustDir, env: rEnv });
    }
  }

  if (!opts.skipTests) {
    npmCmd(["test"], { cwd: root, env });
    npmCmd(["run", "check:honesty"], { cwd: root, env });
    npmCmd(["run", "check:compliance"], { cwd: root, env });
  }

  const distDir = join(root, "dist");
  const tarballs = [];

  if (opts.mode !== "github") {
    mkdirSync(distDir, { recursive: true });
    const daemonDir = join(root, "apps", "daemon");
    const packRes = npmCmd(["pack", "--json", "--pack-destination", distDir], { cwd: daemonDir, inherit: false, env });
    const info = JSON.parse(packRes.stdout || "[]")[0];
    if (!info?.filename) throw new Error("npm pack failed to emit @magpie-deck/daemon tarball");
    const tgzPath = join(distDir, info.filename);
    const tgzCheck = inspectLightweightDaemonTarball(listTarEntries(tgzPath), info.size);
    if (!tgzCheck.ok) {
      throw new Error(`Tarball contract violation: heavy=${tgzCheck.heavy.join(",") || "none"}, hasEntry=${tgzCheck.hasEntry}, sizeOk=${tgzCheck.sizeOk}`);
    }
    tarballs.push({ name: "@magpie-deck/daemon", path: tgzPath, size: info.size });

    if (opts.mode !== "pack") {
      if (opts.dryRun) {
        console.log(`[dry-run] Would authenticate npm web login & publish ${info.filename} to ${opts.registry}`);
      } else {
        ensureNpmAuth(opts.registry);
        const pubArgs = ["publish", tgzPath, "--access", "public", `--registry=${opts.registry}`];
        if (opts.otp) pubArgs.push(`--otp=${opts.otp}`);
        npmCmd(pubArgs, { cwd: root, inherit: true, env });
      }
    }
  }

  if ((opts.mode === "split" || opts.mode === "github") && !opts.skipGit) {
    const tag = `deck-v${version}`;
    if (opts.dryRun) {
      console.log(`[dry-run] Would push main & tag ${tag} -> triggers GitHub Actions release.yml (${GITHUB_REPO})`);
    } else {
      runCmd("git", ["push", "origin", "main"], { cwd: root, env });
      runCmd("git", ["tag", tag], { cwd: root, env });
      runCmd("git", ["push", "origin", tag], { cwd: root, env });
      if (opts.waitCi) {
        await runWithRetry(async () => {
          runCmd("gh", ["run", "list", "--workflow=release.yml", "--limit=1"], { cwd: root, env });
        });
      }
    }
  }

  if (opts.mode !== "pack" && !opts.keepDist && !opts.dryRun) {
    rmSync(distDir, { recursive: true, force: true });
  }

  console.log("=== Dual-track release flow complete ===");
  return { ok: true, mode: opts.mode, version, tarballs };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  runRelease().catch((err) => {
    console.error("Release error:", err?.message || err);
    process.exit(1);
  });
}
