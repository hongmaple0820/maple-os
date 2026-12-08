/**
 * @fileoverview Lazy-loaded built-in T3 Code Workbench plugin (@magpie-deck/plugin-t3-workbench).
 */

import { definePlugin } from "@magpie-deck/plugin-sdk";
import { computeGitDiff, parseUnifiedDiff, sliceDiffFrames } from "./diff-viewer.mjs";
import { listWorkspaceTree, readWorkspaceFile } from "./file-tree.mjs";
import {
  createCheckpoint,
  diffCheckpoint,
  listCheckpoints,
  rollbackCheckpoint,
} from "./git-checkpoints.mjs";
import { ByteRingBuffer, PtyManager } from "./pty-manager.mjs";
import {
  ALLOWED_MANAGED_CLIENTS,
  interruptManagedSession,
  launchManagedSession,
  resumeManagedSession,
} from "./session-launcher.mjs";
import { createWorktree, listWorktrees, removeWorktree } from "./worktrees.mjs";

export const MANIFEST = Object.freeze({
  id: "@builtin/t3-workbench",
  name: Object.freeze({
    en: "T3 Code Workbench",
    zh: "T3 代码工作台",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "builtin-worker",
  activationEvents: Object.freeze(["onView:workbench", "onRemote:workbench"]),
  permissions: Object.freeze([
    "sessions:read",
    "sessions:control",
    "workspace:read",
    "workspace:git-mutate",
    "pty:spawn",
  ]),
  contributes: Object.freeze({
    cockpitTabs: Object.freeze([
      {
        id: "workbench",
        title: { en: "Workbench", zh: "工作台" },
        entry: "cockpit.html#workbench",
      },
    ]),
  }),
});

export {
  ALLOWED_MANAGED_CLIENTS,
  ByteRingBuffer,
  PtyManager,
  computeGitDiff,
  createCheckpoint,
  createWorktree,
  diffCheckpoint,
  interruptManagedSession,
  launchManagedSession,
  listCheckpoints,
  listWorktrees,
  listWorkspaceTree,
  parseUnifiedDiff,
  readWorkspaceFile,
  removeWorktree,
  resumeManagedSession,
  rollbackCheckpoint,
  sliceDiffFrames,
};

/**
 * Create a self-contained lazy workbench service instance.
 */
export function createWorkbenchService({ ptyBufferBytes } = {}) {
  const ptyManager = new PtyManager({ bufferBytes: ptyBufferBytes });
  let closed = false;

  return {
    listTree: (opts) => listWorkspaceTree(opts.rootDir, opts),
    readFile: (opts) => readWorkspaceFile(opts.rootDir, opts.relPath, opts),
    diff: (opts) => computeGitDiff(opts.repoDir, opts),
    createCheckpoint: (opts) => createCheckpoint(opts.repoDir, opts),
    listCheckpoints: (opts) => listCheckpoints(opts.repoDir, opts.sessionId),
    diffCheckpoint: (opts) => diffCheckpoint(opts.repoDir, opts),
    rollbackCheckpoint: (opts) => rollbackCheckpoint(opts.repoDir, opts),
    createWorktree: (opts) => createWorktree(opts.repoDir, opts),
    listWorktrees: (opts) => listWorktrees(opts.repoDir),
    removeWorktree: (opts) => removeWorktree(opts.repoDir, opts),
    ptySpawn: (opts) => ptyManager.spawn(opts),
    ptyWrite: (ptyId, input) => ptyManager.write(ptyId, input),
    ptyInterrupt: (ptyId) => ptyManager.interrupt(ptyId),
    ptyResize: (ptyId, cols, rows) => ptyManager.resize(ptyId, cols, rows),
    ptyRead: (ptyId, sinceOffset) => ptyManager.read(ptyId, sinceOffset),
    ptyList: () => ptyManager.list(),
    ptyClose: (ptyId) => ptyManager.close(ptyId),
    launchSession: (opts) => launchManagedSession(opts),
    resumeSession: (opts) => resumeManagedSession(opts),
    interruptSession: (opts) => interruptManagedSession(opts),
    status: () => ({
      activated: !closed,
      activePtys: ptyManager.list().length,
    }),
    close: async () => {
      closed = true;
      await ptyManager.closeAll();
    },
  };
}

export default definePlugin(MANIFEST, {
  activate: async (ctx) => {
    const svc = createWorkbenchService();
    return {
      commands: {
        "workbench.tree": (params = {}) => svc.listTree(params),
        "workbench.readFile": (params = {}) => svc.readFile(params),
        "workbench.diff": (params = {}) => svc.diff(params),
        "workbench.checkpoint.create": (params = {}) => svc.createCheckpoint(params),
        "workbench.checkpoint.list": (params = {}) => svc.listCheckpoints(params),
        "workbench.checkpoint.rollback": (params = {}) => svc.rollbackCheckpoint(params),
        "workbench.worktree.create": (params = {}) => svc.createWorktree(params),
        "workbench.worktree.list": (params = {}) => svc.listWorktrees(params),
        "workbench.worktree.remove": (params = {}) => svc.removeWorktree(params),
        "workbench.status": () => svc.status(),
      },
      dispose: async () => {
        ctx.log?.("info", "Closing workbench service");
        await svc.close();
      },
    };
  },
});
