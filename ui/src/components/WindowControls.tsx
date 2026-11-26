import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Icon,
  WindowCloseIcon,
  WindowMaximizeIcon,
  WindowMinimizeIcon,
  WindowRestoreIcon,
} from "./ui/icons";

/**
 * Boutons de fenêtre sous Windows : la barre de titre native est retirée
 * (`tauri.windows.conf.json`, `decorations: false`), la barre du haut tient lieu de barre de titre.
 * Placés dans l'angle, sur toute la hauteur de la barre, comme ceux de Windows 11.
 * Le Snap Layouts au survol d'Agrandir n'existe pas ici (Win+Z le remplace).
 */
export function WindowControls() {
  const { t } = useTranslation();
  const maximized = useMaximized();
  const win = getCurrentWindow();

  return (
    <div className="absolute top-0 right-0 flex h-10">
      <CaptionButton
        icon={WindowMinimizeIcon}
        label={t("topBar.minimize")}
        onClick={() => void win.minimize()}
      />
      <CaptionButton
        icon={maximized ? WindowRestoreIcon : WindowMaximizeIcon}
        label={maximized ? t("topBar.restore") : t("topBar.maximize")}
        onClick={() => void win.toggleMaximize()}
      />
      <CaptionButton
        icon={WindowCloseIcon}
        label={t("topBar.close")}
        close
        onClick={() => void win.close()}
      />
    </div>
  );
}

function CaptionButton({
  icon: Glyph,
  label,
  close = false,
  onClick,
}: {
  icon: Icon;
  label: string;
  close?: boolean;
  onClick: () => void;
}) {
  const hover = close
    ? "hover:bg-caption-close hover:text-accent-fg active:bg-caption-close-pressed"
    : "hover:bg-hover active:bg-pressed";
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={`inline-flex h-full w-[46px] items-center justify-center text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) ${hover}`}
    >
      <Glyph size={10} aria-hidden />
    </button>
  );
}

/** Suit l'état agrandi de la fenêtre (icône Agrandir ou Restaurer), y compris par Win+↑ ou le Snap. */
function useMaximized(): boolean {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const win = getCurrentWindow();
    const sync = () => void win.isMaximized().then(setMaximized);
    sync();
    const unlisten = win.onResized(sync);
    return () => void unlisten.then((stop) => stop());
  }, []);
  return maximized;
}
