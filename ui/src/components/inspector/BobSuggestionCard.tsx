import { m } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "../../bindings";
import i18n from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { sourceSpan } from "../../project/clipTiming";
import { proposalStore } from "../../project/proposal";
import { DUR, EASE_OUT } from "../../styles/motion";
import { FLICKS_PER_SECOND } from "../../time";
import { AgentGlyph } from "../ai/AgentButton";
import { aiStatusesStore } from "../ai/models";
import { computeSilencePlan, silenceBusy, silenceDialog } from "../ai/silences";
import { Button } from "../ui/Button";
import { chooseBobSuggestion, type Speech, speechOf } from "./bobSuggestion";
import type { Selected } from "./PropField";

/** « Plus tard » : clips dont la suggestion est masquée pendant la session (jamais enregistré). */
const dismissedStore = createStore<ReadonlySet<string>>(new Set());

/**
 * Parole des transcripts déjà calculés, relus une fois par média (`get_transcript` lit le cache,
 * il ne transcrit rien). `undefined` = pas encore lu.
 */
const speechCache = new Map<string, Speech[] | null>();
const speechVersion = createStore(0);

function loadSpeech(media: string): void {
  if (speechCache.has(media)) return;
  speechCache.set(media, null);
  void commands
    .getTranscript(media)
    .then((transcript) => {
      speechCache.set(media, transcript ? speechOf(transcript.segments) : null);
      speechVersion.set((n) => n + 1);
    })
    .catch(() => speechCache.set(media, null));
}

/**
 * Carte de suggestion de Bob : discrète, teintée Bob, ignorable. « Voir » lance la suppression
 * des silences existante, qui PROPOSE (aperçu, Appliquer / Annuler) ; rien n'est appliqué ici.
 */
export function BobSuggestionCard({ selected }: { selected: Selected[] }) {
  const { t } = useTranslation();
  const statuses = useStore(aiStatusesStore);
  const dismissed = useStore(dismissedStore);
  const computing = useStore(silenceBusy);
  const proposing = useStore(proposalStore) !== null;
  const busy = computing || proposing;
  useStore(speechVersion);

  const withMedia = selected.flatMap(({ clip }) => {
    const media = mediaOf(clip);
    return media ? [{ clip, media }] : [];
  });
  const ready = withMedia.filter(({ media }) => statuses[media]?.state === "ready");
  const readyKey = ready.map((r) => r.media).join("|");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `readyKey` résume les médias transcrits
  useEffect(() => {
    for (const { media } of ready) loadSpeech(media);
  }, [readyKey]);

  const suggestion = chooseBobSuggestion({
    candidates: ready.map(({ clip, media }) => {
      const sourceIn = clip.source_in / FLICKS_PER_SECOND;
      return {
        clip: clip.id,
        sourceIn,
        sourceOut: sourceIn + sourceSpan(clip),
        speech: speechCache.get(media) ?? null,
      };
    }),
    dismissed,
    busy,
  });
  if (!suggestion) return null;

  const see = async () => {
    const params =
      silenceDialog.get().params ?? (await commands.defaultSilenceParams(i18n.language));
    await computeSilencePlan(params);
  };
  const later = () => dismissedStore.set((current) => new Set(current).add(suggestion.clip));

  return (
    <m.aside
      aria-label={t("inspector.bob.label")}
      initial={{ opacity: 0, y: 4 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: DUR.base, ease: EASE_OUT }}
      className="mb-6 flex flex-col gap-2.5 rounded-lg bg-bob-subtle p-3.5 shadow-[inset_0_0_0_1px_var(--color-bob-border)]"
    >
      <div className="flex items-center gap-2.5">
        <AgentGlyph state="idle" size="sm" />
        <h3 className="text-sm font-semibold text-fg">{t("inspector.bob.silences.title")}</h3>
      </div>
      <p className="text-2xs text-fg-muted">
        {t("inspector.bob.silences.body", { count: suggestion.count })}
      </p>
      <div className="flex items-center gap-1.5">
        <Button variant="secondary" onClick={() => void see()}>
          {t("inspector.bob.see")}
        </Button>
        <Button variant="ghost" onClick={later}>
          {t("inspector.bob.later")}
        </Button>
      </div>
    </m.aside>
  );
}
