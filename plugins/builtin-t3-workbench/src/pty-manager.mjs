/**
 * @fileoverview Isolated interactive PTY / terminal session manager with a fixed 2 MiB
 * byte RingBuffer and monotonic cursor reads (`sinceOffset`) for lossless reconnects.
 */

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";

export const DEFAULT_PTY_BUFFER_BYTES = 2 * 1024 * 1024; // 2 MiB

/**
 * Fixed-capacity circular byte buffer with monotonic `totalBytesWritten` offset tracking.
 */
export class ByteRingBuffer {
  #buf;
  #capacity;
  #totalWritten = 0;

  constructor(capacityBytes = DEFAULT_PTY_BUFFER_BYTES) {
    const cap = Math.floor(Number(capacityBytes));
    if (!Number.isFinite(cap) || cap <= 0) {
      throw new RangeError("ByteRingBuffer capacityBytes must be > 0");
    }
    this.#capacity = cap;
    this.#buf = Buffer.allocUnsafe(cap);
  }

  get capacity() {
    return this.#capacity;
  }

  get totalBytesWritten() {
    return this.#totalWritten;
  }

  get earliestAvailableOffset() {
    return Math.max(0, this.#totalWritten - this.#capacity);
  }

  write(chunk) {
    const data = Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk ?? ""), "utf8");
    if (data.length === 0) return this.#totalWritten;

    if (data.length >= this.#capacity) {
      // Only the tail `capacity` bytes survive in the ring
      const tail = data.subarray(data.length - this.#capacity);
      tail.copy(this.#buf, 0, 0, this.#capacity);
      this.#totalWritten += data.length;
      return this.#totalWritten;
    }

    const startPos = this.#totalWritten % this.#capacity;
    const firstLen = Math.min(data.length, this.#capacity - startPos);
    data.copy(this.#buf, startPos, 0, firstLen);
    if (firstLen < data.length) {
      data.copy(this.#buf, 0, firstLen, data.length);
    }
    this.#totalWritten += data.length;
    return this.#totalWritten;
  }

  readSince(sinceOffset = 0) {
    const requested = Math.max(0, Math.floor(Number(sinceOffset) || 0));
    const earliest = this.earliestAvailableOffset;
    const droppedBytes = requested < earliest ? earliest - requested : 0;
    const effectiveStart = Math.max(requested, earliest);

    if (effectiveStart >= this.#totalWritten) {
      return {
        data: "",
        nextOffset: this.#totalWritten,
        droppedBytes,
      };
    }

    const len = this.#totalWritten - effectiveStart;
    const out = Buffer.allocUnsafe(len);
    const ringPos = effectiveStart % this.#capacity;
    const firstLen = Math.min(len, this.#capacity - ringPos);
    this.#buf.copy(out, 0, ringPos, ringPos + firstLen);
    if (firstLen < len) {
      this.#buf.copy(out, firstLen, 0, len - firstLen);
    }

    return {
      data: out.toString("utf8"),
      nextOffset: this.#totalWritten,
      droppedBytes,
    };
  }
}

function defaultShell() {
  if (process.platform === "win32") {
    return { command: "powershell.exe", args: ["-NoLogo", "-NoProfile"] };
  }
  return { command: "/bin/sh", args: [] };
}

/**
 * Manage isolated terminal child processes with bounded 2 MiB output buffers.
 */
export class PtyManager {
  #sessions = new Map();
  #bufferBytes;

  constructor({ bufferBytes = DEFAULT_PTY_BUFFER_BYTES } = {}) {
    this.#bufferBytes = bufferBytes;
  }

  spawn({ cwd = process.cwd(), cols = 120, rows = 32, command, args } = {}) {
    const id = `pty_${randomUUID().slice(0, 12)}`;
    const shellSpec = command
      ? { command, args: Array.isArray(args) ? args : [] }
      : defaultShell();

    const ring = new ByteRingBuffer(this.#bufferBytes);
    const child = spawn(shellSpec.command, shellSpec.args, {
      cwd,
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true,
      env: {
        ...process.env,
        TERM: process.env.TERM || "xterm-256color",
        COLUMNS: String(cols),
        LINES: String(rows),
      },
    });

    const record = {
      id,
      cwd,
      cols,
      rows,
      pid: child.pid ?? null,
      command: shellSpec.command,
      child,
      ring,
      alive: true,
      exitCode: null,
      createdAt: Date.now(),
    };

    const onData = (chunk) => {
      ring.write(chunk);
    };
    child.stdout?.on("data", onData);
    child.stderr?.on("data", onData);
    child.on("exit", (code) => {
      record.alive = false;
      record.exitCode = code ?? 0;
    });
    child.on("error", (err) => {
      ring.write(`\n[pty error] ${err.message}\n`);
      record.alive = false;
    });

    this.#sessions.set(id, record);
    return {
      id,
      pid: record.pid,
      cwd: record.cwd,
      cols: record.cols,
      rows: record.rows,
      alive: record.alive,
    };
  }

  write(ptyId, input) {
    const rec = this.#sessions.get(ptyId);
    if (!rec) {
      const err = new Error(`PTY session not found: ${ptyId}`);
      err.code = "PTY_NOT_FOUND";
      throw err;
    }
    if (!rec.alive || !rec.child.stdin || rec.child.stdin.destroyed) {
      return { ok: false, alive: false };
    }
    rec.child.stdin.write(String(input ?? ""));
    return { ok: true, alive: true };
  }

  interrupt(ptyId) {
    return this.write(ptyId, "\x03");
  }

  resize(ptyId, cols, rows) {
    const rec = this.#sessions.get(ptyId);
    if (!rec) {
      const err = new Error(`PTY session not found: ${ptyId}`);
      err.code = "PTY_NOT_FOUND";
      throw err;
    }
    rec.cols = Math.max(20, Math.floor(Number(cols) || rec.cols));
    rec.rows = Math.max(5, Math.floor(Number(rows) || rec.rows));
    return { ok: true, id: ptyId, cols: rec.cols, rows: rec.rows };
  }

  read(ptyId, sinceOffset = 0) {
    const rec = this.#sessions.get(ptyId);
    if (!rec) {
      const err = new Error(`PTY session not found: ${ptyId}`);
      err.code = "PTY_NOT_FOUND";
      throw err;
    }
    const chunk = rec.ring.readSince(sinceOffset);
    return {
      id: ptyId,
      alive: rec.alive,
      exitCode: rec.exitCode,
      ...chunk,
    };
  }

  list() {
    return [...this.#sessions.values()].map((r) => ({
      id: r.id,
      pid: r.pid,
      cwd: r.cwd,
      cols: r.cols,
      rows: r.rows,
      alive: r.alive,
      exitCode: r.exitCode,
      totalBytesWritten: r.ring.totalBytesWritten,
    }));
  }

  async close(ptyId) {
    const rec = this.#sessions.get(ptyId);
    if (!rec) return { ok: false, removed: false };
    if (rec.alive && !rec.child.killed) {
      try {
        rec.child.stdin?.end();
      } catch {
        /* ignore */
      }
      try {
        rec.child.kill("SIGTERM");
      } catch {
        /* ignore */
      }
      await new Promise((resolve) => {
        if (!rec.alive) return resolve();
        const timer = setTimeout(() => {
          try {
            rec.child.kill("SIGKILL");
          } catch {
            /* ignore */
          }
          resolve();
        }, 500);
        timer.unref();
        rec.child.once("exit", () => {
          clearTimeout(timer);
          resolve();
        });
      });
    }
    this.#sessions.delete(ptyId);
    return { ok: true, removed: true };
  }

  async closeAll() {
    const ids = [...this.#sessions.keys()];
    await Promise.all(ids.map((id) => this.close(id)));
  }
}
