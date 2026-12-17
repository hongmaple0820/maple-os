/**
 * Static Compliance Gate for Magpie Deck (maple-strike 8 standards + AGPL-3.0 clean-room).
 * Usage: node scripts/check-compliance.mjs
 */
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, dirname, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const errors = [];

function check(cond, msg) {
  if (!cond) errors.push(msg);
}

function readText(relPath) {
  const full = join(root, relPath);
  if (!existsSync(full)) {
    errors.push(`Missing required file: ${relPath}`);
    return "";
  }
  return readFileSync(full, "utf8");
}

// 1. Root files & Community License v1.0
const rootPkgText = readText("package.json");
if (rootPkgText) {
  const pkg = JSON.parse(rootPkgText);
  check(pkg.license === "SEE LICENSE IN LICENSE", 'Root package.json must set "license": "SEE LICENSE IN LICENSE"');
}

const licenseText = readText("LICENSE");
check(licenseText.includes("PolyForm Noncommercial License 1.0.0"), "LICENSE must contain PolyForm Noncommercial License 1.0.0");
check(licenseText.includes("Copyright (c) 2026 鸿枫 (hongmaple)"), "LICENSE must contain exact copyright line: Copyright (c) 2026 鸿枫 (hongmaple)");
check(licenseText.includes("https://github.com/hongmaple0820/magpie-deck"), "LICENSE must contain upstream repo URL");

const noticesText = readText("THIRD-PARTY-NOTICES.md");
check(noticesText.includes("Coopanion") && noticesText.includes("wechat-download-api"), "THIRD-PARTY-NOTICES.md must document AGPL-3.0 clean-room isolation");

// 2. Rust crates license-file & JS workspace apps license + built-in LICENSE
const cratesDir = join(root, "crates");
if (existsSync(cratesDir)) {
  for (const entry of readdirSync(cratesDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const relDir = `crates/${entry.name}`;
    const cargoPath = join(root, relDir, "Cargo.toml");
    if (!existsSync(cargoPath)) continue;
    const cargoText = readFileSync(cargoPath, "utf8");
    const hasLicenseFile =
      /license-file\.workspace\s*=\s*true/.test(cargoText) ||
      /license-file\s*=\s*"\.\.\/\.\.\/LICENSE"/.test(cargoText);
    check(hasLicenseFile, `${relDir}/Cargo.toml must declare license-file pointing to root LICENSE`);
  }
}

for (const parent of ["packages", "apps", "plugins"]) {
  const parentDir = join(root, parent);
  if (!existsSync(parentDir)) continue;
  for (const entry of readdirSync(parentDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const relDir = `${parent}/${entry.name}`;
    const pkgPath = join(root, relDir, "package.json");
    if (!existsSync(pkgPath)) continue;
    const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
    check(pkg.license === "SEE LICENSE IN LICENSE", `${relDir}/package.json must set "license": "SEE LICENSE IN LICENSE"`);
    check(existsSync(join(root, relDir, "LICENSE")), `${relDir}/LICENSE is missing`);
  }
}

// 3. Three READMEs & NO root README.zh-CN.md
check(!existsSync(join(root, "README.zh-CN.md")), "Root README.zh-CN.md MUST NOT exist (root README.md is Simplified Chinese default)");
const readmeTargets = ["README.md", ".github/README.md", ".github/README.zh-CN.md"];
const requiredContacts = [
  "鸿枫",
  "hongmaple",
  "https://scale-os.hongmaple.top/",
  "2496155694@qq.com",
  "mapleCx330",
  "2496155694",
  "628043364",
  "https://github.com/hongmaple0820/magpie-deck",
  "枫琳agent社群",
  "https://t.zsxq.com/6T5Eq",
  "zsxq.jpg",
  "wxPay.jpg",
  "zfb.jpg",
];
for (const rel of readmeTargets) {
  const text = readText(rel);
  if (!text) continue;
  for (const token of requiredContacts) {
    check(text.includes(token), `${rel} is missing required contact/community token: ${token}`);
  }
}

// 4. Required QR assets (including wechat-public.jpg)
for (const asset of [
  "docs/assets/zsxq.jpg",
  "docs/assets/wxPay.jpg",
  "docs/assets/zfb.jpg",
  "docs/assets/wechat-public.jpg",
]) {
  const full = join(root, asset);
  check(existsSync(full) && statSync(full).size > 0, `Missing or empty required asset: ${asset}`);
}

// 5. Community / PR / Issue / CI / Pages files
readText("CONTRIBUTING.md");
readText("CONTRIBUTING.zh-CN.md");
const prTemplate = readText(".github/PULL_REQUEST_TEMPLATE.md");
check(
  prTemplate.includes("Coopanion") && prTemplate.includes("wechat-download-api"),
  ".github/PULL_REQUEST_TEMPLATE.md must include AGPL-3.0 clean-room checklist for Coopanion & wechat-download-api"
);
readText(".github/ISSUE_TEMPLATE/bug_report.md");
readText(".github/ISSUE_TEMPLATE/feature_request.md");
readText(".github/workflows/ci.yml");
readText(".github/workflows/pages.yml");

// 6. Static docs website checks
readText("docs/.nojekyll");
const html = readText("docs/index.html");
readText("docs/site.css");
readText("docs/site.js");
if (html) {
  check(!/loading\s*=\s*["']lazy["']/i.test(html), 'docs/index.html must NOT use loading="lazy"');
  check(html.includes("枫琳agent社群"), "docs/index.html must contain Knowledge Planet name 枫琳agent社群");
  check(html.includes("https://t.zsxq.com/6T5Eq"), "docs/index.html must contain Knowledge Planet URL");
  check(
    html.includes("raw.githubusercontent.com/hongmaple0820/magpie-deck/main/docs/assets/"),
    "docs/index.html must include raw.githubusercontent.com fallback for QR assets"
  );
  for (const token of requiredContacts) {
    check(html.includes(token), `docs/index.html is missing required token: ${token}`);
  }
}

// 7. Zero typo hits (黄枫 / huangmaple) across repo text files & AGPL-3.0 clean-room code scan
const SKIP_DIRS = new Set([
  ".git",
  "node_modules",
  "dist",
  "build",
  "coverage",
  "target",
  "gen",
  ".gradle",
  ".dart_tool",
  ".kotlin",
  ".cxx",
  "Pods",
  "DerivedData",
]);
const BINARY_EXT_RE =
  /\.(jpg|jpeg|png|webp|gif|ico|woff2?|ttf|otf|exe|dll|so|dylib|a|o|obj|lib|pdb|sqlite|db|apk|aab|jar|dex|class|dill|zip|tar|gz|7z|msi|dmg|deb|AppImage|bin|onnx|wav|mp3|ogg|webm|mov|mp4|pdf)$/i;
const MAX_SCAN_FILE_BYTES = 10 * 1024 * 1024;
function walk(dir) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (SKIP_DIRS.has(entry.name)) continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else out.push(full);
  }
  return out;
}

for (const file of walk(root)) {
  const rel = relative(root, file).replace(/\\/g, "/");
  if (BINARY_EXT_RE.test(rel)) continue;
  if (rel === "scripts/check-compliance.mjs") continue;
  if (statSync(file).size > MAX_SCAN_FILE_BYTES) continue;
  const content = readFileSync(file, "utf8");
  if (content.includes("黄枫") || /huangmaple/i.test(content)) {
    errors.push(`Typo hit ("黄枫" / "huangmaple") found in ${rel}`);
  }

  // 8. AGPL-3.0 clean-room scan in source code under crates/, packages/, apps/, plugins/, scripts/
  if (/^(crates|packages|apps|plugins|scripts)\//.test(rel)) {
    if (/\b(Coopanion|wechat-download-api|cortico)\b/i.test(content)) {
      errors.push(`Potential AGPL-3.0 reference/import found in code file ${rel}`);
    }
  }
}

if (errors.length > 0) {
  console.error(`Compliance check failed with ${errors.length} issue(s):`);
  for (const err of errors) console.error(`  - ${err}`);
  process.exit(1);
}

console.log("Compliance check passed: all 8 maple-strike standards & AGPL-3.0 clean-room verified.");
