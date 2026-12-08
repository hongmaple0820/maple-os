/**
 * @fileoverview Cross-device idempotent Approval Gate with monotonic fence tokens,
 * static command risk classification, and wearable/IM high-risk circuit breakers.
 */

import {
  ASK_KINDS,
  CIRCUIT_BREAKER_SURFACES,
  DECISION_ACTIONS,
  DEFAULT_ASK_TTL_MS,
  RISK_LEVEL_RANK,
  validateUnifiedAsk,
} from "@magpie-deck/contracts";

const CRITICAL_RULES = [
  {
    code: "destructive-rm-rf",
    re: /(?:^|[\s;&|`("'])rm\s+(?:-[a-zA-Z]*r[a-zA-Z]*f|-[a-zA-Z]*f[a-zA-Z]*r|--recursive\s+--force|--force\s+--recursive)\b/i,
  },
  {
    code: "destructive-ps-remove-recurse",
    re: /\bremove-item\b[^\n]*(?:-recurse[^\n]*-force|-force[^\n]*-recurse)/i,
  },
  {
    code: "git-force-push",
    re: /\bgit\s+push\b[^\n]*(?:--force(?!-with-lease)|-f\b)/i,
  },
  {
    code: "sql-destructive-ddl",
    re: /\b(?:drop\s+(?:table|database|schema)|truncate\s+table)\b/i,
  },
  {
    code: "disk-format-mkfs",
    re: /\b(?:mkfs(?:\.[a-z0-9]+)?|wipefs|diskpart)\b/i,
  },
  {
    code: "raw-disk-dd",
    re: /\bdd\s+[^\n]*\bif=/i,
  },
  {
    code: "windows-format-drive",
    re: /\bformat\s+[a-z]:/i,
  },
  {
    code: "sensitive-secret-access",
    re: /(?:^|[\s"'`\\/.])(?:\.env(?:\.[a-z0-9_-]+)?|id_rsa|id_ed25519|secrets?\.(?:json|ya?ml|toml|txt)|[a-z0-9_-]+\.pem)\b/i,
  },
];

const HIGH_RULES = [
  {
    code: "git-reset-hard",
    re: /\bgit\s+reset\s+--hard\b/i,
  },
  {
    code: "git-clean-force",
    re: /\bgit\s+clean\s+-[a-zA-Z]*f/i,
  },
  {
    code: "chmod-world-writable",
    re: /\bchmod\s+(?:-R\s+)?777\b/i,
  },
  {
    code: "remote-pipe-shell",
    re: /\b(?:curl|wget)\b[^\n]*\|\s*(?:ba)?sh\b/i,
  },
  {
    code: "powershell-encoded-command",
    re: /\bpowershell(?:\.exe)?\b[^\n]*(?:-enc\b|-encodedcommand\b)/i,
  },
  {
    code: "system-service-or-registry-mutation",
    re: /\b(?:reg\s+(?:add|delete)|sc\s+(?:config|delete|stop)|systemctl\s+(?:disable|stop|mask))\b/i,
  },
  {
    code: "force-kill-process",
    re: /\b(?:kill\s+-9|taskkill\s+\/f)\b/i,
  },
];

const MEDIUM_RULES = [
  {
    code: "package-manager-mutation",
    re: /\b(?:npm|pnpm|yarn|bun)\s+(?:install|i|add|remove|uninstall|publish)\b/i,
  },
  {
    code: "git-state-mutation",
    re: /\bgit\s+(?:commit|checkout|switch|merge|rebase|cherry-pick|push|pull|tag)\b/i,
  },
  {
    code: "filesystem-mutation",
    re: /\b(?:mv|cp|rm|mkdir|rmdir|touch|chmod|chown|del|erase|ren|move|copy|set-content|out-file)\b/i,
  },
];

const LOW_READONLY_CMD_RE =
  /^\s*(?:ls|dir|pwd|cat|head|tail|echo|which|where|grep|rg|find|git\s+(?:status|diff|log|show|branch|remote)|npm\s+test|node\s+(?:--test|--check|-v|--version)|cargo\s+test)\b/i;

const READONLY_TOOLS = new Set([
  "read_file",
  "view_file",
  "list_dir",
  "list_directory",
  "grep_search",
  "search_files",
  "find_by_name",
  "list_sessions",
  "get_message",
  "list_quotas",
  "get_usage_summary",
]);

const WRITE_TOOLS = new Set([
  "write_file",
  "edit_file",
  "replace_file_content",
  "multi_replace_file_content",
  "write_to_file",
  "delete_file",
  "apply_edits",
]);

/**
 * Statically classify risk level and reasons for a tool invocation.
 * @param {string} toolName
 * @param {string | object} [rawArguments=""]
 * @returns {{ riskLevel: "low" | "medium" | "high" | "critical", riskReasons: string[] }}
 */
export function classifyCommandRisk(toolName, rawArguments = "") {
  const tool = String(toolName ?? "").trim();
  const argText = typeof rawArguments === "string"
    ? rawArguments
    : JSON.stringify(rawArguments ?? "");
  const combined = `${tool} ${argText}`.trim();

  let maxLevel = "low";
  const riskReasons = [];

  const bump = (level, reason) => {
    riskReasons.push(reason);
    if (RISK_LEVEL_RANK[level] > RISK_LEVEL_RANK[maxLevel]) {
      maxLevel = level;
    }
  };

  for (const rule of CRITICAL_RULES) {
    if (rule.re.test(combined)) {
      bump("critical", rule.code);
    }
  }
  for (const rule of HIGH_RULES) {
    if (rule.re.test(combined)) {
      bump("high", rule.code);
    }
  }
  for (const rule of MEDIUM_RULES) {
    if (rule.re.test(combined)) {
      bump("medium", rule.code);
    }
  }

  if (maxLevel === "low") {
    const toolLower = tool.toLowerCase();
    if (WRITE_TOOLS.has(toolLower)) {
      bump("medium", "file-write-tool");
    } else if (!READONLY_TOOLS.has(toolLower) && !LOW_READONLY_CMD_RE.test(argText)) {
      // Unknown shell/exec tool with non-readonly command defaults to medium
      if (/(?:bash|sh|exec|shell|command|terminal|pty)/i.test(toolLower) && argText.trim().length > 0) {
        bump("medium", "shell-command-execution");
      } else {
        riskReasons.push("readonly-or-safe-op");
      }
    } else {
      riskReasons.push("readonly-query");
    }
  }

  return {
    riskLevel: maxLevel,
    riskReasons,
  };
}

/**
 * ApprovalGate managing monotonic fence tokens, atomic SQLite decisions,
 * 10-minute default expiry, and wearable/IM high-risk circuit breakers.
 */
export class ApprovalGate {
  #storage;
  #defaultTimeoutMs;
  #lastFenceToken;

  /**
   * @param {{ storage: ReturnType<import("./storage.mjs").createStorage>, defaultTimeoutMs?: number }} options
   */
  constructor({ storage, defaultTimeoutMs = DEFAULT_ASK_TTL_MS }) {
    if (!storage || !storage.db || typeof storage.transaction !== "function") {
      throw new TypeError("ApprovalGate requires a valid storage instance");
    }
    this.#storage = storage;
    this.#defaultTimeoutMs = defaultTimeoutMs;
    const row = this.#storage.db
      .prepare("SELECT COALESCE(MAX(fence_token), 0) AS max_token FROM approval_asks")
      .get();
    this.#lastFenceToken = Number(row?.max_token ?? 0);
  }

  /**
   * Create a new approval/question/plan-review card with an atomically
   * incremented monotonic fenceToken.
   * @param {{
   *   askId: string,
   *   sessionId: string,
   *   environmentId: string,
   *   kind?: "approval" | "question" | "plan-review",
   *   toolName: string,
   *   summary: string,
   *   rawArguments?: string | object,
   *   now?: number,
   *   timeoutMs?: number,
   * }} input
   */
  createAsk(input) {
    const createdAt = typeof input.now === "number" ? input.now : Date.now();
    const timeoutMs = typeof input.timeoutMs === "number" ? input.timeoutMs : this.#defaultTimeoutMs;
    const expiresAt = createdAt + timeoutMs;
    const kind = input.kind ?? "approval";
    const rawArguments = typeof input.rawArguments === "string"
      ? input.rawArguments
      : JSON.stringify(input.rawArguments ?? {});

    if (!ASK_KINDS.includes(kind)) {
      throw new Error(`Invalid ask kind: ${String(kind)}`);
    }

    const { riskLevel, riskReasons } = classifyCommandRisk(input.toolName, rawArguments);

    return this.#storage.transaction((db) => {
      const row = db
        .prepare("SELECT COALESCE(MAX(fence_token), 0) AS max_token FROM approval_asks")
        .get();
      const fenceToken = Math.max(this.#lastFenceToken, Number(row?.max_token ?? 0)) + 1;
      this.#lastFenceToken = fenceToken;

      const ask = {
        askId: input.askId,
        sessionId: input.sessionId,
        environmentId: input.environmentId,
        kind,
        fenceToken,
        toolName: input.toolName,
        summary: input.summary,
        rawArguments,
        riskLevel,
        riskReasons,
        createdAt,
        expiresAt,
      };

      const check = validateUnifiedAsk(ask);
      if (!check.ok) {
        throw new Error(`Invalid UnifiedAsk: ${check.errors.join("; ")}`);
      }

      db.prepare(
        `INSERT INTO approval_asks (
          ask_id, session_id, environment_id, kind, fence_token, tool_name,
          summary, raw_args, risk_level, status, decision_json, created_at, expires_at, resolved_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', NULL, ?, ?, NULL)`,
      ).run(
        ask.askId,
        ask.sessionId,
        ask.environmentId,
        ask.kind,
        ask.fenceToken,
        ask.toolName,
        ask.summary,
        ask.rawArguments,
        ask.riskLevel,
        ask.createdAt,
        ask.expiresAt,
      );

      return {
        ...ask,
        status: "pending",
        decision: null,
        resolvedAt: null,
      };
    });
  }

  /**
   * Attempt an idempotent decision on a pending ask.
   * - Missing ask -> 404 ASK_NOT_FOUND
   * - Already resolved/expired/stale fenceToken -> 409 FENCE_CONFLICT
   * - High/Critical risk from wearable or IM surface when action !== "deny" -> 403 HIGH_RISK_CIRCUIT_BREAKER (does not consume ask)
   *
   * @param {{
   *   askId: string,
   *   fenceToken: number,
   *   action: "allow-once" | "allow-always" | "deny",
   *   bySurface: string,
   *   actorId?: string,
   *   now?: number,
   * }} params
   */
  decideAsk({ askId, fenceToken, action, bySurface, actorId = "user", now = Date.now() }) {
    if (!DECISION_ACTIONS.includes(action)) {
      return {
        ok: false,
        status: 400,
        code: "INVALID_ACTION",
        error: `action must be one of [${DECISION_ACTIONS.join(", ")}]`,
      };
    }

    return this.#storage.transaction((db) => {
      const existing = db
        .prepare("SELECT * FROM approval_asks WHERE ask_id = ?")
        .get(askId);

      if (!existing) {
        return {
          ok: false,
          status: 404,
          code: "ASK_NOT_FOUND",
          error: `Approval ask "${askId}" was not found`,
        };
      }

      // Check circuit breaker before consuming when pending ask matches fenceToken & is not expired
      const isActiveMatching =
        existing.status === "pending" &&
        Number(existing.fence_token) === fenceToken &&
        Number(existing.expires_at) > now;

      if (
        isActiveMatching &&
        (existing.risk_level === "high" || existing.risk_level === "critical") &&
        CIRCUIT_BREAKER_SURFACES.includes(bySurface) &&
        action !== "deny"
      ) {
        return {
          ok: false,
          status: 403,
          code: "HIGH_RISK_CIRCUIT_BREAKER",
          riskLevel: existing.risk_level,
          bySurface,
          error: `Surface "${bySurface}" cannot approve ${existing.risk_level} risk commands; use desktop/mobile or deny`,
        };
      }

      const decision = {
        action,
        bySurface,
        actorId,
      };

      const updateInfo = db
        .prepare(
          `UPDATE approval_asks
           SET status = 'resolved', decision_json = ?, resolved_at = ?
           WHERE ask_id = ? AND status = 'pending' AND fence_token = ? AND expires_at > ?`,
        )
        .run(JSON.stringify(decision), now, askId, fenceToken, now);

      if (Number(updateInfo.changes ?? 0) === 0) {
        if (existing.status === "pending" && Number(existing.expires_at) <= now) {
          db.prepare(
            "UPDATE approval_asks SET status = 'expired' WHERE ask_id = ? AND status = 'pending'",
          ).run(askId);
        }
        return {
          ok: false,
          status: 409,
          code: "FENCE_CONFLICT",
          currentStatus: existing.status === "pending" && Number(existing.expires_at) <= now
            ? "expired"
            : existing.status,
          error: `Fence conflict for ask "${askId}" (token=${String(fenceToken)}, status=${existing.status})`,
        };
      }

      return {
        ok: true,
        status: 200,
        askId,
        fenceToken,
        action,
        bySurface,
        actorId,
        resolvedAt: now,
      };
    });
  }

  /**
   * Mark all expired pending asks as `expired`.
   * @param {number} [now=Date.now()]
   * @returns {{ expiredCount: number }}
   */
  expireStaleAsks(now = Date.now()) {
    const info = this.#storage.transaction((db) =>
      db
        .prepare(
          "UPDATE approval_asks SET status = 'expired' WHERE status = 'pending' AND expires_at <= ?",
        )
        .run(now),
    );
    return { expiredCount: Number(info.changes ?? 0) };
  }

  #rowToAsk(row) {
    return {
      askId: row.ask_id,
      sessionId: row.session_id,
      environmentId: row.environment_id,
      kind: row.kind,
      fenceToken: Number(row.fence_token),
      toolName: row.tool_name,
      summary: row.summary,
      rawArguments: row.raw_args,
      riskLevel: row.risk_level,
      status: row.status,
      decision: row.decision_json ? JSON.parse(row.decision_json) : null,
      createdAt: Number(row.created_at),
      expiresAt: Number(row.expires_at),
      resolvedAt: row.resolved_at !== null && row.resolved_at !== undefined ? Number(row.resolved_at) : null,
    };
  }

  /**
   * List asks filtered optionally by status (`pending`, `resolved`, `expired`).
   * @param {{ status?: string }} [options]
   * @returns {object[]}
   */
  listAsks({ status } = {}) {
    const rows = status
      ? this.#storage.db
          .prepare("SELECT * FROM approval_asks WHERE status = ? ORDER BY created_at DESC")
          .all(status)
      : this.#storage.db
          .prepare("SELECT * FROM approval_asks ORDER BY created_at DESC")
          .all();
    return rows.map((r) => this.#rowToAsk(r));
  }

  /**
   * Get a single ask by ID.
   * @param {string} askId
   * @returns {object | null}
   */
  getAsk(askId) {
    const row = this.#storage.db
      .prepare("SELECT * FROM approval_asks WHERE ask_id = ?")
      .get(askId);
    return row ? this.#rowToAsk(row) : null;
  }
}

/**
 * Factory helper for creating an ApprovalGate instance.
 * @param {{ storage: ReturnType<import("./storage.mjs").createStorage>, defaultTimeoutMs?: number }} options
 */
export function createApprovalGate(options) {
  return new ApprovalGate(options);
}
