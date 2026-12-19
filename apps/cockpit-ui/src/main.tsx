import React, { Suspense, lazy } from "react";
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "./styles/app.css";
import "./styles/hud.css";
import "./styles/pet.css";

const CockpitApp = lazy(() =>
  import("./views/CockpitApp").then((m) => ({ default: m.CockpitApp }))
);
const HudView = lazy(() =>
  import("./views/HudView").then((m) => ({ default: m.HudView }))
);
const PetStripView = lazy(() =>
  import("./views/PetStripView").then((m) => ({ default: m.PetStripView }))
);

function resolveRoute(): "hud" | "pet-strip" | "pet-obs" | "cockpit" {
  const hash = window.location.hash.toLowerCase();
  const path = window.location.pathname.toLowerCase();
  if (hash.startsWith("#/hud") || path.endsWith("/hud")) return "hud";
  if (hash.startsWith("#/pet-obs") || path.endsWith("/pet-obs")) return "pet-obs";
  if (hash.startsWith("#/pet-strip") || path.endsWith("/pet-strip")) return "pet-strip";
  return "cockpit";
}

const route = resolveRoute();
document.documentElement.dataset.view = route;

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <React.StrictMode>
      <Suspense fallback={<div className="route-loading-shell">MapleOS…</div>}>
        {route === "hud" ? (
          <HudView />
        ) : route === "pet-obs" ? (
          <PetStripView obsMode />
        ) : route === "pet-strip" ? (
          <PetStripView />
        ) : (
          <CockpitApp />
        )}
      </Suspense>
    </React.StrictMode>
  );
}
