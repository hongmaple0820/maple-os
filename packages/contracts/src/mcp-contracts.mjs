/**
 * @fileoverview 100% compatible MCP tool JSON schemas for all 10 magpie-hud tools
 * (Blueprint §9.5 & plugins/magpie-hud/lib/tools.mjs).
 */

import {
  CURRENCIES,
  HUD_MODES,
  HUD_POSITIONS,
  HUD_THEMES,
  MCP_TOOL_NAMES,
  QUOTA_POLARITIES,
  USAGE_PERIODS,
} from "./enums.mjs";

const NO_ARGS_SCHEMA = Object.freeze({
  type: "object",
  properties: {},
  additionalProperties: false,
});

/**
 * Contract definitions for all 10 magpie-hud MCP tools.
 * Parameter names, enums, numeric bounds, and required arrays match
 * plugins/magpie-hud/lib/tools.mjs & settings.mjs.
 */
export const MCP_TOOL_CONTRACTS = Object.freeze({
  list_sessions: Object.freeze({
    name: "list_sessions",
    readOnly: true,
    description:
      "List the AI coding agent sessions across supported agents with phase, source honesty metadata, reachable flag, and startFolders. Read-only.",
    args: NO_ARGS_SCHEMA,
  }),
  send_message: Object.freeze({
    name: "send_message",
    readOnly: false,
    description:
      "Send text to another agent session (an id from list_sessions) or reply to a received message via reply_to.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        to: Object.freeze({
          type: "string",
          description:
            "The recipient session's id from list_sessions; with reply_to it may be left out to answer the sender.",
        }),
        text: Object.freeze({
          type: "string",
          description: "What to send, whole.",
        }),
        reply_to: Object.freeze({
          type: "string",
          description: "The id of a message you received that this answers.",
        }),
      }),
      required: Object.freeze(["text"]),
      additionalProperties: false,
    }),
  }),
  start_session: Object.freeze({
    name: "start_session",
    readOnly: false,
    description:
      "Start a new session for Claude Code, Codex, OpenCode, MiMo Code, Gemini CLI, or Qwen Code with optional folder and first prompt.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        client: Object.freeze({
          type: "string",
          description:
            "Which client to start: claude, codex, opencode, mimocode, gemini, or qwen.",
        }),
        folder: Object.freeze({
          type: "string",
          description: "Project folder to open the session in (optional).",
        }),
        text: Object.freeze({
          type: "string",
          description: "The first prompt for the new session.",
        }),
        withoutFolder: Object.freeze({
          type: "boolean",
          description: "Start without a folder even when folder is given.",
        }),
      }),
      required: Object.freeze(["client"]),
      additionalProperties: false,
    }),
  }),
  get_message: Object.freeze({
    name: "get_message",
    readOnly: true,
    description:
      "Read where a message you sent stands and, once its recipient's turn ended, that turn's last answer. Read-only.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        id: Object.freeze({
          type: "string",
          description: "The message id send_message returned.",
        }),
      }),
      required: Object.freeze(["id"]),
      additionalProperties: false,
    }),
  }),
  list_quotas: Object.freeze({
    name: "list_quotas",
    readOnly: true,
    description:
      "Read usage quotas for both local coding agents and all configured magpie providers. Read-only.",
    args: NO_ARGS_SCHEMA,
  }),
  get_usage_summary: Object.freeze({
    name: "get_usage_summary",
    readOnly: true,
    description:
      "Summarize local AI usage, estimated spend, cache hit rate & savings, gateway TTFT/error health, top providers/models, and recommendations for a time window.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        period: Object.freeze({
          type: "string",
          enum: USAGE_PERIODS,
          description: "Time period to aggregate (default 24h).",
        }),
      }),
      additionalProperties: false,
    }),
  }),
  update_hud_settings: Object.freeze({
    name: "update_hud_settings",
    readOnly: false,
    description:
      "Read or update Magpie HUD desktop HUD & cockpit settings. Call with empty object to read current settings.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        enabled: Object.freeze({
          type: "boolean",
          description: "Enable or disable the desktop HUD window.",
        }),
        hudMode: Object.freeze({
          type: "string",
          enum: HUD_MODES,
          description: "HUD layout mode: bar, notch, orb, or dock.",
        }),
        position: Object.freeze({
          type: "string",
          enum: HUD_POSITIONS,
          description: "Screen anchor position.",
        }),
        theme: Object.freeze({
          type: "string",
          enum: HUD_THEMES,
          description: "Color theme.",
        }),
        opacity: Object.freeze({
          type: "number",
          minimum: 0.4,
          maximum: 1,
          description: "HUD glass background opacity (0.4 to 1).",
        }),
        notch: Object.freeze({
          type: "boolean",
          description: "Flush top notch style in bar mode.",
        }),
        alwaysOnTop: Object.freeze({
          type: "boolean",
          description: "Keep desktop HUD above other windows.",
        }),
        quotaPolarity: Object.freeze({
          type: "string",
          enum: QUOTA_POLARITIES,
          description: "Show remaining (default) or used percentage.",
        }),
        currency: Object.freeze({
          type: "string",
          enum: CURRENCIES,
          description: "Display currency: USD or CNY.",
        }),
        privacyMode: Object.freeze({
          type: "boolean",
          description: "Blur sensitive costs, accounts, and paths.",
        }),
        onlyActive: Object.freeze({
          type: "boolean",
          description: "Show only active/waiting sessions.",
        }),
        showAllProviders: Object.freeze({
          type: "boolean",
          description: "Show all providers in quota view.",
        }),
      }),
      additionalProperties: false,
    }),
  }),
  get_reset_radar: Object.freeze({
    name: "get_reset_radar",
    readOnly: true,
    description:
      "Read multi-source cross-verified AI quota reset announcements and vendor status across Antigravity, Codex, Claude, and Grok Bot. Read-only.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        provider: Object.freeze({
          type: "string",
          enum: Object.freeze(["all", "antigravity", "codex", "claude", "grok"]),
          description: "Filter by AI product provider (default all).",
        }),
        refresh: Object.freeze({
          type: "boolean",
          description: "Bypass cache and probe all reset sources fresh.",
        }),
      }),
      additionalProperties: false,
    }),
  }),
  get_ai_briefing: Object.freeze({
    name: "get_ai_briefing",
    readOnly: true,
    description:
      "Get curated AI news briefing from resilient sources (AIHOT, HN, HF Daily Papers). Read-only.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        section: Object.freeze({
          type: "string",
          enum: Object.freeze(["all", "hot", "daily", "hn", "hf"]),
          description: "Which briefing feed to focus on (default all).",
        }),
        query: Object.freeze({
          type: "string",
          description:
            "Optional case-insensitive keyword filter across titles and summaries.",
        }),
        refresh: Object.freeze({
          type: "boolean",
          description: "Bypass cache and fetch fresh intelligence feeds.",
        }),
      }),
      additionalProperties: false,
    }),
  }),
  get_free_token_deals: Object.freeze({
    name: "get_free_token_deals",
    readOnly: true,
    description:
      "Discover currently available free LLM compute and quota deals. Read-only.",
    args: Object.freeze({
      type: "object",
      properties: Object.freeze({
        refresh: Object.freeze({
          type: "boolean",
          description: "Bypass cache and re-scan OpenRouter and deal feeds.",
        }),
      }),
      additionalProperties: false,
    }),
  }),
});

/**
 * Validate an MCP tool invocation against MCP_TOOL_CONTRACTS.
 * @param {string} toolName
 * @param {Record<string, unknown>} [args]
 * @returns {{ ok: boolean, errors: string[], value?: { toolName: string, args: Record<string, unknown> } }}
 */
export function validateMcpToolCall(toolName, args = {}) {
  const errors = [];
  if (typeof toolName !== "string" || !MCP_TOOL_NAMES.includes(toolName)) {
    return {
      ok: false,
      errors: [`Unknown MCP tool: ${String(toolName)}`],
    };
  }

  const contract = MCP_TOOL_CONTRACTS[toolName];
  const schema = contract.args;
  const input = args === undefined || args === null ? {} : args;

  if (typeof input !== "object" || Array.isArray(input)) {
    return {
      ok: false,
      errors: [`MCP tool "${toolName}" arguments must be a plain object`],
    };
  }

  const required = schema.required ?? [];
  for (const key of required) {
    if (input[key] === undefined || input[key] === null || input[key] === "") {
      errors.push(`Missing required argument "${key}" for tool "${toolName}"`);
    }
  }

  const props = schema.properties ?? {};
  for (const [key, val] of Object.entries(input)) {
    if (val === undefined) continue;
    const propSchema = props[key];
    if (!propSchema) {
      if (schema.additionalProperties === false) {
        errors.push(`Unexpected argument "${key}" for tool "${toolName}"`);
      }
      continue;
    }

    if (propSchema.type === "string") {
      if (typeof val !== "string") {
        errors.push(`Argument "${key}" must be a string`);
        continue;
      }
    } else if (propSchema.type === "boolean") {
      if (typeof val !== "boolean") {
        errors.push(`Argument "${key}" must be a boolean`);
        continue;
      }
    } else if (propSchema.type === "number") {
      if (typeof val !== "number" || !Number.isFinite(val)) {
        errors.push(`Argument "${key}" must be a finite number`);
        continue;
      }
      if (propSchema.minimum !== undefined && val < propSchema.minimum) {
        errors.push(`Argument "${key}" must be >= ${propSchema.minimum}`);
      }
      if (propSchema.maximum !== undefined && val > propSchema.maximum) {
        errors.push(`Argument "${key}" must be <= ${propSchema.maximum}`);
      }
    }

    if (propSchema.enum && !propSchema.enum.includes(val)) {
      errors.push(
        `Argument "${key}" must be one of [${propSchema.enum.join(", ")}], got ${JSON.stringify(val)}`,
      );
    }
  }

  if (errors.length > 0) {
    return { ok: false, errors };
  }

  return {
    ok: true,
    errors: [],
    value: {
      toolName,
      args: { ...input },
    },
  };
}
