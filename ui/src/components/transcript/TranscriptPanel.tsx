import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Transcript } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { useStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { openHitWithRange } from "../../project/source";
import { useProject, useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { aiStatusesStore, transcribe } from "../ai/models";
import { TranscribeStatus } from "../ai/TranscribeStatus";
import { baseName } from "../search/searchIndex";
import { Button } from "../ui/Button";
import { BobIcon } from "../ui/icons";

/**
 * Transcript d'un média : la liste de ses phrases ; cliquer une phrase ouvre le média à cet
 * endroit dans le moniteur source, points I/O posés dessus (comme un résultat de « Phrases »).
 * Les médias dont le son est sur la timeline sont proposés ; un média pas encore transcrit
 * ouvre la fenêtre « Transcrire ».
 */
export function TranscriptPanel() {
  const { t } = useTranslation();
  const project = useProject();
  const sequence = useSequence();
  const statuses = useStore(aiStatusesStore);
  const [chosen, setChosen] = useState<string | null>(null);
  const [transcript, setTranscript] = useState<Transcript | null>(null);

  const heard = useMemo(() => {
    const ids = new Set<string>();
    for (const track of sequence?.tracks ?? []) {
      if (track.kind !== "audio") continue;
      for (const clip of track.clips) {
        const media = mediaOf(clip);
        if (media) ids.add(media);
      }
    }
    return [...ids];
  }, [sequence]);
  const media =
    chosen && heard.includes(chosen)
      ? chosen
      : (heard.find((id) => statuses[id]?.state === "ready") ?? heard[0] ?? null);
  const state = media ? statuses[media]?.state : undefined;

  // Relu quand le transcript du média devient prêt (une retranscription le remplace).
  useEffect(() => {
    setTranscript(null);
    if (!media || state !== "ready") return;
    let cancelled = false;
    void commands
      .getTranscript(media)
      .then((found) => {
        if (!cancelled) setTranscript(found);
      })
      .catch(reportIpcError);
    return () => {
      cancelled = true;
    };
  }, [media, state]);

  if (!media) {
    return <p className="p-6 text-center text-sm text-fg-muted">{t("transcript.noMedia")}</p>;
  }
  const nameOf = (id: string) => baseName(project?.media.find((m) => m.id === id)?.path ?? id);
  const running = state === "running" || state === "pending";
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-border px-2">
        <select
          aria-label={t("transcript.media")}
          className="h-7 min-w-0 flex-1 field px-1.5 text-sm"
          value={media}
          onChange={(e) => setChosen(e.target.value)}
        >
          {heard.map((id) => (
            <option key={id} value={id}>
              {nameOf(id)}
            </option>
          ))}
        </select>
        {state !== "ready" && !running && (
          <Button variant="secondary" icon={BobIcon} onClick={() => void transcribe(media)}>
            {t("transcript.start")}
          </Button>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-1">
        {running && media ? (
          <TranscribeStatus media={media} />
        ) : state !== "ready" ? (
          <p className="p-4 text-center text-sm text-fg-muted">{t("transcript.empty")}</p>
        ) : (
          <ol aria-label={t("transcript.phrases")}>
            {transcript?.segments.map((segment) => (
              <li key={`${segment.start}-${segment.end}`}>
                <button
                  type="button"
                  className="flex w-full gap-2 rounded-sm px-2 py-1.5 text-left hover:bg-surface-raised"
                  onClick={() =>
                    openHitWithRange({
                      media,
                      start: secondsToFlicks(segment.start ?? 0),
                      end: secondsToFlicks(segment.end ?? 0),
                    })
                  }
                >
                  <span className="tabular shrink-0 text-2xs text-fg-muted">
                    {formatSeconds(segment.start ?? 0)}
                  </span>
                  <span className="text-sm text-fg">{segment.text}</span>
                </button>
              </li>
            ))}
          </ol>
        )}
      </div>
    </div>
  );
}

/** « 1:05 » : minutes et secondes, assez pour se repérer dans une phrase. */
function formatSeconds(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}
