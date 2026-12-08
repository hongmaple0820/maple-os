#!/usr/bin/env node
/**
 * @fileoverview CLI entrypoint (`magpie-deckd`) for Magpie Deck microkernel daemon.
 */

import path from "node:path";
import { fileURLToPath } from "node:url";
import { normalizeLocale, t } from "@magpie-deck/i18n";
import { DAEMON_VERSION, startDaemon } from "./server.mjs";

export function parseDaemonCliArgs(argv = process.argv.slice(2)) {
  const opts = {
    homeDir: undefined,
    host: "127.0.0.1",
    port: 0,
    locale: process.env.MAGPIE_DECK_LOCALE || "en",
    help: false,
    version: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--version" || arg === "-v") {
      opts.version = true;
    } else if (arg === "--home" && argv[i + 1]) {
      opts.homeDir = argv[++i];
    } else if (arg.startsWith("--home=")) {
      opts.homeDir = arg.slice("--home=".length);
    } else if (arg === "--host" && argv[i + 1]) {
      opts.host = argv[++i];
    } else if (arg.startsWith("--host=")) {
      opts.host = arg.slice("--host=".length);
    } else if (arg === "--port" && argv[i + 1]) {
      opts.port = Number(argv[++i]);
    } else if (arg.startsWith("--port=")) {
      opts.port = Number(arg.slice("--port=".length));
    } else if (arg === "--locale" && argv[i + 1]) {
      opts.locale = argv[++i];
    } else if (arg.startsWith("--locale=")) {
      opts.locale = arg.slice("--locale=".length);
    }
  }

  return opts;
}

export async function runDaemonCli(argv = process.argv.slice(2)) {
  const opts = parseDaemonCliArgs(argv);
  const locale = normalizeLocale(opts.locale);

  if (opts.version) {
    console.log(`magpie-deckd v${DAEMON_VERSION}`);
    return null;
  }

  if (opts.help) {
    console.log(
      [
        `magpie-deckd v${DAEMON_VERSION} — Magpie Deck (鹊枢) microkernel daemon`,
        "",
        "Usage: magpie-deckd [options]",
        "  --home <dir>     Override MAGPIE_DECK_HOME",
        "  --host <addr>    Bind address (default 127.0.0.1)",
        "  --port <num>     HTTP port (default 0 = auto)",
        "  --locale <en|zh> UI/diagnostic locale (default en)",
        "  --version        Print version",
        "  --help           Show this help message",
      ].join("\n"),
    );
    return null;
  }

  console.log(t(locale, "daemon.starting"));
  const daemon = await startDaemon({
    homeDir: opts.homeDir,
    host: opts.host,
    port: Number.isInteger(opts.port) && opts.port >= 0 ? opts.port : 0,
    locale,
  });

  console.log(t(locale, "daemon.ready", { host: daemon.host, port: daemon.port }));

  const shutdown = async () => {
    await daemon.stop();
    console.log(t(locale, "daemon.shutdownComplete"));
    process.exit(0);
  };

  process.once("SIGINT", shutdown);
  process.once("SIGTERM", shutdown);
  return daemon;
}

const isMain =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));

if (isMain) {
  runDaemonCli().catch((err) => {
    console.error(err?.message || err);
    process.exit(1);
  });
}
