/**
 * @fileoverview Automatic idle-aware requestAnimationFrame controller.
 * Suspends RAF completely (0 fps) when no active animations, drags, or PaperPlanes
 * are running, and wakes immediately on state changes or pointer interaction.
 */

export function createIdleAwareRafLoop({
  onFrame,
  isActive = () => false,
  onStateChange,
  requestFrame = globalThis.requestAnimationFrame?.bind(globalThis),
  cancelFrame = globalThis.cancelAnimationFrame?.bind(globalThis),
  nowFn = () => (typeof performance !== "undefined" ? performance.now() : Date.now()),
} = {}) {
  let rafId = null;
  let running = false;
  let frameCount = 0;
  let suspendCount = 0;
  let lastFrameAt = 0;
  let disposed = false;

  const req =
    typeof requestFrame === "function"
      ? requestFrame
      : (cb) => setTimeout(() => cb(nowFn()), 16);
  const cancel =
    typeof cancelFrame === "function" ? cancelFrame : (id) => clearTimeout(id);

  function notifyState() {
    onStateChange?.({
      running,
      fpsMode: running ? "active" : "idle-0fps",
      frameCount,
      suspendCount,
    });
  }

  function step(ts) {
    rafId = null;
    if (disposed) return;

    const timestamp = typeof ts === "number" ? ts : nowFn();
    const dtMs = lastFrameAt > 0 ? Math.min(100, Math.max(1, timestamp - lastFrameAt)) : 16;
    lastFrameAt = timestamp;
    frameCount += 1;

    let keepGoing = false;
    try {
      const frameResult = onFrame?.({ now: Date.now(), timestamp, dtMs, frameCount });
      keepGoing = Boolean(isActive()) || frameResult === true;
    } catch {
      keepGoing = Boolean(isActive());
    }

    if (keepGoing && !disposed) {
      running = true;
      rafId = req(step);
    } else {
      const wasRunning = running;
      running = false;
      lastFrameAt = 0;
      if (wasRunning) {
        suspendCount += 1;
        notifyState();
      }
    }
  }

  function wake() {
    if (disposed) return false;
    if (rafId !== null) return true;
    if (!isActive()) {
      if (running) {
        running = false;
        suspendCount += 1;
        notifyState();
      }
      return false;
    }
    running = true;
    lastFrameAt = 0;
    notifyState();
    rafId = req(step);
    return true;
  }

  function suspend() {
    if (rafId !== null) {
      cancel(rafId);
      rafId = null;
    }
    if (running) {
      running = false;
      suspendCount += 1;
      notifyState();
    }
  }

  function dispose() {
    disposed = true;
    suspend();
  }

  function getStats() {
    return {
      running,
      fpsMode: running ? "active" : "idle-0fps",
      frameCount,
      suspendCount,
      disposed,
    };
  }

  return Object.freeze({
    wake,
    suspend,
    dispose,
    getStats,
  });
}
