import React, { useCallback, useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import type {
  CheckpointItem,
  DiffFileItem,
  LaunchedCliProcessItem,
  TreeEntryItem,
  WorkbenchStatusPayload,
  WorktreeItem,
} from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";

interface WorkbenchPanelProps {
  client: DeckClient | null;
  defaultRepo: string;
  lang?: Lang;
  onNotice: (msg: string) => void;
}

export const WorkbenchPanel: React.FC<WorkbenchPanelProps> = ({
  client,
  defaultRepo,
  lang = "zh",
  onNotice,
}) => {
  const zh = lang === "zh";
  const [wbStatus, setWbStatus] = useState<WorkbenchStatusPayload | null>(null);
  const [repoInput, setRepoInput] = useState(defaultRepo);
  const [tree, setTree] = useState<TreeEntryItem[]>([]);
  const [diffs, setDiffs] = useState<DiffFileItem[]>([]);
  const [worktrees, setWorktrees] = useState<WorktreeItem[]>([]);
  const [checkpoints, setCheckpoints] = useState<CheckpointItem[]>([]);
  const [wtSlug, setWtSlug] = useState("feat-agent");
  const [cpMsg, setCpMsg] = useState("turn snapshot");
  const [cliClient, setCliClient] = useState("claude");
  const [cliPrompt, setCliPrompt] = useState("");
  const [cliResumeId, setCliResumeId] = useState("");
  const [launchedProcs, setLaunchedProcs] = useState<LaunchedCliProcessItem[]>([]);
  const [activePtyId, setActivePtyId] = useState<string | null>(null);

  const termRef = useRef<HTMLDivElement | null>(null);
  const byteOffsetsRef = useRef<Record<string, number>>({});

  useEffect(() => {
    if (!repoInput && defaultRepo) {
      setRepoInput(defaultRepo);
    }
  }, [defaultRepo, repoInput]);

  const loadStatus = useCallback(async () => {
    if (!client) return;
    try {
      const st = await client.getWorkbenchStatus();
      setWbStatus(st);
      if (st.ptys.length > 0 && !activePtyId) {
        setActivePtyId(st.ptys[0].id);
      }
    } catch {
      // Ignore transient status failures
    }
  }, [client, activePtyId]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  const loadRepoArtifacts = useCallback(
    async (repoPath = repoInput) => {
      if (!client || !repoPath.trim()) return;
      try {
        const [tRes, dRes, wRes, cRes] = await Promise.all([
          client.getWorkbenchTree(repoPath),
          client.getWorkbenchDiff(repoPath),
          client.listWorktrees(repoPath),
          client.listCheckpoints(repoPath),
        ]);
        setTree(tRes.entries);
        setDiffs(dRes.files);
        setWorktrees(wRes.worktrees);
        setCheckpoints(cRes.checkpoints);
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      }
    },
    [client, repoInput, onNotice]
  );

  // Connect live xterm.js terminal to portable-pty WebSocket when a PTY is spawned
  useEffect(() => {
    if (!client || !activePtyId || !termRef.current) return;
    const term = new Terminal({
      cursorBlink: true,
      fontSize: 12,
      theme: {
        background: "#111318",
        foreground: "#f4f4f7",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(termRef.current);
    fit.fit();

    const startOffset = byteOffsetsRef.current[activePtyId] ?? 0;
    const ws = new WebSocket(client.ptyWsUrl(activePtyId, startOffset));
    ws.binaryType = "arraybuffer";
    ws.onmessage = (ev) => {
      if (ev.data instanceof ArrayBuffer) {
        byteOffsetsRef.current[activePtyId] =
          (byteOffsetsRef.current[activePtyId] ?? 0) + ev.data.byteLength;
        term.write(new Uint8Array(ev.data));
      } else if (typeof ev.data === "string") {
        byteOffsetsRef.current[activePtyId] =
          (byteOffsetsRef.current[activePtyId] ?? 0) + ev.data.length;
        term.write(ev.data);
      }
    };
    const dispData = term.onData((data) => {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(data);
      }
    });
    const dispResize = term.onResize(({ cols, rows }) => {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "resize", cols, rows }));
      }
      void client.resizePty(activePtyId, cols, rows).catch(() => {});
    });
    const observer = new ResizeObserver(() => {
      try {
        fit.fit();
      } catch {
        // ignore resize jitter
      }
    });
    observer.observe(termRef.current);

    return () => {
      observer.disconnect();
      dispData.dispose();
      dispResize.dispose();
      ws.close();
      term.dispose();
    };
  }, [client, activePtyId]);

  const active = Boolean(wbStatus?.active);

  return (
    <div className="card" style={{ marginTop: 12 }}>
      <div className="card-head">
        <h2 className="card-title">T3 Lazy Workbench (PTY / Worktree / Hidden Ref Checkpoints)</h2>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <span className="md-pill tabular">
            {active
              ? `Active · ${((wbStatus?.memoryBytes ?? 0) / 1_000_000).toFixed(1)} MB`
              : "Idle · 0.0 MB"}
          </span>
          <button
            type="button"
            className={`md-btn sm ${active ? "danger" : "primary"}`}
            onClick={async () => {
              if (!client) return;
              try {
                await client.activateWorkbench(!active);
                if (active) {
                  setActivePtyId(null);
                  setTree([]);
                  setDiffs([]);
                  setWorktrees([]);
                  setCheckpoints([]);
                }
                await loadStatus();
              } catch (err) {
                onNotice(err instanceof Error ? err.message : String(err));
              }
            }}
          >
            {active ? "Deactivate" : "Activate Workbench"}
          </button>
        </div>
      </div>

      {!active ? (
        <div className="empty-box">
          T3 工作台按需懒加载：未激活时内存占用为 0 MB，开启后可用文件树、行级 Diff、Git Worktree、隐藏 Ref 检查点回滚与 portable-pty 交互终端。
        </div>
      ) : (
        <>
          <div className="reply-row" style={{ marginBottom: 10 }}>
            <input
              className="md-input"
              placeholder="Git repository root path…"
              value={repoInput}
              onChange={(e) => setRepoInput(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm primary"
              style={{ whiteSpace: "nowrap", flexShrink: 0 }}
              onClick={() => void loadRepoArtifacts()}
            >
              Inspect Repo
            </button>
          </div>

          <div className="two-col">
            <div>
              <div className="card-head">
                <h3 className="card-title">File Tree &amp; Line Diff</h3>
                <span className="md-pill tabular">{diffs.length} changed</span>
              </div>
              <div className="quota-grid" style={{ maxHeight: 140, overflowY: "auto", marginBottom: 8 }}>
                {tree.slice(0, 40).map((f) => (
                  <div key={f.path} className="switch-row mono" style={{ fontSize: 11 }}>
                    <span>{f.isDir ? `📁 ${f.path}` : f.path}</span>
                    {!f.isDir && <span className="muted tabular">{f.size} B</span>}
                  </div>
                ))}
              </div>
              <div className="quota-grid" style={{ maxHeight: 180, overflowY: "auto" }}>
                {diffs.map((df) => (
                  <div key={df.path} className="session-card">
                    <div className="session-top">
                      <span className="mono" style={{ fontSize: 11 }}>{df.path}</span>
                      <span className="md-pill tabular">
                        +{df.additions} / -{df.deletions} ({df.status})
                      </span>
                    </div>
                    <pre className="ask-pre" style={{ maxHeight: 100, overflowY: "auto" }}>
                      {df.lines.slice(0, 24).map((l) => l.text).join("\n")}
                    </pre>
                  </div>
                ))}
              </div>
            </div>

            <div>
              <div className="card-head">
                <h3 className="card-title">Worktrees &amp; Hidden Ref Checkpoints</h3>
              </div>
              <div className="reply-row">
                <input
                  className="md-input"
                  value={wtSlug}
                  onChange={(e) => setWtSlug(e.target.value)}
                  placeholder="worktree slug…"
                />
                <button
                  type="button"
                  className="md-btn sm"
                  style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                  onClick={async () => {
                    if (!client || !repoInput.trim()) return;
                    try {
                      await client.createWorktree(repoInput.trim(), wtSlug.trim());
                      await loadRepoArtifacts();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  + Worktree
                </button>
              </div>
              {worktrees.map((wt) => (
                <div key={wt.slug} className="switch-row">
                  <span className="mono" style={{ fontSize: 11 }}>
                    {wt.slug} ({wt.branch})
                  </span>
                  <button
                    type="button"
                    className="md-btn sm danger"
                    onClick={async () => {
                      if (!client) return;
                      await client.deleteWorktree(repoInput.trim(), wt.slug);
                      await loadRepoArtifacts();
                    }}
                  >
                    Remove
                  </button>
                </div>
              ))}

              <div className="reply-row" style={{ marginTop: 8 }}>
                <input
                  className="md-input"
                  value={cpMsg}
                  onChange={(e) => setCpMsg(e.target.value)}
                  placeholder="Checkpoint note…"
                />
                <button
                  type="button"
                  className="md-btn sm primary"
                  style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                  onClick={async () => {
                    if (!client || !repoInput.trim()) return;
                    try {
                      await client.createCheckpoint(
                        repoInput.trim(),
                        "cockpit",
                        checkpoints.length + 1,
                        cpMsg
                      );
                      await loadRepoArtifacts();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  Save Checkpoint
                </button>
              </div>
              <div className="quota-grid" style={{ maxHeight: 130, overflowY: "auto", marginTop: 6 }}>
                {checkpoints.map((cp) => (
                  <div key={cp.gitRef} className="switch-row">
                    <div>
                      <div className="mono" style={{ fontSize: 11 }}>{cp.message}</div>
                      <div className="muted mono" style={{ fontSize: 10 }}>{cp.gitRef}</div>
                    </div>
                    <button
                      type="button"
                      className="md-btn sm"
                      onClick={async () => {
                        if (!client) return;
                        try {
                          await client.restoreCheckpoint(repoInput.trim(), cp.gitRef);
                          await loadRepoArtifacts();
                          onNotice(zh ? `已恢复检查点 ${cp.gitRef}` : `Restored ${cp.gitRef}`);
                        } catch (err) {
                          onNotice(err instanceof Error ? err.message : String(err));
                        }
                      }}
                    >
                      Restore
                    </button>
                  </div>
                ))}
              </div>
            </div>
          </div>

          <div style={{ marginTop: 12 }}>
            <div className="card-head">
              <h3 className="card-title">Interactive PTY Terminal (portable-pty · 2 MiB RingBuffer)</h3>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className="md-btn sm primary"
                  onClick={async () => {
                    if (!client) return;
                    try {
                      const cwd = repoInput.trim() || ".";
                      const res = await client.spawnPty(cwd, 96, 20);
                      setActivePtyId(res.pty.id);
                      await loadStatus();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  Open PTY Shell
                </button>
                {activePtyId && (
                  <button
                    type="button"
                    className="md-btn sm danger"
                    onClick={async () => {
                      if (!client || !activePtyId) return;
                      try {
                        await client.killPty(activePtyId);
                        delete byteOffsetsRef.current[activePtyId];
                        setActivePtyId(null);
                        await loadStatus();
                      } catch (err) {
                        onNotice(err instanceof Error ? err.message : String(err));
                      }
                    }}
                  >
                    {zh ? "关闭当前 PTY" : "Close PTY"}
                  </button>
                )}
              </div>
            </div>
            {(wbStatus?.ptys?.length ?? 0) > 0 && (
              <div className="md-mode-tabs" style={{ marginBottom: 6 }}>
                {wbStatus?.ptys.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    className={`md-mode-tab${activePtyId === p.id ? " active" : ""}`}
                    onClick={() => setActivePtyId(p.id)}
                  >
                    PTY {p.id.slice(0, 8)} {p.alive ? "●" : "×"}
                  </button>
                ))}
              </div>
            )}
            {activePtyId && (
              <div
                ref={termRef}
                style={{
                  height: 220,
                  borderRadius: 8,
                  overflow: "hidden",
                  border: "1px solid var(--line)",
                  background: "#111318",
                  padding: 4,
                }}
              />
            )}
          </div>

          <div style={{ marginTop: 12 }}>
            <div className="card-head">
              <h3 className="card-title">CLI Session Launcher (Zero-Interference)</h3>
              <span className="md-pill">Native Auth Inherited</span>
            </div>
            <div className="reply-row">
              <select
                className="md-select"
                value={cliClient}
                onChange={(e) => setCliClient(e.target.value)}
                style={{ width: 130 }}
              >
                <option value="claude">claude</option>
                <option value="codex">codex</option>
                <option value="opencode">opencode</option>
                <option value="gemini">gemini</option>
                <option value="qwen">qwen</option>
                <option value="dsh">dsh</option>
              </select>
              <input
                className="md-input"
                value={cliPrompt}
                onChange={(e) => setCliPrompt(e.target.value)}
                placeholder="Initial prompt…"
              />
              <input
                className="md-input"
                value={cliResumeId}
                onChange={(e) => setCliResumeId(e.target.value)}
                placeholder="Resume ID (optional)"
                style={{ maxWidth: 160 }}
              />
              <button
                type="button"
                className="md-btn sm primary"
                style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                onClick={async () => {
                  if (!client || !repoInput.trim()) return;
                  try {
                    const res = await client.launchCli(
                      cliClient,
                      repoInput.trim(),
                      cliPrompt.trim(),
                      cliResumeId
                    );
                    setLaunchedProcs((prev) => [res.process, ...prev.slice(0, 11)]);
                    setCliPrompt("");
                    onNotice(`Launched ${res.process.client} (PID ${res.process.pid})`);
                  } catch (err) {
                    onNotice(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                Launch CLI
              </button>
            </div>
            {launchedProcs.length > 0 && (
              <div className="quota-grid" style={{ marginTop: 8 }}>
                {launchedProcs.map((proc) => (
                  <div key={`${proc.pid}-${proc.binary}-${proc.cwd}`} className="switch-row">
                    <span className="mono" style={{ fontSize: 11 }}>
                      {proc.client} · PID {proc.pid} · {proc.binary} ({proc.cwd})
                    </span>
                    <button
                      type="button"
                      className="md-btn sm danger"
                      onClick={async () => {
                        if (!client) return;
                        try {
                          await client.interruptPid(proc.pid);
                          setLaunchedProcs((prev) => prev.filter((p) => p.pid !== proc.pid));
                          onNotice(`Interrupted PID ${proc.pid}`);
                        } catch (err) {
                          onNotice(err instanceof Error ? err.message : String(err));
                        }
                      }}
                    >
                      Interrupt
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </div>
  );
};
