import { type PointerEvent as ReactPointerEvent, useEffect } from "react";
import { commands, type Project, type Sequence, type TransitionKind } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { startPlanThumbs, type ThumbPlan } from "../../project/effectThumbs";
import { playheadStore, seekTo, setPlaying } from "../../project/playhead";
import {
  addTransition,
  type Cut,
  DEFAULT_TRANSITION_SECONDS,
  TRANSITION_KINDS,
  targetCut,
  transitionHoverStore,
} from "../../project/retouch";
import { activeSequence, projectStore, useSequence } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { transitionDragStore } from "../../state/transitionDrag";
import { loopPeriodMs, secondsToFlicks, snapToFrame } from "../../time";
import { DrawerTile } from "../ui/DrawerTile";
import { PlanThumb } from "../ui/PlanThumb";

/**
 * Panneau Transitions (V4, tiroir de la Scène en 0.6.1) : une vignette par transition, RENDUE PAR
 * LE MOTEUR à mi-chemin sur la coupe visée (celle d'un clic). On la GLISSE sur une coupe de la
 * timeline ou sur l'image (événements pointer, pas de drag & drop HTML5 : Tauri l'intercepte sous
 * Windows), ou on clique : elle va sur la coupe la plus proche de la tête de lecture. Tout passe
 * par `AddTransition` (annulable, et l'agent peut faire pareil).
 */
export function TransitionsPanel() {
  const sequence = useSequence();
  const disabled = !sequence;
  // Panneau fermé pendant un aperçu : la boucle s'arrête, la tête revient.
  useEffect(() => endTransitionPreview, []);
  // Pas de nouvelle planche pendant un aperçu au survol (il déplace la tête de lecture).
  useEffect(() => startPlanThumbs(transitionThumbPlan, () => preview !== null), []);
  return (
    <div className="grid min-h-0 flex-1 grid-cols-2 content-start gap-x-2.5 gap-y-3 overflow-y-auto px-panel pb-4">
      {TRANSITION_KINDS.map((kind) => (
        <TransitionTile key={kind} kind={kind} disabled={disabled} />
      ))}
    </div>
  );
}

const thumbId = (kind: TransitionKind) => `transition:${kind}`;

/**
 * Chaque transition posée sur la coupe visée (copie du projet), l'image rendue au milieu de la
 * transition, sur la coupe. Pas de coupe vidéo : pas de planche (vignettes schématiques).
 */
export function transitionThumbPlan(_: Project, sequence: Sequence): ThumbPlan {
  const cut = targetCut(sequence, selectionStore.get().clips, playheadStore.get().seconds);
  if (cut?.track.kind !== "video") return null;
  const duration = secondsToFlicks(snapToFrame(DEFAULT_TRANSITION_SECONDS, sequence.fps));
  const at = cut.right.timeline_start;
  return {
    key: `${cut.left.id}|${at}`,
    thumbs: TRANSITION_KINDS.map((kind) => ({
      id: thumbId(kind),
      variant: {
        commands: [
          {
            type: "AddTransition",
            id: "__thumb",
            clip: cut.left.id,
            kind,
            duration,
            direction: null,
            easing: null,
            with_audio: false,
          },
        ],
        times: [at],
      },
    })),
  };
}

/** Coupe visée maintenant : celle du clip sélectionné, sinon la plus proche de la tête. */
function currentCut(): Cut | null {
  const sequence = activeSequence(projectStore.get().project);
  return sequence
    ? targetCut(sequence, selectionStore.get().clips, playheadStore.get().seconds)
    : null;
}

/**
 * Aperçu au survol d'une vignette (direction.md, principe 5 ; audit P1-2) : la coupe visée
 * s'allume dans la timeline, puis, après un court arrêt du pointeur, le viewer joue la
 * transition en boucle (1 s avant la coupe, 2 s) sans rien écrire dans l'historique. En
 * quittant la vignette, la tête de lecture revient où elle était.
 */
const PREVIEW_DWELL_MS = 250;
/** Durée visée d'un tour, arrondie à un nombre entier d'images de la séquence (`loopPeriodMs`). */
const PREVIEW_LOOP_SECONDS = 2;
let preview: {
  dwell: ReturnType<typeof setTimeout>;
  loop: ReturnType<typeof setInterval> | null;
  restore: number | null;
} | null = null;

function startPreview(kind: TransitionKind): void {
  endTransitionPreview();
  const cut = currentCut();
  if (!cut) return;
  transitionHoverStore.set({ trackId: cut.track.id, at: cut.at });
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const state = {
    restore: null as number | null,
    loop: null as ReturnType<typeof setInterval> | null,
    dwell: setTimeout(() => {
      if (playheadStore.get().playing) return; // on ne coupe pas une lecture en cours
      state.restore = playheadStore.get().seconds;
      const from = snapToFrame(Math.max(0, cut.at - 1), sequence.fps);
      void commands
        .showInViewer({
          label: "",
          origin: "user",
          commands: [
            {
              type: "AddTransition",
              id: "__preview",
              clip: cut.left.id,
              kind: cut.track.kind === "audio" ? "crossfade" : kind,
              duration: secondsToFlicks(snapToFrame(DEFAULT_TRANSITION_SECONDS, sequence.fps)),
              direction: null,
              easing: null,
              with_audio: null,
            },
          ],
        })
        .catch(() => undefined);
      seekTo(from);
      setPlaying(true);
      state.loop = setInterval(
        () => seekTo(from),
        loopPeriodMs(sequence.fps, PREVIEW_LOOP_SECONDS),
      );
    }, PREVIEW_DWELL_MS),
  };
  preview = state;
}

export function endTransitionPreview(): void {
  transitionHoverStore.set(null);
  const current = preview;
  preview = null;
  if (!current) return;
  clearTimeout(current.dwell);
  if (current.loop) clearInterval(current.loop);
  if (current.restore != null) {
    setPlaying(false);
    void commands.showInViewer(null).catch(reportIpcError);
    seekTo(current.restore);
  }
}

function TransitionTile({ kind, disabled }: { kind: TransitionKind; disabled: boolean }) {
  const label = tk(`transitions.kinds.${kind}`);

  /** Clic : coupe du clip sélectionné, sinon la plus proche de la tête de lecture. */
  const applyNearest = () => {
    endTransitionPreview();
    const cut = currentCut();
    if (!cut) {
      notify("info", i18n.t("transitions.noCut"));
      return;
    }
    void addTransition(cut.left.id, cut.track.kind === "audio" ? "crossfade" : kind);
  };

  // Glisser vers la timeline : la position est publiée dans `transitionDragStore`, la timeline
  // montre la coupe visée et pose la transition au relâchement.
  const onPointerDown = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (disabled || e.button !== 0) return;
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    endTransitionPreview();
    const move = (ev: PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 5) return;
      dragging = true;
      document.body.style.cursor = "copy";
      transitionDragStore.set({ kind, x: ev.clientX, y: ev.clientY, dropped: false });
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      document.body.style.cursor = "";
      if (dragging) {
        transitionDragStore.set({ kind, x: ev.clientX, y: ev.clientY, dropped: true });
        transitionDragStore.set(null);
      } else {
        applyNearest();
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  return (
    <DrawerTile
      label={label}
      thumb={
        <PlanThumb
          id={thumbId(kind)}
          // Sans coupe vidéo à montrer : le schéma A → B de la transition.
          fallback={
            <span className={`transition-thumb block transition-${kind}`}>
              <span className="transition-a">A</span>
              <span className="transition-b">B</span>
              <span className="transition-veil" />
            </span>
          }
        />
      }
      disabled={disabled}
      onPointerDown={onPointerDown}
      onPointerEnter={() => !disabled && startPreview(kind)}
      onPointerLeave={endTransitionPreview}
      onFocus={() => !disabled && startPreview(kind)}
      onBlur={endTransitionPreview}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          applyNearest();
        }
      }}
    />
  );
}
