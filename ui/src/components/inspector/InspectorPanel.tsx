import { m } from "motion/react";
import { type RefObject, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { actionLabel, getAction } from "../../actions/registry";
import { bindingsStore, formatCombo, shortcutFor } from "../../actions/shortcuts";
import { paletteOpen } from "../../actions/useAppActions";
import type { Sequence } from "../../bindings";
import {
  focusInspectorSection,
  inspectorFocusRequest,
  useInspectorFocus,
} from "../../layout/inspectorFocus";

import { useStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { isGroup, parentGroup } from "../../project/groups";
import { takesMasks } from "../../project/masks";
import { quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import { useProject, useSequence } from "../../project/useProject";
import { useSelection } from "../../state/selection";
import { DUR, EASE_OUT } from "../../styles/motion";
import { Button } from "../ui/Button";
import { Section } from "../ui/Section";
import { AppliedStack } from "./AppliedStack";
import {
  type AppliedRow,
  appliedRows,
  type PinKind,
  pinAccepted,
  type RowSource,
} from "./appliedRows";
import { BehaviorsBlock } from "./BehaviorsBlock";
import { BobSuggestionCard } from "./BobSuggestionCard";
import { ClipHeader } from "./ClipHeader";
import { EffectsBlock } from "./EffectsBlock";
import { FrameBlock, SoundBlock } from "./FrameBlock";
import { GroupSection, LayoutItemSection } from "./GroupSection";
import { IntentRow } from "./IntentRow";
import { blocksFor, type FocusTarget, groupSelection, resolveFocus } from "./inspectorSections";
import { type IntentSubject, intentSuggestions } from "./intentSuggestions";
import { MasksBlock } from "./MasksBlock";
import { type Selected, useClipValues } from "./PropField";
import { StyleSection } from "./StyleSection";
import { TrackEffectsInspector } from "./TrackEffectsInspector";
import { TransitionInspector } from "./TransitionInspector";

const PINS: PinKind[] = ["fade", "speed"];

/**
 * Inspector (prototype Propriétés, audit du 2026-11-24) : « Dis-le, puis touche-le ». En tête le
 * clip (vignette, nom lisible, fichier), puis « Que veux-tu changer ? » (Bob), le style d'un
 * texte, le cadre compact ou le son, et la pile « Appliqué » : une ligne par chose qui modifie
 * le clip, rien pour le reste. `focusInspectorSection` ouvre la bonne ligne (ou le menu Ajouter).
 */
export function InspectorPanel() {
  const { t } = useTranslation();
  const sequence = useSequence();
  const selection = useSelection();

  const selected: Selected[] = useMemo(() => {
    if (!sequence) return [];
    return sequence.tracks.flatMap((track) =>
      track.clips.filter((c) => selection.clips.includes(c.id)).map((clip) => ({ clip, track })),
    );
  }, [sequence, selection.clips]);

  // Une transition sélectionnée (V4) : ses réglages à la place de ceux d'un clip.
  if (sequence && selection.transition) {
    return (
      <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-panel py-panel">
        <TransitionInspector id={selection.transition} sequence={sequence} />
      </div>
    );
  }

  // Effets d'une piste (0.6-F), ouverts depuis son en-tête.
  const track = sequence?.tracks.find((t) => t.id === selection.track && t.kind === "video");
  if (sequence && track && selected.length === 0) {
    return <TrackEffectsInspector key={track.id} track={track} sequence={sequence} />;
  }

  if (!sequence || selected.length === 0) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-1.5 p-8 text-center">
        <p className="text-sm text-fg-muted">{t("inspector.empty")}</p>
        <UsefulShortcuts />
        {sequence && (
          <p className="tabular text-2xs text-fg-subtle">
            {t("inspector.sequence", {
              width: sequence.width,
              height: sequence.height,
              fps: Math.round((sequence.fps.num / sequence.fps.den) * 100) / 100,
            })}
          </p>
        )}
      </div>
    );
  }

  return (
    <ClipInspector
      key={selected.map((s) => s.clip.id).join("|")}
      selected={selected}
      sequence={sequence}
    />
  );
}

/** L'Inspector d'une sélection ; remonté à chaque nouvelle sélection (lignes ouvertes oubliées). */
function ClipInspector({ selected, sequence }: { selected: Selected[]; sequence: Sequence }) {
  const { t } = useTranslation();
  const project = useProject();
  const scroller = useRef<HTMLDivElement>(null);
  // Nouvelle sélection : on repart du haut (en-tête visible), sauf si une demande de focus attend
  // (elle placera elle-même la vue). Les parents aussi : un ancien `scrollIntoView` a pu les décaler.
  useLayoutEffect(() => {
    const focus = inspectorFocusRequest();
    if (focus && focus.nonce !== lastHandled) return;
    for (let node: HTMLElement | null = scroller.current; node; node = node.parentElement) {
      if (node.scrollTop !== 0) node.scrollTop = 0;
    }
  }, []);
  // Pendant la lecture, l'Inspector se rend 10 fois par seconde (pas à chaque image d'écran).
  const seconds = usePlayheadSelector((state) => quantizedSeconds(state, 10));
  const values = useClipValues(selected, seconds, sequence);
  const [pinned, setPinned] = useState<PinKind[]>([]);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [addOpen, setAddOpen] = useState(false);

  const groups = groupSelection(selected);
  const blocks = blocksFor(selected);
  const context = { values, seconds, fps: sequence.fps };
  const sources: RowSource[] = selected.map(({ clip, track }) => ({ clip, track }));
  const rows = appliedRows(sources, {
    single: groups.single,
    pinned,
  });
  const pinnable = PINS.filter((kind) => sources.some((s) => pinAccepted(kind, s)));
  const suggestions = intentSuggestions({
    subject: subjectOf(selected, project?.media ?? []),
    hasAudio:
      groups.audios.length > 0 ||
      sources.some((s) => {
        const media = mediaOf(s.clip);
        return (project?.media.find((a) => a.id === media)?.info?.audio_streams ?? 0) > 0;
      }),
    multiple: !groups.single,
    voiceCleaned: sources.some((s) => (s.clip.props.clean_voice ?? 0) > 0),
    rows,
  });

  const toggle = (id: string) =>
    setOpen((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const pin = (kind: PinKind) => {
    setPinned((current) => (current.includes(kind) ? current : [...current, kind]));
    const existing = rows.find((r) => r.kind === kind);
    const id = existing?.id ?? pendingId(kind, sources, groups.single);
    if (id) setOpen((current) => new Set(current).add(id));
  };

  const flash = useFocusRequests(scroller, { blocks, rows, pinnable }, (target) => {
    if (target.type === "row") setOpen((current) => new Set(current).add(target.id));
    else if (target.type === "pin") pin(target.kind);
    else if (target.type === "add") setAddOpen(true);
  });

  return (
    <div
      ref={scroller}
      className="relative isolate min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-panel py-panel"
    >
      {flash && (
        // Sous le contenu (`-z-10` dans le contexte `isolate`) : seul le fond se teinte.
        <m.span
          key={flash.nonce}
          aria-hidden
          className="pointer-events-none absolute inset-x-3 -z-10 rounded-md bg-accent-subtle"
          style={{ top: flash.top, height: flash.height }}
          initial={{ opacity: 1 }}
          animate={{ opacity: 0 }}
          transition={{ duration: DUR.slow, delay: 0.4, ease: EASE_OUT }}
        />
      )}
      <ClipHeader selected={selected} single={groups.single} />
      <IntentRow suggestions={suggestions} />
      <BobSuggestionCard selected={selected} />
      {/* Groupe (0.6-G) : son autolayout et son fond ; enfant d'un groupe rangé : sa place. */}
      {groups.single && groups.videos[0] && isGroup(groups.videos[0].clip) && (
        <Section id="inspector.group" title={t("group.autoLayout")}>
          <GroupSection target={groups.videos[0]} context={context} />
        </Section>
      )}
      {groups.single && groups.videos[0] && layoutParent(sequence, groups.videos[0].clip) && (
        <Section id="inspector.layoutItem" title={t("group.item")}>
          <LayoutItemSection clip={groups.videos[0].clip} />
        </Section>
      )}
      {blocks.includes("style") && (
        <StyleSection groups={groups} sequence={sequence} context={context} />
      )}
      {blocks.includes("frame") && (
        <FrameBlock groups={groups} sequence={sequence} context={context} selected={selected} />
      )}
      {/* Pile d'effets (0.5) : un seul clip image à la fois ; plusieurs, par le panneau Effets. Ni
          nul ni caméra : ils n'ont pas de pixels. */}
      {groups.videos.length === 1 &&
        groups.videos[0] &&
        groups.videos[0].clip.source.type !== "null" &&
        groups.videos[0].clip.source.type !== "camera" && (
          <EffectsBlock
            owner={{ type: "clip", clip: groups.videos[0].clip }}
            target={groups.videos[0]}
            context={context}
            keyframes={groups.single}
          />
        )}
      {/* Masques (0.6) : un seul clip qui a des pixels, ou un calque d'effets. */}
      {groups.videos.length === 1 && groups.videos[0] && takesMasks(groups.videos[0].clip) && (
        <MasksBlock target={groups.videos[0]} context={context} keyframes={groups.single} />
      )}
      {/* Comportements (0.6) : un seul clip image à la fois, pas un calque d'effets. */}
      {groups.videos.length === 1 &&
        groups.videos[0] &&
        groups.videos[0].clip.source.type !== "adjustment" && (
          <BehaviorsBlock target={groups.videos[0]} context={context} keyframes={groups.single} />
        )}
      {blocks.includes("sound") && (
        <SoundBlock
          groups={groups}
          sequence={sequence}
          context={context}
          selected={selected}
          withClipFields={!blocks.includes("frame")}
        />
      )}
      <AppliedStack
        rows={rows}
        selected={selected}
        groups={groups}
        sequence={sequence}
        context={context}
        open={open}
        onToggle={toggle}
        addOpen={addOpen}
        onAddOpen={setAddOpen}
        onPin={pin}
      />
    </div>
  );
}

/** Id de la ligne en attente que `appliedRows` créera pour `kind` (même règle). */
function pendingId(kind: PinKind, sources: RowSource[], single: boolean): string | null {
  const accepted = sources.filter((s) => pinAccepted(kind, s));
  const first = accepted[0];
  if (!first) return null;
  return `${kind}:${!single && sources.length > 1 ? "*" : first.clip.id}`;
}

/** Ce que Bob verra comme sujet : la nature du clip choisi (ou de la vidéo d'un couple lié). */
function subjectOf(
  selected: Selected[],
  media: { id: string; info?: { kind: string } | null }[],
): IntentSubject {
  const main = selected.find((s) => s.track.kind !== "audio") ?? selected[0];
  if (!main) return "other";
  const source = main.clip.source;
  if (main.track.kind === "audio") return "audio";
  switch (source.type) {
    case "media": {
      const kind = media.find((a) => a.id === source.id)?.info?.kind;
      return kind === "image" ? "image" : kind === "audio" ? "audio" : "video";
    }
    case "text":
      return "text";
    default:
      return "other";
  }
}

type Flash = { nonce: number; top: number; height: number };

/** Dernière demande traitée (survit au remontage de l'Inspector à chaque sélection). */
let lastHandled = 0;

/**
 * Suit `focusInspectorSection` : un nom courant (`fade`, `volume`, `speed`…) est traduit vers
 * ce qui porte le réglage pour la sélection (bloc, ligne de la pile, ligne à faire apparaître,
 * menu Ajouter), puis l'élément défile à l'écran et se teinte un instant.
 */
function useFocusRequests(
  scroller: RefObject<HTMLDivElement | null>,
  context: { blocks: ReturnType<typeof blocksFor>; rows: AppliedRow[]; pinnable: PinKind[] },
  apply: (target: FocusTarget) => void,
): Flash | null {
  const focus = useInspectorFocus();
  const [flash, setFlash] = useState<Flash | null>(null);
  const latest = useRef({ context, apply });
  latest.current = { context, apply };

  const nonce = focus?.nonce ?? null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: seule une nouvelle demande déclenche
  useEffect(() => {
    if (!focus || nonce === null || nonce === lastHandled) return;
    lastHandled = nonce;
    const target = resolveFocus(focus.sectionId, latest.current.context);
    if (!target) return;
    if (target.type === "section" && target.id !== focus.sectionId) {
      // Une `Section` repliable ne connaît que son id exact : on redemande avec le bon.
      focusInspectorSection(target.id);
      return;
    }
    latest.current.apply(target);
    // Après le rendu où la ligne s'est ouverte (ou est apparue), pour mesurer sa hauteur.
    const frame = requestAnimationFrame(() => {
      const box = scroller.current;
      const selector =
        target.type === "section"
          ? `[data-section="${CSS.escape(target.id)}"]`
          : target.type === "row"
            ? `[data-row="${CSS.escape(target.id)}"]`
            : target.type === "pin"
              ? `[data-row^="${CSS.escape(`${target.kind}:`)}"]`
              : "[data-add-menu]";
      const element = box?.querySelector<HTMLElement>(selector);
      if (!box || !element) return;
      const top =
        element.getBoundingClientRect().top - box.getBoundingClientRect().top + box.scrollTop;
      // Défilement DANS l'Inspector seulement : `scrollIntoView` faisait aussi défiler ses parents.
      if (top < box.scrollTop) box.scrollTop = top;
      else if (top + element.offsetHeight > box.scrollTop + box.clientHeight)
        box.scrollTop = Math.min(top, top + element.offsetHeight - box.clientHeight);
      setFlash({ nonce, top, height: element.offsetHeight });
    });
    return () => cancelAnimationFrame(frame);
  }, [nonce]);

  return flash;
}

/** Inspector sans sélection (V9) : quelques raccourcis utiles, puis la palette pour le reste. */
const USEFUL_SHORTCUTS = ["playback.toggle", "timeline.cut", "edit.undo"];

function UsefulShortcuts() {
  const { t } = useTranslation();
  useStore(bindingsStore);
  return (
    <div className="mt-4 flex w-full max-w-56 flex-col gap-1.5">
      {USEFUL_SHORTCUTS.map((id) => {
        const action = getAction(id);
        const combo = shortcutFor(id);
        if (!action || !combo) return null;
        return (
          <p key={id} className="flex items-center justify-between gap-3 text-2xs text-fg-muted">
            <span className="truncate">{actionLabel(action)}</span>
            <kbd className="kbd">{formatCombo(combo)}</kbd>
          </p>
        );
      })}
      <Button variant="ghost" className="mt-1 self-center" onClick={() => paletteOpen.set(true)}>
        {t("inspector.allCommands", { combo: formatCombo("mod+k") })}
      </Button>
    </div>
  );
}

/** Le groupe RANGÉ qui contient ce clip (0.6-G), sinon `null`. */
function layoutParent(sequence: Sequence, clip: Selected["clip"]) {
  const group = parentGroup(sequence, clip);
  return group?.source.layout ? group : null;
}
