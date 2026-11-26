import { type RefObject, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  addFolderWithDialog,
  browserStore,
  libraryPlaceStore,
  placeById,
} from "../../browser/store";
import { fileDragStore } from "../../browser/useFiles";
import { useStore } from "../../lib/store";
import { osDragStore } from "../../state/osDrop";
import { Button } from "../ui/Button";
import { FolderAddIcon } from "../ui/icons";
import { BrowserContent } from "./BrowserContent";
import { PlacePicker, PlacesColumn } from "./Places";

/**
 * Panneau Fichiers (0.3, accès rapides) : à gauche les emplacements (accès rapides, disques et
 * clés USB détectés, dossiers standards), à droite le contenu. Étroit (bibliothèque), la
 * colonne devient un menu. Un dossier glissé depuis l'OS sur le panneau devient un accès rapide
 * (`data-browser-drop`, traité par `App.tsx`).
 */
export function FilesPanel() {
  const { t } = useTranslation();
  const { places } = useStore(browserStore);
  const chosen = useStore(libraryPlaceStore);
  const place =
    placeById(chosen) ??
    places.find((p) => p.kind === "quick_access" && p.state === "available") ??
    undefined;
  const ref = useRef<HTMLDivElement>(null);
  const osHover = useOsFolderHover(ref);

  return (
    <div ref={ref} data-browser-drop className="@container relative flex min-h-0 min-w-0 flex-1">
      <PlacesColumn
        current={place?.id ?? null}
        onChoose={(id) => libraryPlaceStore.set(id)}
        className="hidden @[560px]:flex"
      />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <PlacePicker
          current={place}
          onChoose={(id) => libraryPlaceStore.set(id)}
          className="@[560px]:hidden"
        />
        {place ? (
          <BrowserContent key={place.id} place={place} instance="files" />
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
            <p className="text-md text-fg">{t("browser.empty.title")}</p>
            <p className="max-w-64 text-sm text-fg-muted">{t("browser.empty.hint")}</p>
            <Button
              variant="primary"
              icon={FolderAddIcon}
              onClick={() => void addFolderWithDialog()}
            >
              {t("browser.addFolder")}
            </Button>
          </div>
        )}
      </div>
      {osHover && (
        <div
          aria-hidden
          className="pointer-events-none absolute inset-1 flex items-center justify-center rounded-md border-2 border-dashed border-accent bg-accent/10 text-sm font-medium text-fg"
        >
          {t("browser.dropFolder")}
        </div>
      )}
    </div>
  );
}

/** Un fichier ou dossier de l'OS survole-t-il le panneau ? */
function useOsFolderHover(ref: RefObject<HTMLDivElement | null>): boolean {
  const [inside, setInside] = useState(false);
  useEffect(
    () =>
      osDragStore.subscribe(() => {
        const hover = osDragStore.get();
        const box = ref.current?.getBoundingClientRect();
        // Un glisser venu du panneau lui-même (fichiers vers la timeline) ne compte pas.
        const fromOs = !!hover && fileDragStore.get() === null;
        setInside(
          fromOs &&
            !!box &&
            !!hover &&
            hover.x >= box.left &&
            hover.x <= box.right &&
            hover.y >= box.top &&
            hover.y <= box.bottom,
        );
      }),
    [ref],
  );
  return inside;
}
