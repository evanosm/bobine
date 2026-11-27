import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { hideSplash } from "../home/splash";
import { Button } from "../ui/Button";
import { AttachIcon } from "../ui/icons";
import { attachViewer, keyStaysInViewerWindow, relayedKey, sendKeyToMain } from "./viewerWindow";
import { WebviewCanvas } from "./WebviewCanvas";
import { useViewerOnWebview } from "./webviewFrames";

/** Délai sans mouvement avant de cacher « Rattacher » et le pointeur (rien sur l'image). */
const IDLE_MS = 2000;

/**
 * Fenêtre du viewer détaché (0.3.3) : webview TRANSPARENTE au-dessus de l'image wgpu (fond
 * noir peint par le moteur). Double-clic ou F : plein écran, Échap en sort. Les autres touches
 * partent vers la fenêtre principale. « Rattacher » apparaît au survol.
 */
export function ViewerWindowApp() {
  const { t } = useTranslation();
  const [active, setActive] = useState(true);
  const fullscreen = useRef(false);
  const idle = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mainRef = useRef<HTMLElement>(null);
  const onWebview = useViewerOnWebview();

  useEffect(() => {
    hideSplash();
    const win = getCurrentWindow();
    const setFullscreen = (on: boolean) => {
      fullscreen.current = on;
      void win.setFullscreen(on).catch(() => {});
    };
    const toggle = () => setFullscreen(!fullscreen.current);
    // Double-clic sur l'image ; sur la barre du haut, c'est le geste de la fenêtre (agrandir).
    const onDoubleClick = (e: MouseEvent) => {
      if (e.target instanceof Element && e.target.closest("[data-tauri-drag-region]")) return;
      toggle();
    };
    // Plein écran quitté autrement (bouton vert, geste macOS) : l'état suit la fenêtre.
    const syncFullscreen = () =>
      void win
        .isFullscreen()
        .then((on) => {
          fullscreen.current = on;
        })
        .catch(() => {});
    const stopResize = win.onResized(syncFullscreen);

    const wake = () => {
      setActive(true);
      if (idle.current) clearTimeout(idle.current);
      idle.current = setTimeout(() => setActive(false), IDLE_MS);
    };
    const onKey = (e: KeyboardEvent) => {
      const key = relayedKey(e);
      if (keyStaysInViewerWindow(key, fullscreen.current)) {
        e.preventDefault();
        if (e.type !== "keydown" || e.repeat) return;
        if (key.key === "Escape") setFullscreen(false);
        else toggle();
        return;
      }
      // Espace ne fait pas défiler la page, les raccourcis agissent dans la fenêtre principale.
      e.preventDefault();
      sendKeyToMain(key);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKey);
    window.addEventListener("dblclick", onDoubleClick);
    window.addEventListener("pointermove", wake);
    wake();
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKey);
      window.removeEventListener("dblclick", onDoubleClick);
      window.removeEventListener("pointermove", wake);
      if (idle.current) clearTimeout(idle.current);
      void stopResize.then((stop) => stop());
    };
  }, []);

  return (
    <main
      ref={mainRef}
      aria-label={t("viewer.detached.fullscreen")}
      className={`relative h-dvh w-screen select-none ${active ? "" : "cursor-none"} ${onWebview ? "bg-black" : ""}`}
    >
      {/* Image dessinée par la webview (0.5-G, Linux) : le moteur n'a pas de surface ici. */}
      {onWebview && <WebviewCanvas container={mainRef} />}
      {/* macOS : barre de titre transparente au-dessus de l'image, la fenêtre se déplace par ici. */}
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-8" />
      <div
        className={`absolute top-3 right-3 flex items-center gap-2 rounded-md bg-surface/90 p-1 pl-3 transition-opacity duration-(--dur-base) ease-(--ease-out) ${active ? "opacity-100" : "pointer-events-none opacity-0"}`}
      >
        <span className="text-2xs text-fg-muted">{t("viewer.detached.fullscreen")}</span>
        <Button
          variant="secondary"
          icon={AttachIcon}
          onClick={attachViewer}
          onDoubleClick={(e) => e.stopPropagation()}
        >
          {t("viewer.detached.attach")}
        </Button>
      </div>
    </main>
  );
}
