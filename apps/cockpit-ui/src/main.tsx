import React from "react";
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "./styles/app.css";
import "./styles/hud.css";
import "./styles/pet.css";
import { CockpitApp } from "./views/CockpitApp";
import { HudView } from "./views/HudView";
import { PetStripView } from "./views/PetStripView";

function resolveRoute(): "hud" | "pet-strip" | "cockpit" {
  const hash = window.location.hash.toLowerCase();
  const path = window.location.pathname.toLowerCase();
  if (hash.startsWith("#/hud") || path.endsWith("/hud")) return "hud";
  if (hash.startsWith("#/pet-strip") || path.endsWith("/pet-strip")) return "pet-strip";
  return "cockpit";
}

const route = resolveRoute();
document.documentElement.dataset.view = route;

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <React.StrictMode>
      {route === "hud" ? (
        <HudView />
      ) : route === "pet-strip" ? (
        <PetStripView />
      ) : (
        <CockpitApp />
      )}
    </React.StrictMode>
  );
}
