import { createInterface } from "node:readline";

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });

rl.on("line", (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let req;
  try {
    req = JSON.parse(trimmed);
  } catch {
    return;
  }

  const id = req.id ?? null;
  const method = String(req.method || "");
  const params = req.params ?? {};

  const reply = (result) => {
    process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", id, result })}\n`);
  };

  if (method === "initialize") {
    reply({
      ok: true,
      plugin: "community.sample-echo",
      hasDaemonTokenEnv: Boolean(process.env.MAGPIE_DAEMON_TOKEN),
    });
  } else if (method === "ping") {
    reply({ pong: true, pid: process.pid });
  } else if (method === "echo") {
    reply({ echoed: params, pid: process.pid });
  } else if (method === "crash") {
    process.stderr.write("Intentional test crash\n");
    process.exit(42);
  } else {
    process.stdout.write(
      `${JSON.stringify({ jsonrpc: "2.0", id, error: { code: -32601, message: `Method not found: ${method}` } })}\n`
    );
  }
});
