import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, it } from "node:test";
import { validateDaemonLock } from "@magpie-deck/contracts";
import {
  DaemonAlreadyRunningError,
  acquireDaemonLock,
  isPidAlive,
  readDaemonLock,
  readDaemonToken,
  releaseDaemonLock,
  resolveDeckHome,
  sha256Hex,
} from "../src/lock.mjs";

const tempDirs = [];

function makeTempHome() {
  const dir = mkdtempSync(path.join(os.tmpdir(), "magpie-deck-lock-test-"));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    rmSync(dir, { recursive: true, force: true });
  }
});

describe("daemon lock lifecycle", () => {
  it("resolveDeckHome respects override -> MAGPIE_DECK_HOME -> ~/.magpie-deck", () => {
    const prev = process.env.MAGPIE_DECK_HOME;
    try {
      process.env.MAGPIE_DECK_HOME = "/tmp/env-deck-home";
      assert.equal(resolveDeckHome("/tmp/override-deck"), path.resolve("/tmp/override-deck"));
      assert.equal(resolveDeckHome(), path.resolve("/tmp/env-deck-home"));
      delete process.env.MAGPIE_DECK_HOME;
      assert.equal(resolveDeckHome(), path.join(os.homedir(), ".magpie-deck"));
    } finally {
      if (prev === undefined) delete process.env.MAGPIE_DECK_HOME;
      else process.env.MAGPIE_DECK_HOME = prev;
    }
  });

  it("isPidAlive detects current process and dead/invalid PIDs", () => {
    assert.equal(isPidAlive(process.pid), true);
    assert.equal(isPidAlive(999_999_99), false);
    assert.equal(isPidAlive(0), false);
    assert.equal(isPidAlive(-5), false);
    assert.equal(isPidAlive("1234"), false);
  });

  it("acquireDaemonLock writes valid daemon.lock & daemon.token atomically", () => {
    const homeDir = makeTempHome();
    const res = acquireDaemonLock({
      homeDir,
      lockData: {
        environmentId: "env_0123456789abcdef",
        httpPort: 45123,
        wsPort: 45124,
      },
    });

    assert.equal(existsSync(res.lockPath), true);
    assert.equal(existsSync(res.tokenPath), true);

    const files = readdirSync(homeDir);
    assert.equal(files.some((f) => f.includes(".tmp-")), false, "no leftover tmp files");

    const diskLock = readDaemonLock(homeDir);
    assert.ok(diskLock);
    assert.equal(validateDaemonLock(diskLock).ok, true);
    assert.equal(diskLock.pid, process.pid);
    assert.equal(diskLock.httpPort, 45123);
    assert.equal(diskLock.tokenHash, `sha256:${sha256Hex(res.token)}`);
    assert.equal(readDaemonToken(homeDir), res.token);

    assert.equal(releaseDaemonLock(homeDir, process.pid), true);
    assert.equal(existsSync(res.lockPath), false);
  });

  it("rejects dual start when existing daemon.lock belongs to a live PID", () => {
    const homeDir = makeTempHome();
    acquireDaemonLock({
      homeDir,
      lockData: {
        pid: process.pid,
        environmentId: "env_0123456789abcdef",
        httpPort: 40001,
      },
    });

    assert.throws(
      () =>
        acquireDaemonLock({
          homeDir,
          lockData: {
            pid: process.pid,
            environmentId: "env_0123456789abcdef",
            httpPort: 40002,
          },
        }),
      (err) => err instanceof DaemonAlreadyRunningError && err.code === "DAEMON_ALREADY_RUNNING",
    );
  });

  it("recovers stale lock from dead PID and corrupt JSON", () => {
    const homeDir = makeTempHome();
    const lockPath = path.join(homeDir, "daemon.lock");

    // 1. Dead PID stale lock
    writeFileSync(
      lockPath,
      JSON.stringify({
        version: 1,
        pid: 999_999_99,
        environmentId: "env_deadbeef00112233",
        hostName: "stale-host",
        httpPort: 49999,
        wsPort: 0,
        ipcPipe: "/tmp/stale.sock",
        tokenHash: `sha256:${sha256Hex("old-token")}`,
        capabilities: ["truth-v2"],
        startedAt: Date.now() - 60_000,
      }),
      "utf8",
    );

    const recovered = acquireDaemonLock({
      homeDir,
      lockData: {
        environmentId: "env_0123456789abcdef",
        httpPort: 41001,
      },
    });
    assert.equal(recovered.staleCleaned, true);
    assert.equal(readDaemonLock(homeDir)?.httpPort, 41001);

    // 2. Corrupt JSON lock
    writeFileSync(lockPath, "{corrupt-json", "utf8");
    const recoveredCorrupt = acquireDaemonLock({
      homeDir,
      lockData: {
        environmentId: "env_0123456789abcdef",
        httpPort: 41002,
      },
    });
    assert.equal(recoveredCorrupt.staleCleaned, true);
    assert.equal(readDaemonLock(homeDir)?.httpPort, 41002);
  });

  it("releaseDaemonLock refuses to delete lock owned by another PID", () => {
    const homeDir = makeTempHome();
    acquireDaemonLock({
      homeDir,
      lockData: {
        pid: process.pid,
        environmentId: "env_0123456789abcdef",
        httpPort: 42001,
      },
    });

    assert.equal(releaseDaemonLock(homeDir, process.pid + 123), false);
    assert.ok(readDaemonLock(homeDir));
    assert.equal(releaseDaemonLock(homeDir, process.pid), true);
    assert.equal(readDaemonLock(homeDir), null);
  });
});
