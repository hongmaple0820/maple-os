# MapleOS Plugin & PetPack SDK (`v3.0`)

**Bilingual Extension Guide · MapleOS v3.0 插件与桌宠资产包开发指南**

MapleOS (`v3.0.0-rc.1`) splits extensions into three least-privilege tiers defined in [`crates/magpie-contracts/src/plugin.rs`](../crates/magpie-contracts/src/plugin.rs), accompanied by the zero-dependency Node SDK [`@magpie-deck/plugin-sdk`](../packages/plugin-sdk/src/index.mjs):

| Tier | Runtime | Host Boundary | Typical Use |
|---|---|---|---|
| `builtin-crate` | Compiled Rust crate (`DeckPlugin`) | In-process trait & explicit capability manifest | Core scanners, mesh sync, truth arbiter, IM bus |
| `external-rpc` | Child process via `stdio-jsonrpc` | Stripped auth env (`MAGPIE_DAEMON_TOKEN` not forwarded), 3s RPC timeout, 64 KiB JSONL line limit, 16 MiB install cap | Community tools, local automations, sandboxed UI panels |
| `asset-pack` | Declarative JSON + media (`PetPack v1`) | Static asset serving + path traversal checks | Custom desktop companions (transparent `WebM` / `HEVC` / sprite / CSS rigs) |

---

## 1. `magpie-plugin.json` (`magpie-deck.plugin.v2`)

Reference example: [`examples/external-echo-plugin/magpie-plugin.json`](../examples/external-echo-plugin/magpie-plugin.json).

```json
{
  "schema": "magpie-deck.plugin.v2",
  "id": "community.sample-echo",
  "name": {
    "en": "Sample Echo Extension",
    "zh": "示例回显外部插件"
  },
  "version": "1.0.0",
  "tier": "external-rpc",
  "runtime": {
    "command": "node",
    "args": ["index.mjs"],
    "transport": "stdio-jsonrpc"
  },
  "activationEvents": ["onStartup"],
  "permissions": ["sessions:read", "ui:panel-slot"],
  "uiSlot": {
    "id": "sample-echo-panel",
    "title": {
      "en": "Echo Sandbox Panel",
      "zh": "回显沙箱面板"
    },
    "entry": "ui/panel.html",
    "sandbox": "allow-scripts"
  }
}
```

### Validated Fields / 字段约束

- `schema`: MUST be `"magpie-deck.plugin.v2"`.
- `id`: 1–96 ASCII characters matching `[A-Za-z0-9._-]`, no `..`.
- `name`: Bilingual `{ "en": "...", "zh": "..." }`.
- `tier`: `"builtin-crate" | "asset-pack" | "external-rpc"`.
- `runtime`: Required when `tier = "external-rpc"`; `transport` MUST be `"stdio-jsonrpc"`.
- `permissions`: Any subset of:
  - `"sessions:read"`
  - `"approvals:read"`
  - `"pet:stage-control"`
  - `"network:outbound"`
  - `"ui:panel-slot"`
- `uiSlot` (optional): `sandbox` MUST be `"allow-scripts"` (no `allow-same-origin`).

---

## 2. Out-of-Process `stdio-jsonrpc` Transport (`external-rpc`)

Reference implementation: [`examples/external-echo-plugin/index.mjs`](../examples/external-echo-plugin/index.mjs) hosted by [`crates/magpie-plugin-host/src/external_rpc.rs`](../crates/magpie-plugin-host/src/external_rpc.rs).

- **Wire format**: Newline-delimited JSON-RPC 2.0 (`\n`-terminated, max **64 KiB** per line).
- **Lifecycle**:
  1. Daemon spawns `runtime.command` with `runtime.args` inside the installed plugin directory (`~/.magpie-deck/plugins/<id>`).
  2. Host sends `initialize`; plugin replies `{ "jsonrpc": "2.0", "id": ..., "result": { ... } }` within **3 seconds**.
  3. On crash (`exited` / `stdout closed`), `PluginRegistry` marks the plugin `failed` without impacting the daemon. Users can restart via `POST /api/plugins/{id}/toggle`.
- **Token & env isolation**: Sensitive daemon bearer tokens (`MAGPIE_DAEMON_TOKEN`) are **not** inherited by child `external-rpc` processes.
- **Install bounds**: Copying skips `.git` and `node_modules` and rejects directories exceeding **16 MiB**.

### Daemon Plugin Endpoints (Bearer Auth Required)

- `GET /api/plugins` — List all registered builtin & external plugins with `state` (`registered` | `active` | `disabled` | `failed`) and `memoryBytesEstimate`.
- `POST /api/plugins/install` — Install an `external-rpc` plugin directory from local disk.
- `POST /api/plugins/{id}/toggle` — Enable (`true`) or disable (`false`) a plugin cleanly.
- `POST /api/plugins/{id}/rpc` — Forward `{ "method": "...", "params": ... }` to an active `external-rpc` plugin.

---

## 3. Sandboxed UI Slots (`uiSlot`)

Reference UI: [`examples/external-echo-plugin/ui/panel.html`](../examples/external-echo-plugin/ui/panel.html).

- Served at `GET /api/plugins/{id}/ui-slot` with strict HTTP headers:
  ```text
  Content-Type: text/html; charset=utf-8
  Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'
  ```
- Rendered inside `<iframe sandbox="allow-scripts">` (opaque null origin, `connect-src 'none'`, traversal paths rejected via canonical root check).
- Use `window.parent.postMessage(...)` for UI intents; the host panel mediates user-initiated interactions rather than exposing raw daemon credentials to untrusted markup.

---

## 4. `PetPack v1` Specification & Pet Stage HTTP API

Desktop pets in [`crates/magpie-pets`](../crates/magpie-pets/src/lib.rs) support multiple concurrent companions (up to **6** active stage pets, non-overlapping 1D repulsion spacing `92px`, bubble spacing `164px`, and autonomous paper-plane handoffs throttled by a 15-minute cooldown).

### `magpie-deck.petpack.v1` Manifest

```json
{
  "schema": "magpie-deck.petpack.v1",
  "id": "custom.neon-owl",
  "name": { "en": "Neon Owl", "zh": "霓虹枭" },
  "author": "Community Author",
  "license": "CC-BY-4.0",
  "renderer": "video-alpha",
  "videoAssets": {
    "webmAlpha": "assets/vp9-alpha",
    "movHevc": "assets/hevc-alpha"
  },
  "metrics": {
    "baseWidth": 96,
    "baseHeight": 96,
    "groundOffsetY": 0,
    "bubbleAnchorY": -84,
    "hitboxPolygon": [[12, 8], [84, 8], [84, 92], [12, 92]]
  },
  "vocab": {
    "idle": ["idle.webm"],
    "working": ["typing.webm"],
    "waiting": ["alert.webm"],
    "collaborate": ["wave.webm"],
    "happy": ["hop.webm"],
    "sleep": ["nap.webm"]
  }
}
```

- **Transparent video codecs**: `webmAlpha` (VP9 with alpha for WebView2 / Chromium / Android) and optional `movHevc` (HEVC with alpha for macOS WKWebView / iOS). Both `metrics.baseWidth` and `metrics.baseHeight` MUST be non-zero.
- **Pack management endpoints**:
  - `GET /api/pets/packs`
  - `POST /api/pets/packs/import`
  - `DELETE /api/pets/packs/{id}`
  - `GET /api/pets/packs/{id}/asset/{*path}`

### Local HTTP Pet Control API (Bearer Auth Required)

- `GET /api/pets/state` — Read current stage state (`focusShield`, active `pets[]` coordinates/moods/bubbles, `activePlanes[]`).
- `POST /api/pets/say` — `{ "petId"?: "...", "text": "...", "durationMs"?: 4000, "sourcePlugin"?: "..." }` (enforces `1500ms` per-pet speech rate limit).
- `POST /api/pets/emote` — `{ "petId"?: "...", "emote": "..." }` to trigger a stage animation reaction.
- `POST /api/pets/focus-shield` — Toggle Focus Shield (suppresses non-blocking chatter while keeping high-risk alerts visible).
