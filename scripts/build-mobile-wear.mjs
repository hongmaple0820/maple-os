/**
 * @fileoverview Cross-platform native Mobile & Wearable build orchestrator for Magpie Deck.
 * Usage: node scripts/build-mobile-wear.mjs [--target all|android|harmony|vela|ios]
 */

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { withInheritedSystemProxy } from "./release.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(HERE, "..");

function runBatOrExe(exePath, args, { cwd, env }) {
  if (process.platform === "win32" && /\.(bat|cmd)$/i.test(exePath)) {
    return spawnSync(`"${exePath}" ${args.join(" ")}`, {
      cwd,
      env,
      stdio: "inherit",
      shell: true,
    });
  }
  return spawnSync(exePath, args, { cwd, env, stdio: "inherit" });
}

function findGradleBat() {
  const wrapperDist = join(homedir(), ".gradle", "wrapper", "dists", "gradle-8.7-bin");
  if (!existsSync(wrapperDist)) return null;
  for (const ent of readdirSync(wrapperDist, { withFileTypes: true })) {
    if (!ent.isDirectory()) continue;
    const candidate = join(wrapperDist, ent.name, "gradle-8.7", "bin", process.platform === "win32" ? "gradle.bat" : "gradle");
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

function androidProxyArgs(env) {
  const proxy = env.HTTPS_PROXY || env.HTTP_PROXY || "";
  const m = /^https?:\/\/([^:/]+):(\d+)/i.exec(proxy);
  if (!m) return [];
  return [
    `-Dhttp.proxyHost=${m[1]}`,
    `-Dhttp.proxyPort=${m[2]}`,
    `-Dhttps.proxyHost=${m[1]}`,
    `-Dhttps.proxyPort=${m[2]}`,
  ];
}

export function buildVelaTarget(root = REPO_ROOT) {
  console.log("\n==> [Vela] Building Xiaomi Vela QuickApp .rpk...");
  const script = join(root, "apps", "wear-vela", "scripts", "build-rpk.mjs");
  const res = spawnSync(process.execPath, [script], { cwd: root, stdio: "inherit" });
  if (res.status !== 0) throw new Error("Xiaomi Vela .rpk build failed");
  return { ok: true, target: "vela" };
}

function findFirstExisting(paths) {
  for (const p of paths) {
    if (p && existsSync(p)) return p;
  }
  return null;
}

export function buildAndroidTarget(root = REPO_ROOT) {
  console.log("\n==> [Android] Building APK & running JVM unit tests...");
  const env = withInheritedSystemProxy(process.env);
  const jbrHome = findFirstExisting([
    process.env.ANDROID_JAVA_HOME,
    "E:\\Program Files\\Android\\Android Studio\\jbr",
    "C:\\Program Files\\Android\\Android Studio\\jbr",
    process.env.JAVA_HOME,
  ]);
  const sdkDir = findFirstExisting([
    process.env.ANDROID_HOME,
    process.env.ANDROID_SDK_ROOT,
    join(homedir(), "AppData", "Local", "Android", "Sdk"),
  ]);
  const gradleBin = findFirstExisting([findGradleBat(), "gradle"]);
  if (!gradleBin) throw new Error("Gradle 8.7 binary not found in ~/.gradle/wrapper/dists or PATH");

  const nextEnv = {
    ...env,
    ...(jbrHome ? { JAVA_HOME: jbrHome } : {}),
    ...(sdkDir ? { ANDROID_HOME: sdkDir, ANDROID_SDK_ROOT: sdkDir } : {}),
  };

  const androidDir = join(root, "apps", "mobile", "android");
  const args = ["assembleDebug", "testDebugUnitTest", "--no-daemon", ...androidProxyArgs(nextEnv)];
  const res = runBatOrExe(gradleBin, args, { cwd: androidDir, env: nextEnv });
  if (res.status !== 0) throw new Error(`Android Gradle build failed (exit=${res.status})`);
  return { ok: true, target: "android", apk: join(androidDir, "app", "build", "outputs", "apk", "debug", "app-debug.apk") };
}

export function buildHarmonyTarget(root = REPO_ROOT) {
  console.log("\n==> [HarmonyOS] Building Stage Model HAP via DevEco hvigorw...");
  const hvigorw = findFirstExisting([
    process.env.HVIGORW_BIN,
    "E:\\Program Files\\Huawei\\DevEco Studio\\tools\\hvigor\\bin\\hvigorw.bat",
    "C:\\Program Files\\Huawei\\DevEco Studio\\tools\\hvigor\\bin\\hvigorw.bat",
  ]);
  const sdkHome = findFirstExisting([
    process.env.DEVECO_SDK_HOME,
    "E:\\Program Files\\Huawei\\DevEco Studio\\sdk",
    "C:\\Program Files\\Huawei\\DevEco Studio\\sdk",
  ]);
  const devEcoNode = findFirstExisting([
    "E:\\Program Files\\Huawei\\DevEco Studio\\tools\\node",
    "C:\\Program Files\\Huawei\\DevEco Studio\\tools\\node",
  ]);

  if (!hvigorw || !sdkHome) {
    console.log("- DevEco Studio hvigorw/SDK not detected on this host; skipping local HAP build.");
    return { ok: true, target: "harmony", skipped: true };
  }

  const nextEnv = {
    ...withInheritedSystemProxy(process.env),
    DEVECO_SDK_HOME: sdkHome,
    ...(devEcoNode ? { PATH: `${devEcoNode};${process.env.PATH || ""}` } : {}),
  };

  const harmonyDir = join(root, "apps", "wear-harmony");
  const res = runBatOrExe(hvigorw, ["assembleHap", "--no-daemon"], { cwd: harmonyDir, env: nextEnv });
  if (res.status !== 0) throw new Error(`HarmonyOS hvigorw assembleHap failed (exit=${res.status})`);
  return { ok: true, target: "harmony" };
}

export function buildIosWatchTarget(root = REPO_ROOT) {
  console.log("\n==> [iOS / watchOS] Checking SwiftPM & XcodeGen...");
  if (process.platform !== "darwin") {
    console.log("- Apple Swift/Xcode builds require macOS (handled automatically in .github/workflows/mobile-wear.yml).");
    return { ok: true, target: "ios", skipped: true };
  }
  const watchDir = join(root, "apps", "wear-watchos");
  const res = spawnSync("swift", ["test"], { cwd: watchDir, stdio: "inherit" });
  if (res.status !== 0) throw new Error("SwiftPM MagpieWatchCoreTests failed");
  return { ok: true, target: "ios" };
}

function main() {
  const args = process.argv.slice(2);
  let target = "all";
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === "--target" && args[i + 1]) target = args[++i];
    else if (args[i].startsWith("--target=")) target = args[i].slice(9);
  }
  const results = [];
  if (target === "all" || target === "vela") results.push(buildVelaTarget());
  if (target === "all" || target === "android") results.push(buildAndroidTarget());
  if (target === "all" || target === "harmony") results.push(buildHarmonyTarget());
  if (target === "all" || target === "ios") results.push(buildIosWatchTarget());
  console.log("\nMobile & Wearable build summary:", JSON.stringify(results));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main();
  } catch (err) {
    console.error(err?.message || err);
    process.exit(1);
  }
}
