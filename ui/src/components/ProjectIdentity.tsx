import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Flicks } from "../bindings";
import { createStore, useStore } from "../lib/store";
import { decodeBase64 } from "../project/mediaAssets";
import { sequenceEnd } from "../project/placement";
import { coverFrame, lengthParts, sinceEdit } from "../project/projectSummary";
import { projectStore, useSequence } from "../project/useProject";
import { flicksToSeconds } from "../time";
import { FilmIcon } from "./ui/icons";

/**
 * Identité du projet en tête de la barre du haut (ambiance personnelle du 2026-11-24) : sa
 * couverture (image du premier clip vidéo), arrondie avec une ombre chaude, et une ligne
 * « Modifié il y a 2 min · 3 min 04 ». Le nom et le menu restent dans `TopBar`.
 */

/** Heure de la dernière modification du projet ouvert, dans cette session (`null` = aucune). */
const lastEditStore = createStore<number | null>(null);
let watching = false;

function watchEdits(): void {
  if (watching) return;
  watching = true;
  let previous = projectStore.get();
  projectStore.subscribe(() => {
    const next = projectStore.get();
    // Autre projet (ouvert, nouveau) : on repart de zéro.
    if (next.status?.file !== previous.status?.file || next.project?.id !== previous.project?.id)
      lastEditStore.set(null);
    else if (next.project !== previous.project && next.status?.dirty) lastEditStore.set(Date.now());
    previous = next;
  });
}

/** Vignettes déjà calculées (URL de données), par média et instant. */
const covers = new Map<string, string | null>();

async function loadCover(media: string, time: Flicks): Promise<string | null> {
  const thumb = await commands.getThumbnail(media, time, 96);
  if (!thumb) return null;
  const canvas = document.createElement("canvas");
  canvas.width = thumb.width;
  canvas.height = thumb.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  ctx.putImageData(new ImageData(decodeBase64(thumb.rgba_base64), thumb.width, thumb.height), 0, 0);
  return canvas.toDataURL("image/jpeg", 0.8);
}

function useCover(): string | null {
  const frame = coverFrame(useSequence());
  const media = frame?.media ?? null;
  const time = frame?.time ?? 0;
  const [url, setUrl] = useState<string | null>(() =>
    media ? (covers.get(`${media}@${time}`) ?? null) : null,
  );
  useEffect(() => {
    if (!media) {
      setUrl(null);
      return;
    }
    const key = `${media}@${time}`;
    if (covers.has(key)) {
      setUrl(covers.get(key) ?? null);
      return;
    }
    let live = true;
    loadCover(media, time)
      .catch(() => null)
      .then((next) => {
        covers.set(key, next);
        if (live) setUrl(next);
      });
    return () => {
      live = false;
    };
  }, [media, time]);
  return url;
}

/** Couverture du projet : la vignette, ou une tuile chaude avec une pellicule s'il n'y en a pas. */
export function ProjectCover() {
  const url = useCover();
  return (
    <span className="relative flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-md bg-surface-raised text-fg-muted shadow-[var(--shadow-cover)]">
      {url ? (
        <img src={url} alt="" draggable={false} className="size-full object-cover" />
      ) : (
        <FilmIcon size={16} aria-hidden />
      )}
    </span>
  );
}

/** « Modifié il y a 2 min · 3 min 04 », relu toutes les 30 s. */
export function ProjectMeta() {
  const { t, i18n } = useTranslation();
  watchEdits();
  const editedAt = useStore(lastEditStore);
  const sequence = useSequence();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  // Une modification remet l'horloge à l'heure tout de suite.
  useEffect(() => {
    if (editedAt !== null) setNow(Date.now());
  }, [editedAt]);

  const parts: string[] = [];
  if (editedAt !== null) {
    const since = sinceEdit(editedAt, now);
    parts.push(
      since
        ? t("topbar.edited", {
            when: new Intl.RelativeTimeFormat(i18n.language, { style: "short" }).format(
              since.value,
              since.unit,
            ),
          })
        : t("topbar.editedNow"),
    );
  }
  const seconds = sequence ? flicksToSeconds(sequenceEnd(sequence)) : 0;
  if (seconds > 0) {
    const length = lengthParts(seconds);
    parts.push(
      length.key === "hours"
        ? t("topbar.lengthHours", { h: length.h, m: length.m })
        : length.key === "minutes"
          ? t("topbar.lengthMinutes", { m: length.m, s: length.s })
          : t("topbar.lengthSeconds", { s: length.s }),
    );
  }
  if (parts.length === 0) return null;
  return <span className="tabular truncate text-2xs text-fg-muted">{parts.join(" · ")}</span>;
}
