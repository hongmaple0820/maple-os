/**
 * Syncs compiled `android-companion-core-release.aar` and `wearable-core.jar`
 * into `apps/mobile-uniappx/uni_modules/maple-companion-native/utssdk/app-android/libs/`.
 *
 * Only `maple-companion-native` carries the AAR/JAR so Android Gradle does not hit
 * duplicate-class merge errors when `maple-wearable-bridge` is co-installed.
 *
 * Usage: node scripts/sync-android-companion-aar.mjs
 */
import { copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const targetLibsDir = join(
  root,
  "apps",
  "mobile-uniappx",
  "uni_modules",
  "maple-companion-native",
  "utssdk",
  "app-android",
  "libs"
);

const aarCandidates = [
  join(root, "apps", "mobile-flutter", "build", "android-companion-core", "outputs", "aar", "android-companion-core-release.aar"),
  join(root, "packages", "android-companion-core", "build", "outputs", "aar", "android-companion-core-release.aar"),
];
const jarCandidates = [
  join(root, "apps", "mobile-flutter", "build", "wearable-core", "libs", "wearable-core.jar"),
  join(root, "apps", "mobile-flutter", "android", "wearable-core", "build", "libs", "wearable-core.jar"),
];

const aarSrc = aarCandidates.find((p) => existsSync(p));
const jarSrc = jarCandidates.find((p) => existsSync(p));

if (!aarSrc) {
  console.error(
    "Missing android-companion-core-release.aar. Build it first with:\n" +
      "  cd apps/mobile-flutter/android && ./gradlew :android-companion-core:assembleRelease :wearable-core:jar"
  );
  process.exit(1);
}
if (!jarSrc) {
  console.error("Missing wearable-core.jar. Build `:wearable-core:jar` first.");
  process.exit(1);
}

mkdirSync(targetLibsDir, { recursive: true });
const aarDst = join(targetLibsDir, "android-companion-core-release.aar");
const jarDst = join(targetLibsDir, "wearable-core.jar");
copyFileSync(aarSrc, aarDst);
copyFileSync(jarSrc, jarDst);

console.log(
  `Synced Android shared libraries to ${targetLibsDir}:\n` +
    `  - android-companion-core-release.aar (${statSync(aarDst).size} bytes)\n` +
    `  - wearable-core.jar (${statSync(jarDst).size} bytes)`
);
