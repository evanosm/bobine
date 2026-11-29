import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import { startPlanThumbs } from "../../project/effectThumbs";
import { playheadStore } from "../../project/playhead";
import { useSequence } from "../../project/useProject";
import type { GraphicItem } from "../../state/graphicDrag";
import { captionsBusy, generateCaptions } from "../ai/captions";
import { importSubtitles } from "../ai/subtitleFiles";
import { Button } from "../ui/Button";
import { DrawerTile } from "../ui/DrawerTile";
import { ChatIcon } from "../ui/icons";
import { PlanThumb } from "../ui/PlanThumb";
import { Segmented } from "../ui/Segmented";
import { useGraphicDrag } from "./graphicDrag";
import { addGroupPreset, addShape, addText, importFonts } from "./textActions";
import {
  SHAPE_TILES,
  TEXT_CATEGORIES,
  TEXT_TILES,
  type TextCategory,
  type TextTile,
  textThumbPlan,
} from "./textTiles";

/** Catégorie affichée, gardée d'une ouverture du tiroir à l'autre (pas sauvegardée). */
const categoryStore = createStore<TextCategory>("titles");

/** Ouvre une catégorie du tiroir Texte (captures, `VITE_CAPTURE_OPEN=text:<catégorie>`). */
export function showTextCategory(category: TextCategory): void {
  categoryStore.set(category);
}

/**
 * Onglet Formes (séparé du tiroir Texte le 2026-11-29) : les formes en vignettes rendues par le
 * moteur, mêmes gestes que les textes (clic à la tête de lecture, glissé où on lâche).
 */
export function ShapesPanel() {
  const sequence = useSequence();
  useEffect(
    () =>
      startPlanThumbs((project, seq) =>
        textThumbPlan(SHAPE_TILES, project, seq, playheadStore.get().seconds),
      ),
    [],
  );
  return (
    <div className="grid min-h-0 flex-1 grid-cols-2 content-start gap-x-2.5 gap-y-3 overflow-y-auto px-panel pb-4">
      {SHAPE_TILES.map((tile) => (
        <TextTileButton key={tile.id} tile={tile} disabled={!sequence} />
      ))}
    </div>
  );
}

/**
 * Tiroir Texte (V3, Scène 0.6.1) : titres, sous-titres et titres animés en vignettes
 * RENDUES PAR LE MOTEUR sur l'image sous la tête de lecture (`textThumbPlan`), le nom dessous.
 * Un clic pose à la tête de lecture, un glissé où on lâche (image ou timeline). Tout passe par
 * `dispatch` (annulable, et l'agent peut faire pareil avec `AddTextClip`).
 */
export function TextPanel() {
  const { t } = useTranslation();
  const sequence = useSequence();
  const category = useStore(categoryStore);
  const tiles = TEXT_TILES[category];
  const disabled = !sequence;
  const generating = useStore(captionsBusy);
  useEffect(
    () =>
      startPlanThumbs((project, seq) =>
        textThumbPlan(tiles, project, seq, playheadStore.get().seconds),
      ),
    [tiles],
  );
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 px-panel pb-3">
        <Segmented
          label={t("text.categories.label")}
          value={category}
          onChange={(value) => categoryStore.set(value)}
          options={TEXT_CATEGORIES.map((value) => ({
            value,
            label: tk(`text.categories.${value}`),
          }))}
        />
      </div>
      <div className="grid min-h-0 flex-1 grid-cols-2 content-start gap-x-2.5 gap-y-3 overflow-y-auto px-panel pb-4">
        {tiles.map((tile) => (
          <TextTileButton key={tile.id} tile={tile} disabled={disabled} />
        ))}
        {category === "subtitles" && (
          // 0.6.3 : les sous-titres calés sur les mots, depuis la transcription du montage.
          <Button
            variant="secondary"
            icon={ChatIcon}
            disabled={disabled || generating}
            className="col-span-2 mt-1 justify-self-start"
            onClick={() => void generateCaptions()}
          >
            {t("captions.generate")}
          </Button>
        )}
        {category === "subtitles" && (
          <Button
            variant="secondary"
            disabled={disabled}
            className="col-span-2 justify-self-start"
            onClick={() => void importSubtitles()}
          >
            {t("captions.files.import")}
          </Button>
        )}
        {category === "titles" && (
          <Button
            variant="secondary"
            disabled={disabled}
            className="col-span-2 mt-1 justify-self-start"
            onClick={() => void importFonts()}
          >
            {t("text.fonts.import")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Nom d'une vignette, dans la langue de l'interface. */
function labelOf(tile: TextTile): string {
  if (tile.type === "shape") return tk(`shape.kinds.${tile.kind}`);
  if (tile.type === "group") return tk(`group.presets.${tile.preset}`);
  if (tile.animation) return tk(`textAnimators.presets.${tile.animation}`);
  return tk(`text.templates.${tile.template ?? "plain"}`);
}

/** Ce qu'un glissé emporte ; un groupe se pose seulement au clic (à la tête de lecture). */
function itemOf(tile: TextTile): GraphicItem | null {
  if (tile.type === "shape") return { type: "shape", kind: tile.kind };
  if (tile.type === "text")
    return {
      type: "text",
      ...(tile.template ? { template: tile.template } : {}),
      ...(tile.animation ? { animation: tile.animation } : {}),
    };
  return null;
}

function apply(tile: TextTile): void {
  if (tile.type === "shape") void addShape(tile.kind);
  else if (tile.type === "group") void addGroupPreset(tile.preset);
  else addText(tile.template, undefined, tile.animation);
}

/** Vignette cliquable (pose à la tête de lecture) et glissable (pose où on lâche). */
function TextTileButton({ tile, disabled }: { tile: TextTile; disabled: boolean }) {
  const item = itemOf(tile);
  const onClick = () => apply(tile);
  const drag = useGraphicDrag(item ?? { type: "text" }, onClick, disabled || item === null);
  return (
    <DrawerTile
      label={labelOf(tile)}
      thumb={<PlanThumb id={tile.id} />}
      disabled={disabled}
      onPointerDown={item ? drag : undefined}
      onClick={item ? undefined : onClick}
      // Le clic au clavier (Entrée) ne passe pas par le pointeur.
      onKeyDown={(e) => {
        if (item && e.key === "Enter" && !disabled) {
          e.preventDefault();
          onClick();
        }
      }}
    />
  );
}
