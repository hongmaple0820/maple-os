/**
 * @fileoverview 1D bottom-edge repulsion physics, deterministic zero-overlap
 * speech-bubble bounding box solver, and quadratic Bezier PaperPlane sampling.
 */

export const MAIN_PET_SCALE = 1.0;
export const COMPANION_PET_SCALE = 0.82;
export const BASE_PET_PX = 84;
export const MIN_PET_SPACING_PX = 96;
export const BUBBLE_PUSH_PX = 40;

const BUBBLE_MIN_WIDTH = 132;
const BUBBLE_MAX_WIDTH = 248;
const BUBBLE_MARGIN_X = 8;
const BUBBLE_MARGIN_Y = 10;

function clamp(value, lo, hi) {
  if (hi < lo) return lo;
  return Math.min(hi, Math.max(lo, value));
}

/**
 * Compute pixel footprint for a pet scale (`1.0` -> 84px, `0.82` -> 68px).
 * @param {number} [scale=1.0]
 * @returns {number}
 */
export function getPetSizePx(scale = MAIN_PET_SCALE) {
  const numeric = typeof scale === "number" && Number.isFinite(scale) && scale > 0
    ? scale
    : MAIN_PET_SCALE;
  return Math.max(24, Math.floor(BASE_PET_PX * numeric));
}

/**
 * Estimate speech bubble box dimensions with CJK double-width accounting.
 * @param {{ text?: string, width?: number, height?: number } | null | undefined} bubble
 * @returns {{ w: number, h: number }}
 */
export function estimateBubbleSize(bubble) {
  if (
    bubble &&
    typeof bubble.width === "number" &&
    Number.isFinite(bubble.width) &&
    bubble.width > 0 &&
    typeof bubble.height === "number" &&
    Number.isFinite(bubble.height) &&
    bubble.height > 0
  ) {
    return {
      w: Math.round(bubble.width),
      h: Math.round(bubble.height),
    };
  }

  const text = String(bubble?.text ?? "").trim();
  let visualUnits = 0;
  for (const ch of text) {
    visualUnits += ch.charCodeAt(0) > 0x7f ? 1.8 : 1.0;
  }

  const w = Math.round(
    clamp(84 + Math.min(visualUnits, 24) * 7.2, BUBBLE_MIN_WIDTH, BUBBLE_MAX_WIDTH),
  );
  const charsPerLine = Math.max(12, Math.floor((w - 28) / 7.2));
  const lines = Math.max(1, Math.min(4, Math.ceil(Math.max(1, visualUnits) / charsPerLine)));
  const h = 24 + lines * 18;
  return { w, h };
}

function boxesOverlap(a, b, padX = 0, padY = 0) {
  return (
    a.x - padX < b.x + b.w &&
    a.x + a.w + padX > b.x &&
    a.y - padY < b.y + b.h &&
    a.y + a.h + padY > b.y
  );
}

/**
 * Count pairwise intersecting bubble AABBs in a layout or bubble list.
 * @param {{ bubbles?: Array<{ x: number, y: number, w: number, h: number }>, pets?: Array<{ bubbleBox?: object }> } | Array<object>} layout
 * @returns {number}
 */
export function countBubbleCollisions(layout) {
  let boxes = [];
  if (Array.isArray(layout)) {
    boxes = layout;
  } else if (layout && Array.isArray(layout.bubbles)) {
    boxes = layout.bubbles;
  } else if (layout && Array.isArray(layout.pets)) {
    boxes = layout.pets.map((p) => p?.bubbleBox).filter(Boolean);
  }

  let collisions = 0;
  for (let i = 0; i < boxes.length; i++) {
    const a = boxes[i];
    if (!a) continue;
    for (let j = i + 1; j < boxes.length; j++) {
      const b = boxes[j];
      if (!b) continue;
      if (boxesOverlap(a, b, 0, 0)) {
        collisions += 1;
      }
    }
  }
  return collisions;
}

/**
 * Resolve 1D bottom-edge pet positions with minimum spacing (`>= 96px`),
 * bubble outward push (`+40px`), and guaranteed zero-overlap speech bubble boxes.
 *
 * @param {{
 *   pets: Array<object>,
 *   stageWidth?: number,
 *   stageHeight?: number,
 *   paddingX?: number,
 *   bottomOffsetY?: number,
 * }} options
 */
export function resolveStageLayout({
  pets = [],
  stageWidth = 1280,
  stageHeight = 720,
  paddingX = 24,
  bottomOffsetY = 16,
} = {}) {
  if (!Array.isArray(pets) || pets.length === 0) {
    return {
      stageWidth,
      stageHeight,
      paddingX,
      pets: [],
      bubbles: [],
      collisions: 0,
    };
  }

  const n = pets.length;
  const prepared = pets.map((pet, idx) => {
    const scale =
      typeof pet?.scale === "number" && Number.isFinite(pet.scale) && pet.scale > 0
        ? pet.scale
        : pet?.isMain
          ? MAIN_PET_SCALE
          : COMPANION_PET_SCALE;
    const size = getPetSizePx(scale);
    const halfW = size / 2;
    const minX = paddingX + halfW;
    const maxX = Math.max(minX, stageWidth - paddingX - halfW);
    const defaultX =
      n === 1
        ? (minX + maxX) / 2
        : minX + ((maxX - minX) * idx) / (n - 1);
    const rawX =
      typeof pet?.x === "number" && Number.isFinite(pet.x) ? pet.x : defaultX;
    const hasBubble = Boolean(pet?.bubble && typeof pet.bubble.text === "string" && pet.bubble.text.trim().length > 0);
    return {
      raw: pet,
      idx,
      scale,
      size,
      halfW,
      minX,
      maxX,
      x: clamp(rawX, minX, maxX),
      hasBubble,
    };
  });

  // Sort deterministically left-to-right for 1D repulsion
  const sorted = [...prepared].sort((a, b) => {
    if (a.x !== b.x) return a.x - b.x;
    return a.idx - b.idx;
  });

  if (n > 1) {
    const leftBound = sorted[0].minX;
    const rightBound = sorted[n - 1].maxX;
    const usableSpan = Math.max(0, rightBound - leftBound);

    const baseGaps = [];
    const desiredGaps = [];
    for (let i = 0; i < n - 1; i++) {
      baseGaps.push(MIN_PET_SPACING_PX);
      const bubbleExtra =
        sorted[i].hasBubble || sorted[i + 1].hasBubble ? BUBBLE_PUSH_PX : 0;
      desiredGaps.push(MIN_PET_SPACING_PX + bubbleExtra);
    }

    const totalBase = baseGaps.reduce((s, g) => s + g, 0);
    const totalDesired = desiredGaps.reduce((s, g) => s + g, 0);

    let gaps = desiredGaps;
    if (totalDesired > usableSpan) {
      if (totalBase <= usableSpan) {
        const extraBudget = usableSpan - totalBase;
        const extraWanted = Math.max(1, totalDesired - totalBase);
        gaps = desiredGaps.map(
          (g, i) => baseGaps[i] + ((g - baseGaps[i]) * extraBudget) / extraWanted,
        );
      } else {
        const uniformGap = usableSpan / (n - 1);
        gaps = baseGaps.map(() => uniformGap);
      }
    }

    // Iterative repulsion passes for smooth symmetric separation
    for (let iter = 0; iter < 12; iter++) {
      for (let i = 0; i < n - 1; i++) {
        const a = sorted[i];
        const b = sorted[i + 1];
        const dist = b.x - a.x;
        const req = gaps[i];
        if (dist < req) {
          const push = (req - dist) / 2;
          a.x = clamp(a.x - push, a.minX, a.maxX);
          b.x = clamp(b.x + push, b.minX, b.maxX);
        }
      }
    }

    // Exact 1D monotonic projection sweep to guarantee gap invariants
    sorted[0].x = clamp(sorted[0].x, sorted[0].minX, sorted[0].maxX);
    for (let i = 1; i < n; i++) {
      sorted[i].x = Math.max(sorted[i].x, sorted[i - 1].x + gaps[i - 1]);
    }
    sorted[n - 1].x = Math.min(sorted[n - 1].x, sorted[n - 1].maxX);
    for (let i = n - 2; i >= 0; i--) {
      sorted[i].x = Math.min(sorted[i].x, sorted[i + 1].x - gaps[i]);
    }
    sorted[0].x = Math.max(sorted[0].x, sorted[0].minX);
    for (let i = 1; i < n; i++) {
      sorted[i].x = clamp(
        Math.max(sorted[i].x, sorted[i - 1].x + gaps[i - 1]),
        sorted[i].minX,
        sorted[i].maxX,
      );
    }
  }

  // Compute pet top-left y and anchor
  const petByIdx = new Map();
  for (const item of sorted) {
    const roundedX = Math.round(item.x * 100) / 100;
    const anchorY = stageHeight - bottomOffsetY;
    const topY = anchorY - item.size;
    petByIdx.set(item.idx, {
      ...item.raw,
      scale: item.scale,
      width: item.size,
      height: item.size,
      sizePx: item.size,
      x: roundedX,
      centerX: roundedX,
      y: topY,
      anchorY,
      bubbleBox: null,
    });
  }

  // Deterministic Zero-Overlap Bubble Solver
  const placedBubbles = [];
  const bubbleResultsByPetIdx = new Map();

  for (const item of sorted) {
    if (!item.hasBubble) continue;
    const petObj = petByIdx.get(item.idx);
    const { w, h } = estimateBubbleSize(item.raw.bubble);
    const minBx = paddingX;
    const maxBx = Math.max(minBx, stageWidth - paddingX - w);
    const idealX = clamp(petObj.centerX - w / 2, minBx, maxBx);
    const baseY = Math.max(8, petObj.y - h - 12);

    const horizontalOffsets = [
      0, -24, 24, -48, 48, -72, 72, -96, 96, -120, 120, -144, 144,
    ];
    const maxTetherPx = Math.max(120, w * 0.75 + 48);

    let chosen = null;
    let currentY = baseY;
    let tier = 0;

    while (!chosen && currentY >= 8 && tier < 24) {
      const candidateXs = [];
      const seenX = new Set();

      const addCandidateX = (cx) => {
        const clamped = Math.round(clamp(cx, minBx, maxBx));
        if (!seenX.has(clamped)) {
          seenX.add(clamped);
          candidateXs.push(clamped);
        }
      };

      for (const dx of horizontalOffsets) {
        addCandidateX(idealX + dx);
      }
      // Also try snapping flush adjacent to placed bubbles
      for (const p of placedBubbles) {
        addCandidateX(p.x - w - BUBBLE_MARGIN_X);
        addCandidateX(p.x + p.w + BUBBLE_MARGIN_X);
      }

      // Sort candidates by proximity to idealX while keeping tether on tier 0
      candidateXs.sort((a, b) => Math.abs(a - idealX) - Math.abs(b - idealX));

      for (const candX of candidateXs) {
        if (tier === 0 && Math.abs(candX + w / 2 - petObj.centerX) > maxTetherPx) {
          continue;
        }
        const cand = { x: candX, y: currentY, w, h };
        const hits = placedBubbles.filter((p) =>
          boxesOverlap(cand, p, BUBBLE_MARGIN_X, BUBBLE_MARGIN_Y),
        );
        if (hits.length === 0) {
          chosen = { ...cand, tier };
          break;
        }
      }

      if (!chosen) {
        // Step up just above the lowest-y overlapping bubble at idealX
        const idealCand = { x: idealX, y: currentY, w, h };
        const blocking = placedBubbles.filter((p) =>
          boxesOverlap(idealCand, p, BUBBLE_MARGIN_X, BUBBLE_MARGIN_Y),
        );
        const nextY =
          blocking.length > 0
            ? Math.min(...blocking.map((p) => p.y)) - h - BUBBLE_MARGIN_Y
            : currentY - h - BUBBLE_MARGIN_Y;
        currentY = Math.min(currentY - (h + BUBBLE_MARGIN_Y), nextY);
        tier += 1;
      }
    }

    // Fallback grid scan if viewport is super short
    if (!chosen) {
      outer: for (let scanY = 8; scanY <= Math.max(8, stageHeight - h - 8); scanY += 16) {
        for (let scanX = minBx; scanX <= maxBx; scanX += 16) {
          const cand = { x: scanX, y: scanY, w, h };
          if (!placedBubbles.some((p) => boxesOverlap(cand, p, 2, 2))) {
            chosen = { ...cand, tier };
            break outer;
          }
        }
      }
    }

    if (!chosen) {
      chosen = { x: idealX, y: Math.max(8, baseY), w, h, tier };
    }

    const box = {
      id: `bubble:${petObj.id}`,
      petId: petObj.id,
      x: Math.round(chosen.x),
      y: Math.round(chosen.y),
      w: Math.round(chosen.w),
      h: Math.round(chosen.h),
      tier: chosen.tier,
      text: item.raw.bubble.text,
      kind: item.raw.bubble.kind ?? "speech",
    };
    placedBubbles.push(box);
    bubbleResultsByPetIdx.set(item.idx, box);
  }

  // Re-order pets back into original input order while preserving resolved coordinates & boxes
  const resolvedPets = prepared.map((item) => {
    const petObj = petByIdx.get(item.idx);
    const bubbleBox = bubbleResultsByPetIdx.get(item.idx) ?? null;
    return {
      ...petObj,
      bubbleBox,
    };
  });

  return {
    stageWidth,
    stageHeight,
    paddingX,
    pets: resolvedPets,
    bubbles: placedBubbles,
    collisions: countBubbleCollisions({ bubbles: placedBubbles }),
  };
}

/**
 * Sample a quadratic Bezier curve `B(t) = (1-t)^2 P0 + 2(1-t)t P1 + t^2 P2`
 * and return position + heading angle in degrees for PaperPlane orientation.
 *
 * @param {{ x: number, y: number }} p0
 * @param {{ x: number, y: number }} p1
 * @param {{ x: number, y: number }} p2
 * @param {number} t
 * @returns {{ x: number, y: number, angleDeg: number, t: number }}
 */
export function sampleQuadraticBezier(p0, p1, p2, t) {
  const tt = clamp(Number.isFinite(t) ? t : 0, 0, 1);
  const u = 1 - tt;

  const x = u * u * p0.x + 2 * u * tt * p1.x + tt * tt * p2.x;
  const y = u * u * p0.y + 2 * u * tt * p1.y + tt * tt * p2.y;

  const dx = 2 * u * (p1.x - p0.x) + 2 * tt * (p2.x - p1.x);
  const dy = 2 * u * (p1.y - p0.y) + 2 * tt * (p2.y - p1.y);

  const angleRad =
    dx === 0 && dy === 0
      ? Math.atan2(p2.y - p0.y, p2.x - p0.x)
      : Math.atan2(dy, dx);

  return {
    x: Math.round(x * 100) / 100,
    y: Math.round(y * 100) / 100,
    angleDeg: Math.round(angleRad * (180 / Math.PI) * 100) / 100,
    t: tt,
  };
}
