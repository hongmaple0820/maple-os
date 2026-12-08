/**
 * @fileoverview Declarative catalog of 29 Coding Agent clients with PerOs discovery roots,
 * state source classification, and verification flags (zero provider/credential access).
 */

function defClient(id, label, stateSource, verified, roots) {
  return Object.freeze({
    id,
    label,
    stateSource, // "events" | "tap" | "registry" | "transcript" | "mtime"
    verified: Boolean(verified),
    perOs: Object.freeze({
      win32: Object.freeze([...roots.win32]),
      darwin: Object.freeze([...roots.darwin]),
      linux: Object.freeze([...roots.linux]),
    }),
  });
}

export const AGENT_CLIENT_CATALOG = Object.freeze([
  defClient("claude-code", "Claude Code", "transcript", true, { win32: ["~/.claude/projects"], darwin: ["~/.claude/projects"], linux: ["~/.claude/projects"] }),
  defClient("codex", "OpenAI Codex CLI", "events", true, { win32: ["~/.codex/sessions"], darwin: ["~/.codex/sessions"], linux: ["~/.codex/sessions"] }),
  defClient("opencode", "OpenCode", "events", true, { win32: ["~/AppData/Local/opencode/sessions"], darwin: ["~/.local/share/opencode/sessions"], linux: ["~/.local/share/opencode/sessions"] }),
  defClient("magpie", "Magpie CLI / Bridge", "events", true, { win32: ["~/.magpie-deck/sessions"], darwin: ["~/.magpie-deck/sessions"], linux: ["~/.magpie-deck/sessions"] }),
  defClient("gemini-cli", "Gemini CLI", "events", true, { win32: ["~/.gemini/tmp"], darwin: ["~/.gemini/tmp"], linux: ["~/.gemini/tmp"] }),
  defClient("cursor", "Cursor Agent", "registry", true, { win32: ["~/AppData/Roaming/Cursor/User/workspaceStorage"], darwin: ["~/Library/Application Support/Cursor/User/workspaceStorage"], linux: ["~/.config/Cursor/User/workspaceStorage"] }),
  defClient("windsurf", "Windsurf Cascade", "registry", false, { win32: ["~/.codeium/windsurf"], darwin: ["~/.codeium/windsurf"], linux: ["~/.codeium/windsurf"] }),
  defClient("cline", "Cline VS Code", "transcript", true, { win32: ["~/AppData/Roaming/Code/User/globalStorage/saoudrizwan.claude-dev"], darwin: ["~/Library/Application Support/Code/User/globalStorage/saoudrizwan.claude-dev"], linux: ["~/.config/Code/User/globalStorage/saoudrizwan.claude-dev"] }),
  defClient("roo-code", "Roo Code", "transcript", true, { win32: ["~/AppData/Roaming/Code/User/globalStorage/rooveterinaryinc.roo-cline"], darwin: ["~/Library/Application Support/Code/User/globalStorage/rooveterinaryinc.roo-cline"], linux: ["~/.config/Code/User/globalStorage/rooveterinaryinc.roo-cline"] }),
  defClient("continue", "Continue Dev", "transcript", false, { win32: ["~/.continue/sessions"], darwin: ["~/.continue/sessions"], linux: ["~/.continue/sessions"] }),
  defClient("aider", "Aider", "mtime", false, { win32: ["~/.aider"], darwin: ["~/.aider"], linux: ["~/.aider"] }),
  defClient("kiro", "Kiro", "events", false, { win32: ["~/AppData/Roaming/Kiro/sessions"], darwin: ["~/Library/Application Support/Kiro/sessions"], linux: ["~/.config/Kiro/sessions"] }),
  defClient("qoder", "Qoder", "mtime", false, { win32: ["~/.qoder/sessions"], darwin: ["~/.qoder/sessions"], linux: ["~/.qoder/sessions"] }),
  defClient("trae", "Trae AI", "mtime", false, { win32: ["~/AppData/Roaming/Trae/sessions"], darwin: ["~/Library/Application Support/Trae/sessions"], linux: ["~/.config/Trae/sessions"] }),
  defClient("antigravity", "Antigravity Agent", "events", true, { win32: ["~/.gemini/antigravity/brain"], darwin: ["~/.gemini/antigravity/brain"], linux: ["~/.gemini/antigravity/brain"] }),
  defClient("copilot-cli", "GitHub Copilot CLI", "mtime", false, { win32: ["~/.copilot/logs"], darwin: ["~/.copilot/logs"], linux: ["~/.copilot/logs"] }),
  defClient("goose", "Goose CLI", "transcript", true, { win32: ["~/.config/goose/sessions"], darwin: ["~/.config/goose/sessions"], linux: ["~/.local/share/goose/sessions"] }),
  defClient("amp", "Sourcegraph Amp", "transcript", false, { win32: ["~/.local/share/amp"], darwin: ["~/.local/share/amp"], linux: ["~/.local/share/amp"] }),
  defClient("augment", "Augment Code", "mtime", false, { win32: ["~/.augment/sessions"], darwin: ["~/.augment/sessions"], linux: ["~/.augment/sessions"] }),
  defClient("junie", "JetBrains Junie", "mtime", false, { win32: ["~/.junie/sessions"], darwin: ["~/.junie/sessions"], linux: ["~/.junie/sessions"] }),
  defClient("devin-cli", "Devin CLI", "mtime", false, { win32: ["~/.devin/sessions"], darwin: ["~/.devin/sessions"], linux: ["~/.devin/sessions"] }),
  defClient("zed-ai", "Zed AI", "transcript", false, { win32: ["~/AppData/Local/Zed/conversations"], darwin: ["~/Library/Application Support/Zed/conversations"], linux: ["~/.local/share/zed/conversations"] }),
  defClient("factory-droid", "Factory Droid", "mtime", false, { win32: ["~/.factory/sessions"], darwin: ["~/.factory/sessions"], linux: ["~/.factory/sessions"] }),
  defClient("plandex", "Plandex", "mtime", false, { win32: ["~/.plandex-home"], darwin: ["~/.plandex-home"], linux: ["~/.plandex-home"] }),
  defClient("mentat", "Mentat", "mtime", false, { win32: ["~/.mentat"], darwin: ["~/.mentat"], linux: ["~/.mentat"] }),
  defClient("sweep", "Sweep AI", "mtime", false, { win32: ["~/.sweep"], darwin: ["~/.sweep"], linux: ["~/.sweep"] }),
  defClient("openhands", "OpenHands", "transcript", false, { win32: ["~/.openhands/sessions"], darwin: ["~/.openhands/sessions"], linux: ["~/.openhands/sessions"] }),
  defClient("amazon-q-cli", "Amazon Q Developer CLI", "mtime", false, { win32: ["~/.aws/amazonq"], darwin: ["~/.aws/amazonq"], linux: ["~/.aws/amazonq"] }),
  defClient("warp-ai", "Warp AI", "mtime", false, { win32: ["~/AppData/Local/warp"], darwin: ["~/.warp/ai"], linux: ["~/.local/state/warp-terminal"] }),
]);

export function getClientDescriptor(clientId) {
  return AGENT_CLIENT_CATALOG.find((c) => c.id === clientId) ?? null;
}
