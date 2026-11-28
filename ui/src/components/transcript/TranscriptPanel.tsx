import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Transcript } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { useStore } from "../../lib/store";
import { applyStyleCommand, captionStyleChoice } from "../../project/captionStyles";
import { captionTracks } from "../../project/captions";
import { mediaOf } from "../../project/clipSource";
import { run } from "../../project/dispatch";
import { openHitWithRange } from "../../project/source";
import { useProject, useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { captionsBusy, generateCaptions } from "../ai/captions";
import { aiStatusesStore, transcribe } from "../ai/models";
import { TranscribeStatus } from "../ai/TranscribeStatus";
import { CaptionStylePicker } from "../inspector/CaptionStylePicker";
import { baseName } from "../search/searchIndex";
import { Button } from "../ui/Button";
import { BobIcon, ChatIcon } from "../ui/icons";
import { Segmented } from "../ui/Segmented";
import { CaptionLines } from "./CaptionLines";
import { SubtitleFileActions } from "./SubtitleFileActions";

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
  const [view, setView] = useState<"transcript" | "captions">("transcript");
  const generating = useStore(captionsBusy);
  const choice = useStore(captionStyleChoice);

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

  // Sous-titres (0.6.3) : leurs lignes s'éditent ici, à côté de la transcription dont elles viennent.
  const hasCaptions = captionTracks(sequence).length > 0;
  const shown = hasCaptions ? view : "transcript";
  if (!media && !hasCaptions) {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <SubtitleFileActions className="shrink-0 border-b border-border px-2 py-1.5" />
        <p className="p-6 text-center text-sm text-fg-muted">{t("transcript.noMedia")}</p>
      </div>
    );
  }
  const nameOf = (id: string) => baseName(project?.media.find((m) => m.id === id)?.path ?? id);
  const running = state === "running" || state === "pending";
  const header = (
    <>
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-border px-2">
        {hasCaptions && (
          <Segmented
            label={t("captions.view")}
            value={shown}
            onChange={setView}
            options={[
              { value: "transcript", label: t("captions.transcript") },
              { value: "captions", label: t("captions.track") },
            ]}
          />
        )}
        {shown === "transcript" && media && (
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
        )}
        {shown === "transcript" && media && state !== "ready" && !running && (
          <Button variant="secondary" icon={BobIcon} onClick={() => void transcribe(media)}>
            {t("transcript.start")}
          </Button>
        )}
        {(shown === "captions" || state === "ready") && (
          <Button
            variant="secondary"
            icon={ChatIcon}
            disabled={generating}
            className="ml-auto"
            onClick={() => void generateCaptions().then(() => setView("captions"))}
          >
            {t(hasCaptions ? "captions.regenerate" : "captions.generate")}
          </Button>
        )}
      </div>
      <SubtitleFileActions className="shrink-0 border-b border-border px-2 py-1.5" />
    </>
  );
  const canGenerate = shown === "captions" || state === "ready";
  const picker = canGenerate ? (
    <div className="shrink-0 border-b border-border px-2 pt-2">
      <CaptionStylePicker
        active={choice}
        onPick={(id) => {
          captionStyleChoice.set(id);
          // Des sous-titres existent : le style leur est aussi appliqué (une étape d'annulation).
          if (shown === "captions" && sequence) {
            void run(
              "history.captionStyle",
              captionTracks(sequence).map((track) => applyStyleCommand(track, id, sequence)),
            );
          }
        }}
      />
    </div>
  ) : null;
  if (shown === "captions") {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        {header}
        {picker}
        <CaptionLines />
      </div>
    );
  }
  if (!media) {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        {header}
        <p className="p-6 text-center text-sm text-fg-muted">{t("transcript.noMedia")}</p>
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {header}
      {picker}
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
