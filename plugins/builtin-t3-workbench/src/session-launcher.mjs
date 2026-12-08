/**
 * @fileoverview Zero-provider-interference session launcher for managed CLI coding agents.
 * Strictly reuses the user's existing local CLI login and settings; never injects API keys,
 * never modifies `~/.claude/settings.json` or any provider configuration.
 */

import { spawn } from "node:child_process";
import { existsSync } from "node:fs";

export const ALLOWED_MANAGED_CLIENTS = Object.freeze({
  claude: { bin: "claude", resumeFlag: "--resume" },
  codex: { bin: "codex", resumeFlag: "resume" },
  opencode: { bin: "opencode", resumeFlag: "--session" },
  gemini: { bin: "gemini", resumeFlag: "--resume" },
  qwen: { bin: "qwen", resumeFlag: "--resume" },
  dsh: { bin: "dsh", resumeFlag: "--session" },
});

const PROVIDER_ENV_KEYS_FORBIDDEN_TO_INJECT = Object.freeze([
  "ANTHROPIC_API_KEY",
  "OPENAI_API_KEY",
  "DEEPSEEK_API_KEY",
  "GEMINI_API_KEY",
  "OPENROUTER_API_KEY",
  "MAGPIE_PROVIDER_OVERRIDE",
]);

function defaultRunner(bin, args, { cwd, envOverrides = {} }) {
  for (const forbidden of PROVIDER_ENV_KEYS_FORBIDDEN_TO_INJECT) {
    if (Object.hasOwn(envOverrides, forbidden)) {
      throw new Error(`Double-zero violation: forbidden to inject ${forbidden}`);
    }
  }
  const child = spawn(bin, args, {
    cwd,
    stdio: "ignore",
    detached: true,
    windowsHide: true,
    env: { ...process.env, ...envOverrides },
  });
  child.unref();
  return { pid: child.pid ?? null, started: true };
}

/**
 * Launch a managed session using the client's existing local CLI environment.
 */
export function launchManagedSession({
  client,
  projectPath,
  worktreePath,
  prompt,
  runner = defaultRunner,
} = {}) {
  const spec = ALLOWED_MANAGED_CLIENTS[client];
  if (!spec) {
    return { ok: false, code: "UNSUPPORTED_CLIENT", error: `Unsupported managed client: ${String(client)}` };
  }
  const cwd = worktreePath || projectPath;
  if (typeof cwd !== "string" || !existsSync(cwd)) {
    return { ok: false, code: "INVALID_WORKSPACE", error: `Workspace path does not exist: ${String(cwd)}` };
  }

  const args = [];
  if (typeof prompt === "string" && prompt.trim().length > 0) {
    args.push("-p", prompt.trim());
  }

  const res = runner(spec.bin, args, {
    cwd,
    envOverrides: {}, // Double-zero: never inject provider keys or model overrides
    touchesProviderConfig: false,
  });

  return {
    ok: true,
    client,
    bin: spec.bin,
    args,
    cwd,
    originMode: "managed-deck",
    touchesProviderConfig: false,
    ...res,
  };
}

export function resumeManagedSession({
  client,
  sessionId,
  projectPath,
  runner = defaultRunner,
} = {}) {
  const spec = ALLOWED_MANAGED_CLIENTS[client];
  if (!spec) {
    return { ok: false, code: "UNSUPPORTED_CLIENT", error: `Unsupported client: ${String(client)}` };
  }
  if (typeof sessionId !== "string" || sessionId.trim().length === 0) {
    return { ok: false, code: "INVALID_SESSION_ID", error: "sessionId is required" };
  }
  const args = [spec.resumeFlag, sessionId.trim()];
  const res = runner(spec.bin, args, {
    cwd: projectPath && existsSync(projectPath) ? projectPath : process.cwd(),
    envOverrides: {},
    touchesProviderConfig: false,
  });
  return {
    ok: true,
    client,
    bin: spec.bin,
    args,
    resumedSessionId: sessionId.trim(),
    touchesProviderConfig: false,
    ...res,
  };
}

export function interruptManagedSession({ pid, killer = (p) => process.kill(p, "SIGINT") } = {}) {
  if (!Number.isInteger(pid) || pid <= 0) {
    return { ok: false, code: "INVALID_PID", error: "Valid positive PID is required" };
  }
  killer(pid);
  return { ok: true, pid, signal: "SIGINT" };
}
