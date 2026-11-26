import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./i18n";
import "./styles/index.css";
import "./styles/film.css";
import { App } from "./App";
import { IS_MAC, IS_WINDOWS } from "./actions/shortcuts";
import { commands } from "./bindings";
import { AgentWindowApp } from "./components/ai/AgentWindowApp";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { ViewerWindowApp } from "./components/viewer/ViewerWindowApp";
import { blockBrowserContextMenu } from "./lib/contextMenu";
import { installGlobalErrorHandlers } from "./lib/ipc";
import { initDensity } from "./styles/density";
import { initTheme } from "./styles/theme";

// Plateforme sur `<html>` : variantes CSS `mac:` (boutons de fenêtre en superposition) et
// `win:` (barre native retirée, boutons de fenêtre dessinés par l'UI).
document.documentElement.dataset.platform = IS_MAC ? "mac" : IS_WINDOWS ? "windows" : "other";
// Thème avant le premier rendu : pas d'éclair sombre au lancement en thème clair.
initTheme(import.meta.env.DEV ? import.meta.env.VITE_CAPTURE_THEME : undefined);
initDensity();
// Réflexe web retiré : pas de menu « Recharger / Inspecter » hors des champs de texte.
blockBrowserContextMenu(document, import.meta.env.DEV);
installGlobalErrorHandlers();

const root = document.getElementById("root");
if (!root) throw new Error("#root introuvable dans index.html");

// Fenêtres détachées : agent (V2) et viewer (0.3.3), même page, autre contenu (`?window=…`).
const detachedWindow = new URLSearchParams(window.location.search).get("window");
const detachedAgent = detachedWindow === "agent";
const detachedViewer = detachedWindow === "viewer";

// Fenêtre principale (cachée au lancement sous macOS) montrée dès maintenant, sur le fond noir du
// logo de lancement : attendre le rendu de l'UI masquerait toute son animation (aura, boucle).
if (IS_MAC && detachedWindow === null) void commands.showMainWindow().catch(() => {});

createRoot(root).render(
  <StrictMode>
    <ErrorBoundary scope="racine" variant="root">
      {detachedAgent ? <AgentWindowApp /> : detachedViewer ? <ViewerWindowApp /> : <App />}
    </ErrorBoundary>
  </StrictMode>,
);
