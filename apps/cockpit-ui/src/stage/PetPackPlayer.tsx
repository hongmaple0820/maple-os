import React, { useEffect, useMemo, useRef, useState } from "react";
import type { InstalledPetPack } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";

const packBlobCache = new Map<string, string>();
const packBlobInflight = new Map<string, Promise<string | null>>();

async function fetchCachedPackAsset(
  client: DeckClient,
  packId: string,
  assetPath: string
): Promise<string | null> {
  const key = `${client.baseUrl}|${packId}|${assetPath}`;
  const cached = packBlobCache.get(key);
  if (cached) return cached;
  const inflight = packBlobInflight.get(key);
  if (inflight) return inflight;

  const task = (async () => {
    try {
      const res = await fetch(
        `${client.baseUrl}/api/pets/packs/${encodeURIComponent(packId)}/asset/${assetPath}`,
        { headers: { Authorization: `Bearer ${client.token}` } }
      );
      if (!res.ok) return null;
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      packBlobCache.set(key, url);
      return url;
    } catch {
      return null;
    } finally {
      packBlobInflight.delete(key);
    }
  })();

  packBlobInflight.set(key, task);
  return task;
}

function resolvePackAssetForMood(
  pack: InstalledPetPack,
  mood: string
): string | null {
  const probe = typeof document !== "undefined" ? document.createElement("video") : null;
  const preferMov =
    Boolean(probe?.canPlayType('video/quicktime; codecs="hvc1"')) &&
    !probe?.canPlayType('video/webm; codecs="vp9"');

  const vocab = pack.manifest.vocab ?? {};
  const moodKey = (mood || "idle").toLowerCase() as keyof typeof vocab;
  const candidates = [
    ...(vocab[moodKey] ?? []),
    ...(vocab.idle ?? []),
  ];

  const isVideo = (p: string) => p.endsWith(".webm") || p.endsWith(".mov");
  const matchCandidate = (ext: ".webm" | ".mov"): string | undefined => {
    for (const entry of candidates) {
      const clean = entry.replace(/^\/+/, "");
      if (clean.endsWith(ext) && pack.assets.includes(clean)) return clean;
      const hit = pack.assets.find(
        (a) => a.endsWith(ext) && (a.endsWith(`/${clean}`) || a.includes(clean))
      );
      if (hit) return hit;
    }
    return undefined;
  };

  if (preferMov) {
    return (
      matchCandidate(".mov") ??
      pack.primaryMov ??
      matchCandidate(".webm") ??
      pack.primaryWebm ??
      pack.assets.find(isVideo) ??
      null
    );
  }
  return (
    matchCandidate(".webm") ??
    pack.primaryWebm ??
    matchCandidate(".mov") ??
    pack.primaryMov ??
    pack.assets.find(isVideo) ??
    null
  );
}

interface PetPackPlayerProps {
  client: DeckClient | null;
  pack: InstalledPetPack;
  mood: string;
  playing: boolean;
  facing?: number;
  sizeOverride?: number;
}

export const PetPackPlayer: React.FC<PetPackPlayerProps> = ({
  client,
  pack,
  mood,
  playing,
  facing = 1,
  sizeOverride,
}) => {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [blobUrl, setBlobUrl] = useState<string | null>(null);

  const assetPath = useMemo(
    () => resolvePackAssetForMood(pack, mood),
    [pack, mood]
  );

  useEffect(() => {
    let alive = true;
    if (!client || !assetPath) {
      setBlobUrl(null);
      return;
    }
    void fetchCachedPackAsset(client, pack.manifest.id, assetPath).then((url) => {
      if (alive) setBlobUrl(url);
    });
    return () => {
      alive = false;
    };
  }, [client, pack.manifest.id, assetPath]);

  // Imperatively sync play/pause so React prop updates always take effect
  useEffect(() => {
    const vid = videoRef.current;
    if (!vid || !blobUrl) return;
    if (playing) {
      void vid.play().catch(() => {});
    } else {
      vid.pause();
    }
  }, [playing, blobUrl]);

  const metrics = pack.manifest.metrics;
  const w = sizeOverride ?? Math.max(48, Math.min(180, metrics?.baseWidth || 84));
  const h = sizeOverride ?? Math.max(48, Math.min(180, metrics?.baseHeight || 84));
  const offsetY = metrics?.groundOffsetY ?? 0;

  if (!blobUrl) {
    return null;
  }

  return (
    <video
      ref={videoRef}
      src={blobUrl}
      width={w}
      height={h}
      muted
      loop
      playsInline
      style={{
        display: "block",
        pointerEvents: "none",
        objectFit: "contain",
        transform: `translateY(${offsetY}px) scaleX(${facing < 0 ? -1 : 1})`,
      }}
    />
  );
};
