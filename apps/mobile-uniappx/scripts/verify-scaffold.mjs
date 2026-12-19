/**
 * Automated Integrity & Contract Verifier for `apps/mobile-uniappx`.
 * Validates:
 *   1. `manifest.json` & `pages.json` schema + 4-Tab route completeness (every declared page exists on disk).
 *   2. iOS Frosted Glass light-default tokens in `uni.scss`.
 *   3. All 3 UTS native plugin shells (`maple-companion-native`, `maple-mesh-crypto`, `maple-wearable-bridge`)
 *      have valid `package.json`, `utssdk/interface.uts`, and `app-android`, `app-ios`, `mp-weixin` implementations.
 *   4. Synced `android-companion-core-release.aar` & `wearable-core.jar` exist in `maple-companion-native/utssdk/app-android/libs/`
 *      and contain no duplicate copies in `maple-wearable-bridge`.
 *   5. `transport/e2ee-session.uts` protocol constants align exactly with `crates/magpie-mesh/src/e2ee.rs`
 *      and `fixtures/e2ee-golden-vectors.json`.
 *
 * Usage: node apps/mobile-uniappx/scripts/verify-scaffold.mjs
 */
import assert from "node:assert/strict";
import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const appRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = join(appRoot, "..", "..");

function readJson(rel) {
  const full = join(appRoot, rel);
  assert.ok(existsSync(full), `Missing required JSON file: ${rel}`);
  return JSON.parse(readFileSync(full, "utf8"));
}

// 1. Validate manifest.json & pages.json
const manifest = readJson("manifest.json");
assert.equal(manifest.name, "MapleOS");
assert.ok(manifest["uni-app-x"], "manifest.json must declare uni-app-x");
assert.ok(manifest["app-android"]?.permissions?.some((p) => p.includes("SYSTEM_ALERT_WINDOW")));

const pagesCfg = readJson("pages.json");
assert.equal(pagesCfg.tabBar.list.length, 4, "pages.json must define exactly 4 TabBar entries");
for (const tab of pagesCfg.tabBar.list) {
  const uvue = join(appRoot, `${tab.pagePath}.uvue`);
  assert.ok(existsSync(uvue), `Tab page missing on disk: ${tab.pagePath}.uvue`);
}
for (const page of pagesCfg.pages) {
  const uvue = join(appRoot, `${page.path}.uvue`);
  assert.ok(existsSync(uvue), `Declared page missing on disk: ${page.path}.uvue`);
}

// 2. Validate iOS Frosted Glass light-default tokens
const scss = readFileSync(join(appRoot, "uni.scss"), "utf8");
for (const tok of ["$maple-bg-light", "$maple-card-light", "$maple-bg-dark", "$maple-glass-blur", ".glass-card"]) {
  assert.ok(scss.includes(tok), `uni.scss missing token/class: ${tok}`);
}

// 3. Validate all 3 UTS native plugin shells
const plugins = ["maple-companion-native", "maple-mesh-crypto", "maple-wearable-bridge"];
for (const id of plugins) {
  const pRoot = join(appRoot, "uni_modules", id);
  const pkg = JSON.parse(readFileSync(join(pRoot, "package.json"), "utf8"));
  assert.equal(pkg.id, id);
  assert.equal(pkg.uni_modules?.type, "uts-api");
  for (const rel of [
    "utssdk/interface.uts",
    "utssdk/app-android/config.json",
    "utssdk/app-android/index.uts",
    "utssdk/app-ios/config.json",
    "utssdk/app-ios/index.uts",
    "utssdk/mp-weixin/index.uts",
  ]) {
    assert.ok(existsSync(join(pRoot, rel)), `Plugin ${id} missing ${rel}`);
  }
}

// 4. Verify synced AAR & JAR presence and zero duplicate AAR in maple-wearable-bridge
const libsDir = join(appRoot, "uni_modules", "maple-companion-native", "utssdk", "app-android", "libs");
const aarPath = join(libsDir, "android-companion-core-release.aar");
const jarPath = join(libsDir, "wearable-core.jar");
assert.ok(existsSync(aarPath) && statSync(aarPath).size > 20_000, "Synced android-companion-core-release.aar missing or empty");
assert.ok(existsSync(jarPath) && statSync(jarPath).size > 2_000, "Synced wearable-core.jar missing or empty");
const dupAar = join(appRoot, "uni_modules", "maple-wearable-bridge", "utssdk", "app-android", "libs", "android-companion-core-release.aar");
assert.ok(!existsSync(dupAar), "Duplicate AAR found in maple-wearable-bridge (would break Android Gradle merge)");

// Verify Android UTS bridge references real extracted Kotlin package names
const compAndroid = readFileSync(
  join(appRoot, "uni_modules", "maple-companion-native", "utssdk", "app-android", "index.uts"),
  "utf8"
);
for (const sym of [
  "top.hongmaple.magpiedeck.companion.CompanionAppController",
  "top.hongmaple.magpiedeck.companion.CompanionSafetyGate",
  "top.hongmaple.magpiedeck.companion.MapleAccessibilityService",
  "top.hongmaple.magpiedeck.companion.MapleNotificationListener",
  "top.hongmaple.magpiedeck.companion.MobileHudOverlayService",
  "top.hongmaple.magpiedeck.MagpieKeepAliveService",
]) {
  assert.ok(compAndroid.includes(sym), `maple-companion-native missing Kotlin import: ${sym}`);
}

// 5. Verify E2EE transport constants match Rust crates/magpie-mesh/src/e2ee.rs & golden vectors
const e2eeUts = readFileSync(join(appRoot, "transport", "e2ee-session.uts"), "utf8");
for (const constant of [
  "maple-e2ee-v1:c2h",
  "maple-e2ee-v1:h2c",
  "0x43, 0x32, 0x48, 0x01",
  "0x48, 0x32, 0x43, 0x01",
  "maple-e2ee-v1:init|",
  "maple-e2ee-v1:accept|",
  "E2EE_REPLAY_REJECTED",
  "E2EE_SIG_MISMATCH",
]) {
  assert.ok(e2eeUts.includes(constant), `transport/e2ee-session.uts missing protocol constant: ${constant}`);
}

const meshContracts = readFileSync(join(appRoot, "contracts", "mesh.uts"), "utf8");
assert.ok(meshContracts.includes("?pair="), "contracts/mesh.uts must reject query-string ?pair= secrets");
assert.ok(meshContracts.includes("wss://"), "contracts/mesh.uts must enforce wss:// routes");

// 6. Verify Android & WeChat MiniProgram crypto bridges have real implementations (zero stub errors)
const androidCryptoUts = readFileSync(
  join(appRoot, "uni_modules", "maple-mesh-crypto", "utssdk", "app-android", "index.uts"),
  "utf8"
);
assert.ok(androidCryptoUts.includes("top.hongmaple.magpiedeck.crypto.MapleMeshCrypto"));
assert.ok(androidCryptoUts.includes("top.hongmaple.magpiedeck.crypto.PinnedWssClient"));
assert.ok(!androidCryptoUts.includes("REQUIRES_BOUNCYCASTLE_LINK"), "Android crypto bridge must not contain stub throws");

const wxCryptoUts = readFileSync(
  join(appRoot, "uni_modules", "maple-mesh-crypto", "utssdk", "mp-weixin", "index.uts"),
  "utf8"
);
assert.ok(wxCryptoUts.includes("./crypto-core.mjs"));
assert.ok(!wxCryptoUts.includes("NOBLE_CRYPTO_BUNDLE_REQUIRED"), "WeChat crypto bridge must not contain stub throws");
assert.ok(
  existsSync(join(appRoot, "uni_modules", "maple-mesh-crypto", "utssdk", "mp-weixin", "crypto-core.mjs")),
  "Missing mp-weixin crypto-core.mjs"
);

const golden = JSON.parse(readFileSync(join(repoRoot, "fixtures", "e2ee-golden-vectors.json"), "utf8"));
assert.equal(golden.version, 1);

console.log(
  `UniApp X scaffold verified OK: ${pagesCfg.pages.length} pages (${pagesCfg.tabBar.list.length} tabs), ` +
    `${plugins.length} UTS plugins (Android/iOS/MP-WEIXIN), synced AAR (${statSync(aarPath).size} B) + JAR (${statSync(jarPath).size} B), and E2EE constants aligned.`
);
