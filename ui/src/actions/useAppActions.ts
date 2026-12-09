import { commands } from "../bindings";
import { accountStore, openAccount } from "../components/account/account";
import { feedbackDialogOpen } from "../components/account/FeedbackDialog";
import { agentDraft, aiSettingsOpen } from "../components/ai/agent";
import { captionsBusy, generateCaptions } from "../components/ai/captions";
import { transcribe } from "../components/ai/models";
import { canReframe, reframeSelection } from "../components/ai/reframe";
import { openSilenceRemoval, silenceBusy } from "../components/ai/silences";
import { canTrackRegion, startTrackRegion } from "../components/ai/trackRegion";
import { applyBrandKit } from "../components/brandkit/brandKit";
import { compositionDialogStore } from "../components/composition/CompositionDialog";
import { deleteSequenceStore } from "../components/composition/DeleteSequenceDialog";
import { toggleExport } from "../components/export/exportSession";
import { celebrationEnabled, setCelebrationEnabled } from "../components/export/exportStore";
import { helpDialogStore } from "../components/help/helpStore";
import { addTransformKeys, canAddTransformKeys } from "../components/keyframes/transformKeys";
import { openSettings } from "../components/settings/settingsStore";
import { shareWithDialog } from "../components/share/share";
import { duckUnderVoice } from "../components/sound/ducking";
import { addShape, addText, importFonts } from "../components/text/textActions";
import { openSpeedMenu } from "../components/timeline/ContextBar";
import { fitView } from "../components/timeline/geometry";
import { openPasteAttributes } from "../components/timeline/PasteAttributesDialog";
import { speedRampStore } from "../components/timeline/speedRamp";
import { settleMode, timelineMode, toggleTimelineMode } from "../components/timeline/timelineMode";
import {
  animateView,
  setTool,
  timelineStore,
  toggleExpanded,
  zoomAtPlayhead,
} from "../components/timeline/viewState";
import {
  checkForUpdates,
  toggleAutoCheck,
  toggleBetaChannel,
  updateSettingsStore,
} from "../components/updates/updates";
import { chooseTool, penStore, togglePenTool } from "../components/viewer/pen";
import {
  PLAYBACK_QUALITIES,
  playbackQuality,
  setPlaybackQuality,
} from "../components/viewer/playbackQuality";
import { setViewerZoom, stepViewerZoom } from "../components/viewer/viewerView";
import { viewerWindowActions } from "../components/viewer/viewerWindow";
import { browseMarketplace, chooseAndInspect, openExtensions } from "../extensions/extensions";
import i18n, { LANGUAGES, type Language, setLanguage } from "../i18n";
import { openInspectorAt } from "../layout/inspectorFocus";
import {
  activeChrome,
  customizeStore,
  exitMaximized,
  hasMaximizedPanel,
  layoutStore,
  maximizedStore,
  setAgentCollapsed,
  switchWorkspace,
  toggleLibrary,
  toggleMaximized,
} from "../layout/store";
import { resetLayoutUndoable } from "../layout/undoable";
import { WORKSPACES } from "../layout/workspaces";
import { notify } from "../lib/notifications";
import { createStore, newId } from "../lib/store";
import { panelActions } from "../panels/actions";
import { PANELS } from "../panels/registry";
import { blurFill } from "../project/blurFill";
import { addCameraCommands } from "../project/camera";
import { nextSequenceName } from "../project/compositions";
import { redo, run, undo } from "../project/dispatch";
import * as editing from "../project/editing";
import { addEffectLayerCommands } from "../project/effectLayers";
import { askNewProject, openProjectDialog, saveProject, showHome } from "../project/files";
import {
  childrenOf,
  findClip,
  groupable,
  groupCommands,
  isGroup,
  parentGroup,
  ungroupCommands,
} from "../project/groups";
import {
  importFolderWithDialog,
  importMontageWithDialog,
  importWithDialog,
} from "../project/importFiles";
import * as keyframes from "../project/keyframes";
import { applyLayout, canApplyLayout, LAYOUTS } from "../project/layouts";
import { maskTarget } from "../project/masks";
import { nextShapeTool, SHAPE_TOOLS, type ViewerTool, viewerToolStore } from "../project/maskTools";
import { nudgeLayers } from "../project/nudgeLayer";
import { addNullCommands, frameAt } from "../project/parenting";
import { sequenceEnd } from "../project/placement";
import { playheadStore, seekTo, togglePlayback } from "../project/playhead";
import { loopStore, playRange, toggleLoop } from "../project/rangePlay";
import * as retouch from "../project/retouch";
import { SHAPE_KINDS } from "../project/shapes";
import { setKHeld, shuttle, shuttleAt, shuttleStop } from "../project/shuttle";
import {
  closeSource,
  hovering,
  markSource,
  placeRange,
  sourceStore,
  toggleRange,
  viewerDurationSeconds,
  viewerRate,
} from "../project/source";
import { canDecomposeSelection, decomposeSelectedSvg } from "../project/svgLayers";
import { activeSequence, projectStore } from "../project/useProject";
import { pref, usePref } from "../settings/prefs";
import { clipboardStore, selectClips, selectionStore, selectTrack } from "../state/selection";
import { setTheme, themeStore } from "../styles/theme";
import { flicksToSeconds, secondsToFrame } from "../time";
import { type Action, useActions } from "./registry";

/** Palette de commandes ouverte (Ctrl/Cmd+K). */
export const paletteOpen = createStore(false);
/** Recherche déjà tapée à l'ouverture de la palette (captures : `VITE_CAPTURE_OPEN=palette:<texte>`). */
export const paletteSeed = createStore("");

function sequence() {
  return activeSequence(projectStore.get().project);
}

function hasClips(): boolean {
  return selectionStore.get().clips.length > 0;
}

/** Premier clip média choisi qui a une vitesse à régler (pas un arrêt sur image). */
function speedRampClip(): string | null {
  const seq = sequence();
  if (!seq) return null;
  for (const id of selectionStore.get().clips) {
    const clip = findClip(seq, id);
    if (clip?.source.type === "media" && clip.props.speed?.type !== "freeze") return clip.id;
  }
  return null;
}

/** Courbe de vitesse sur le clip (UX-2) : ouverte en mode Pistes, refermée si déjà ouverte. */
function toggleSpeedRamp(): void {
  const id = speedRampClip();
  if (!id || speedRampStore.get() === id) {
    speedRampStore.set(null);
    return;
  }
  if (timelineMode() === "band") settleMode("tracks");
  speedRampStore.set(id);
}

/** Objet nul (0.5) à la tête de lecture, puis sélectionné : ses poignées apparaissent au viewer. */
async function addNullAtPlayhead(): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const made = addNullCommands(project, frameAt(project, playheadStore.get().seconds));
  if (made && (await run("history.addNull", made.commands))) selectClips([made.clip]);
}

/** Caméra 2D (0.6-C) à la tête de lecture, au-dessus de tout, puis sélectionnée : son cadre apparaît au viewer. */
async function addCamera(): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const made = addCameraCommands(project, frameAt(project, playheadStore.get().seconds));
  if (made && (await run("history.addCamera", made.commands))) selectClips([made.clip]);
}

/**
 * Calque d'effets (0.6-F) : au-dessus de la sélection, ou à la tête de lecture au-dessus de tout ce
 * qui est à l'image ; sélectionné ensuite, l'Inspector montre sa section Effets.
 */
async function addEffectLayer(): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const made = addEffectLayerCommands(
    project,
    selectionStore.get().clips,
    playheadStore.get().seconds,
  );
  if (made && (await run("history.addEffectLayer", made.commands))) selectClips([made.clip]);
}

/**
 * Grouper la sélection (0.6-G) : Maj+A avec autolayout (direction, ordre et écart devinés pour
 * que rien ne bouge), Cmd/Ctrl+G sans. Le groupe est sélectionné ensuite.
 */
async function groupSelection(withLayout: boolean): Promise<void> {
  const seq = sequence();
  if (!seq) return;
  const made = groupCommands(seq, selectionStore.get().clips, withLayout);
  const label = withLayout ? "history.autoLayout" : "history.group";
  if (made && (await run(label, made.commands))) selectClips([made.group]);
}

/** Le groupe sélectionné, ou celui du clip sélectionné. */
function selectedGroup(): string | null {
  const seq = sequence();
  const first = selectionStore.get().clips[0];
  if (!seq || !first) return null;
  const clip = findClip(seq, first);
  if (isGroup(clip)) return clip.id;
  return clip ? (parentGroup(seq, clip)?.id ?? null) : null;
}

/** Le groupe parent de l'élément sélectionné seul (0.6-G), sinon `null`. */
function selectedParentGroup(): string | null {
  const seq = sequence();
  const ids = selectionStore.get().clips;
  const clip = seq && ids.length === 1 && ids[0] ? findClip(seq, ids[0]) : undefined;
  return seq && clip ? (parentGroup(seq, clip)?.id ?? null) : null;
}

async function ungroupSelection(): Promise<void> {
  const seq = sequence();
  const group = selectedGroup();
  if (!seq || !group) return;
  const children = childrenOf(seq, group).map((c) => c.id);
  if (await run("history.ungroup", ungroupCommands(group))) selectClips(children);
}
/** Piste vidéo visée : la piste cible, sinon celle du premier clip vidéo sélectionné. */
function effectsTrack(): string | null {
  const seq = sequence();
  if (!seq) return null;
  const video = seq.tracks.filter((t) => t.kind === "video");
  const target = timelineStore.get().target;
  if (target && video.some((t) => t.id === target)) return target;
  const selected = selectionStore.get().clips;
  return video.find((t) => t.clips.some((c) => selected.includes(c.id)))?.id ?? null;
}

/** Ce que montre le viewer (séquence, ou média du moniteur source) a une durée. */
function hasContent(): boolean {
  return viewerDurationSeconds() > 0;
}

const NUDGES: [name: string, dx: number, dy: number][] = [
  ["Left", -1, 0],
  ["Right", 1, 0],
  ["Up", 0, -1],
  ["Down", 0, 1],
  ["LeftFar", -10, 0],
  ["RightFar", 10, 0],
  ["UpFar", 0, -10],
  ["DownFar", 0, 10],
];

function inSource(): boolean {
  return sourceStore.get().media != null;
}

function stepFrames(frames: number) {
  const fps = viewerRate();
  const last = Math.max(0, secondsToFrame(viewerDurationSeconds(), fps) - 1);
  const current = secondsToFrame(playheadStore.get().seconds, fps);
  const target = Math.min(Math.max(0, current + frames), last);
  seekTo((target * fps.den) / fps.num);
}

/** `[` / `]` (V5) : keyframe précédente ou suivante des clips sélectionnés (ou de tous). */
function goToKeyframe(direction: -1 | 1) {
  const target = keyframes.adjacentKeyframe(
    sequence(),
    selectionStore.get().clips,
    playheadStore.get().seconds,
    direction,
  );
  if (target != null) seekTo(target);
}

/**
 * Toutes les actions globales de l'app (fichier, édition, lecture, timeline, fenêtre).
 * Déclarées une fois : clavier, palette et menus en dérivent (`registry.ts`).
 */
/** Quelque chose à supprimer : sélection, trou, marqueur, transition ou plage I / O. */
function canDelete(): boolean {
  const s = selectionStore.get();
  const { inPoint, outPoint } = timelineStore.get();
  return (
    hasClips() ||
    s.marker != null ||
    s.transition != null ||
    s.gap != null ||
    (inPoint != null && outPoint != null && outPoint > inPoint)
  );
}

export function useAppActions(): void {
  const timelineWidth = () => timelineStore.get().width;
  const closes = usePref<boolean>("editing.deleteCloses");
  const list: Action[] = [
    // Réglages (⌘,) : une seule fenêtre à rubriques (R-1). Les réglages de Bob sont la rubrique `agent`.
    {
      id: "app.settings",
      labelKey: "actions.app.settings",
      group: "file",
      run: () => openSettings(),
    },
    // Extensions (plugins, thèmes, skills : docs/plugins/plan-v1.md, lot P1).
    {
      id: "plugins.manage",
      labelKey: "actions.plugins.manage",
      group: "plugins",
      run: () => openExtensions("installed"),
    },
    {
      id: "plugins.browse",
      labelKey: "actions.plugins.browse",
      group: "plugins",
      run: browseMarketplace,
    },
    {
      id: "plugins.installFile",
      labelKey: "actions.plugins.installFile",
      group: "plugins",
      run: () => void chooseAndInspect(false),
    },
    {
      id: "plugins.loadDev",
      labelKey: "actions.plugins.loadDev",
      group: "plugins",
      run: () => void chooseAndInspect(true),
    },
    // Aide : recherche d'une commande, raccourcis, nouveautés, journal des messages (R-12, R-15).
    {
      id: "help.search",
      labelKey: "actions.help.search",
      group: "help",
      run: () => paletteOpen.set(true),
    },
    {
      id: "help.shortcuts",
      labelKey: "actions.help.shortcuts",
      group: "help",
      run: () => openSettings("shortcuts"),
    },
    {
      id: "help.whatsNew",
      labelKey: "actions.help.whatsNew",
      group: "help",
      run: () => helpDialogStore.set("whatsNew"),
    },
    {
      id: "help.notices",
      labelKey: "actions.help.notices",
      group: "help",
      run: () => helpDialogStore.set("notices"),
    },
    // Agrandir le panneau touché (double-clic sur son onglet, ⌘3).
    {
      id: "window.maximize",
      labelKey: "actions.window.maximize",
      group: "window",
      run: () => toggleMaximized(),
      checked: () => maximizedStore.get() !== null,
    },
    // Échap sort du plein écran : listée avant `edit.deselect` dans les raccourcis, qui prend la touche.
    {
      id: "window.exitMaximized",
      labelKey: "actions.window.exitMaximized",
      group: "window",
      run: exitMaximized,
      enabled: hasMaximizedPanel,
    },
    {
      id: "help.feedback",
      labelKey: "actions.help.feedback",
      group: "help",
      run: () => feedbackDialogOpen.set(true),
    },
    {
      id: "account.open",
      labelKey: "actions.account.open",
      group: "file",
      run: openAccount,
      // Build sans services de compte : l'entrée Compte ne mène à rien.
      enabled: () => accountStore.get()?.configured !== false,
    },
    {
      id: "help.logs",
      labelKey: "actions.help.logs",
      group: "help",
      run: () => void commands.openLogsFolder().catch((e) => notify("error", String(e))),
    },
    // Fichier
    {
      id: "file.home",
      labelKey: "actions.file.home",
      group: "file",
      run: showHome,
    },
    {
      id: "file.new",
      labelKey: "actions.file.new",
      group: "file",
      run: () => void askNewProject(),
    },
    {
      id: "file.import",
      labelKey: "actions.file.import",
      group: "file",
      run: () => void importWithDialog(),
    },
    {
      id: "file.importFolder",
      labelKey: "actions.file.importFolder",
      group: "file",
      run: () => void importFolderWithDialog(),
    },
    {
      id: "file.importMontage",
      labelKey: "actions.file.importMontage",
      group: "file",
      run: () => void importMontageWithDialog(),
    },
    {
      id: "file.open",
      labelKey: "actions.file.open",
      group: "file",
      run: () => void openProjectDialog(),
    },
    {
      id: "file.save",
      labelKey: "actions.file.save",
      group: "file",
      run: () => void saveProject(false),
    },
    {
      id: "file.saveAs",
      labelKey: "actions.file.saveAs",
      group: "file",
      run: () => void saveProject(true),
    },
    {
      id: "file.export",
      labelKey: "actions.file.export",
      group: "file",
      // Export sur la scène (0.6.1) : Ctrl/Cmd+M ouvre ou referme la colonne Export.
      run: toggleExport,
    },
    {
      id: "file.share",
      labelKey: "actions.file.share",
      group: "file",
      run: () => void shareWithDialog(),
    },

    // Édition
    {
      id: "edit.undo",
      labelKey: "actions.edit.undo",
      group: "edit",
      run: () => void undo(),
      enabled: () => projectStore.get().status?.can_undo ?? false,
    },
    {
      id: "edit.redo",
      labelKey: "actions.edit.redo",
      group: "edit",
      run: () => void redo(),
      enabled: () => projectStore.get().status?.can_redo ?? false,
    },
    {
      id: "edit.copy",
      labelKey: "actions.edit.copy",
      group: "edit",
      // Keyframes sélectionnées (V5) : on copie les keyframes, sinon les clips.
      run: () => {
        if (keyframes.hasKeyframeSelection()) {
          keyframes.copySelectedKeyframes();
          clipboardStore.set([]);
        } else {
          editing.copySelection();
          keyframes.keyframeClipboard.set(null);
        }
      },
      enabled: () => hasClips() || keyframes.hasKeyframeSelection(),
    },
    {
      id: "edit.cut",
      labelKey: "actions.edit.cut",
      group: "edit",
      run: () => editing.cutSelection(),
      enabled: () => selectionStore.get().clips.length > 0,
    },
    {
      id: "edit.paste",
      labelKey: "actions.edit.paste",
      group: "edit",
      // Keyframes copiées (V5) : collées à la tête de lecture sur le clip sélectionné.
      run: () => {
        const target = selectionStore.get().clips[0];
        if (keyframes.keyframeClipboard.get() && target) void keyframes.pasteKeyframes(target);
        // Piste visée (en-tête cliqué, sinon piste cible) : le collage y va.
        else editing.paste(selectionStore.get().track ?? timelineStore.get().target ?? null);
      },
      enabled: () => clipboardStore.get().length > 0 || keyframes.keyframeClipboard.get() != null,
    },
    {
      id: "edit.pasteAttributes",
      labelKey: "actions.edit.pasteAttributes",
      group: "edit",
      run: openPasteAttributes,
      enabled: () => clipboardStore.get().length > 0 && hasClips(),
    },
    {
      id: "edit.selectAll",
      labelKey: "actions.edit.selectAll",
      group: "edit",
      run: editing.selectAll,
    },
    {
      id: "edit.deselect",
      labelKey: "actions.edit.deselect",
      group: "edit",
      run: () => {
        if (keyframes.hasKeyframeSelection()) keyframes.selectKeyframes([]);
        // Dans un groupe (0.6-G) : Échap remonte d'un niveau, au groupe, avant de tout désélectionner.
        else if (selectedParentGroup()) selectClips([selectedParentGroup() ?? ""]);
        else selectClips([]);
      },
    },
    // Suppr referme le trou par défaut (audit 2026-11-24, P0-1) ; Maj+Suppr fait l'inverse.
    // Les libellés disent ce qui va arriver, selon le réglage `editing.deleteCloses`.
    {
      id: "edit.delete",
      labelKey: closes ? "actions.edit.rippleDelete" : "actions.edit.lift",
      group: "edit",
      run: () => {
        if (keyframes.hasKeyframeSelection()) void keyframes.deleteSelectedKeyframes();
        else editing.deleteWithKey(false, timelineStore.get());
      },
      enabled: () => keyframes.hasKeyframeSelection() || canDelete(),
    },
    {
      id: "edit.rippleDelete",
      labelKey: closes ? "actions.edit.lift" : "actions.edit.rippleDelete",
      group: "edit",
      run: () => editing.deleteWithKey(true, timelineStore.get()),
      enabled: canDelete,
    },

    // Lecture (knowledge/03 : espace, J/K/L, flèches, Maj+flèches, Début/Fin)
    {
      id: "playback.toggle",
      labelKey: "actions.playback.toggle",
      group: "playback",
      run: togglePlayback,
      enabled: hasContent,
    },
    // Navette JKL (audit 2026-11-24, P0-2) : L / J accélèrent à chaque appui, K arrête ;
    // K maintenu + J ou L avance d'une image.
    {
      id: "playback.play",
      labelKey: "actions.playback.play",
      group: "playback",
      run: () => {
        if (!shuttle(1)) stepFrames(1);
      },
      enabled: hasContent,
    },
    {
      id: "playback.pause",
      labelKey: "actions.playback.pause",
      group: "playback",
      run: shuttleStop,
      keyDown: () => {
        shuttleStop();
        setKHeld(true);
      },
      keyUp: () => setKHeld(false),
    },
    {
      id: "playback.back",
      labelKey: "actions.playback.back",
      group: "playback",
      run: () => {
        if (!shuttle(-1)) stepFrames(-1);
      },
      enabled: hasContent,
    },
    {
      id: "playback.previousFrame",
      labelKey: "actions.playback.previousFrame",
      group: "playback",
      run: () => stepFrames(-1),
    },
    {
      id: "playback.nextFrame",
      labelKey: "actions.playback.nextFrame",
      group: "playback",
      run: () => stepFrames(1),
    },
    {
      id: "playback.back10",
      labelKey: "actions.playback.back10",
      group: "playback",
      run: () => stepFrames(-10),
    },
    {
      id: "playback.forward10",
      labelKey: "actions.playback.forward10",
      group: "playback",
      run: () => stepFrames(10),
    },
    {
      id: "playback.start",
      labelKey: "actions.playback.start",
      group: "playback",
      run: () => seekTo(0),
    },
    {
      id: "playback.end",
      labelKey: "actions.playback.end",
      group: "playback",
      run: () => stepFrames(Number.MAX_SAFE_INTEGER),
    },
    // Qualité de lecture du viewer (0.3) : choix exclusif, gardé dans les réglages.
    ...PLAYBACK_QUALITIES.map(
      (quality): Action => ({
        id: `playback.quality.${quality}`,
        labelKey: `actions.playback.quality${quality.charAt(0).toUpperCase()}${quality.slice(1)}`,
        group: "playback",
        run: () => setPlaybackQuality(quality),
        checked: () => playbackQuality() === quality,
      }),
    ),

    // Timeline
    {
      id: "timeline.toolSelect",
      labelKey: "actions.timeline.toolSelect",
      group: "timeline",
      run: () => setTool("select"),
      checked: () => timelineStore.get().tool === "select",
    },
    {
      id: "timeline.toolBlade",
      labelKey: "actions.timeline.toolBlade",
      group: "timeline",
      run: () => setTool("blade"),
      checked: () => timelineStore.get().tool === "blade",
    },
    {
      id: "timeline.toolRoll",
      labelKey: "actions.timeline.toolRoll",
      group: "timeline",
      run: () => setTool("roll"),
      checked: () => timelineStore.get().tool === "roll",
    },
    {
      id: "timeline.toolSlip",
      labelKey: "actions.timeline.toolSlip",
      group: "timeline",
      run: () => setTool("slip"),
      checked: () => timelineStore.get().tool === "slip",
    },
    {
      id: "timeline.toolSlide",
      labelKey: "actions.timeline.toolSlide",
      group: "timeline",
      run: () => setTool("slide"),
      checked: () => timelineStore.get().tool === "slide",
    },
    {
      // Scène (0.6.1) : bande (toute la séquence) ou pistes (montage précis).
      id: "timeline.toggleMode",
      labelKey: "actions.timeline.toggleMode",
      group: "timeline",
      run: toggleTimelineMode,
      checked: () => timelineMode() === "tracks",
      toggle: true,
    },
    {
      id: "timeline.snapping",
      labelKey: "actions.timeline.snapping",
      group: "timeline",
      run: () => timelineStore.set((s) => ({ ...s, snapping: !s.snapping })),
      checked: () => timelineStore.get().snapping,
      toggle: true,
    },
    {
      id: "timeline.cut",
      labelKey: "actions.timeline.cut",
      group: "timeline",
      run: editing.cutAtPlayhead,
      enabled: hasContent,
    },
    {
      id: "timeline.addMarker",
      labelKey: "actions.timeline.addMarker",
      group: "timeline",
      run: () => editing.addMarker(""),
    },
    // Marqueurs (audit P2-5) : Maj+M suivant, Ctrl/Cmd+Maj+M précédent.
    {
      id: "timeline.nextMarker",
      labelKey: "actions.timeline.nextMarker",
      group: "timeline",
      run: () => editing.goToMarker(1),
      enabled: () => (sequence()?.markers.length ?? 0) > 0,
    },
    {
      id: "timeline.previousMarker",
      labelKey: "actions.timeline.previousMarker",
      group: "timeline",
      run: () => editing.goToMarker(-1),
      enabled: () => (sequence()?.markers.length ?? 0) > 0,
    },
    // E : le bord le plus proche du clip sélectionné rejoint la tête de lecture (audit P2-4).
    {
      id: "timeline.extendEdit",
      labelKey: "actions.timeline.extendEdit",
      group: "timeline",
      run: editing.extendEditToPlayhead,
      enabled: hasClips,
    },
    // Ctrl/Cmd+R : le menu Vitesse (audit P1-3).
    {
      id: "timeline.speed",
      labelKey: "actions.timeline.speed",
      group: "timeline",
      run: openSpeedMenu,
      enabled: hasClips,
    },
    {
      id: "timeline.speedCurve",
      labelKey: "actions.timeline.speedCurve",
      group: "timeline",
      run: toggleSpeedRamp,
      enabled: () => speedRampClip() !== null,
    },
    {
      id: "timeline.blurFill",
      labelKey: "actions.timeline.blurFill",
      group: "timeline",
      run: () => blurFill(),
      enabled: hasClips,
    },
    // Scène (0.6.1) : réglages de la sélection ouverts depuis la mini-barre du viewer.
    {
      id: "inspector.style",
      labelKey: "actions.inspector.style",
      group: "edit",
      run: () => openInspectorAt("style"),
      enabled: hasClips,
    },
    {
      id: "inspector.animate",
      labelKey: "actions.inspector.animate",
      group: "edit",
      run: () => openInspectorAt("animation"),
      enabled: hasClips,
    },
    {
      id: "inspector.fade",
      labelKey: "actions.inspector.fade",
      group: "edit",
      run: () => openInspectorAt("fade"),
      enabled: hasClips,
    },
    {
      id: "inspector.frame",
      labelKey: "actions.inspector.frame",
      group: "edit",
      run: () => openInspectorAt("frame"),
      enabled: hasClips,
    },
    {
      id: "inspector.effects",
      labelKey: "actions.inspector.effects",
      group: "edit",
      run: () => openInspectorAt("effects"),
      enabled: hasClips,
    },
    // Maj+Espace : revue rapide, lecture à 2x sans le son (audit P2-4).
    {
      id: "playback.fastReview",
      labelKey: "actions.playback.fastReview",
      group: "playback",
      run: () => (playheadStore.get().playing ? shuttleStop() : shuttleAt(2)),
      enabled: hasContent,
    },
    {
      id: "timeline.zoomIn",
      labelKey: "actions.timeline.zoomIn",
      group: "timeline",
      run: () => zoomAtPlayhead(1.5),
    },
    {
      id: "timeline.zoomOut",
      labelKey: "actions.timeline.zoomOut",
      group: "timeline",
      run: () => zoomAtPlayhead(1 / 1.5),
    },
    {
      id: "timeline.zoomFit",
      labelKey: "actions.timeline.zoomFit",
      group: "timeline",
      run: () => {
        const seq = sequence();
        animateView((v) =>
          fitView(v, seq ? flicksToSeconds(sequenceEnd(seq)) : 0, timelineWidth()),
        );
      },
    },
    // I / O : sur le média dans le moniteur source (dérush, V1), sinon sur la séquence.
    {
      id: "timeline.markIn",
      labelKey: "actions.timeline.markIn",
      group: "timeline",
      run: () =>
        inSource() || hovering()
          ? markSource("in")
          : timelineStore.set((s) => ({ ...s, inPoint: playheadStore.get().seconds })),
    },
    {
      id: "timeline.markOut",
      labelKey: "actions.timeline.markOut",
      group: "timeline",
      run: () =>
        inSource() || hovering()
          ? markSource("out")
          : timelineStore.set((s) => ({ ...s, outPoint: playheadStore.get().seconds })),
    },
    {
      id: "timeline.clearInOut",
      labelKey: "actions.timeline.clearInOut",
      group: "timeline",
      run: () => timelineStore.set((s) => ({ ...s, inPoint: null, outPoint: null })),
      enabled: () => timelineStore.get().inPoint != null || timelineStore.get().outPoint != null,
    },
    {
      id: "timeline.selectAtPlayhead",
      labelKey: "actions.timeline.selectAtPlayhead",
      group: "timeline",
      run: editing.selectAtPlayhead,
    },
    {
      id: "timeline.rippleTrimStart",
      labelKey: "actions.timeline.rippleTrimStart",
      group: "timeline",
      run: () => editing.rippleTrimToPlayhead("start"),
    },
    {
      id: "timeline.rippleTrimEnd",
      labelKey: "actions.timeline.rippleTrimEnd",
      group: "timeline",
      run: () => editing.rippleTrimToPlayhead("end"),
    },
    {
      id: "timeline.nudgeLeft",
      labelKey: "actions.timeline.nudgeLeft",
      group: "timeline",
      // Keyframes sélectionnées (V5) : elles reculent d'une image, sinon les clips.
      run: () =>
        keyframes.hasKeyframeSelection()
          ? keyframes.nudgeKeyframes(-1)
          : editing.nudgeSelection(-1),
      enabled: () => hasClips() || keyframes.hasKeyframeSelection(),
    },
    {
      id: "timeline.nudgeRight",
      labelKey: "actions.timeline.nudgeRight",
      group: "timeline",
      run: () =>
        keyframes.hasKeyframeSelection() ? keyframes.nudgeKeyframes(1) : editing.nudgeSelection(1),
      enabled: () => hasClips() || keyframes.hasKeyframeSelection(),
    },
    {
      id: "timeline.previousEdit",
      labelKey: "actions.timeline.previousEdit",
      group: "timeline",
      run: () => editing.goToEditPoint(-1),
    },
    {
      id: "timeline.nextEdit",
      labelKey: "actions.timeline.nextEdit",
      group: "timeline",
      run: () => editing.goToEditPoint(1),
    },
    // Keyframes et easing (V5). `[` et `]` : J/K sont pris par la lecture.
    {
      id: "keyframes.previous",
      labelKey: "actions.keyframes.previous",
      group: "timeline",
      run: () => goToKeyframe(-1),
    },
    {
      id: "keyframes.next",
      labelKey: "actions.keyframes.next",
      group: "timeline",
      run: () => goToKeyframe(1),
    },
    {
      id: "keyframes.curveSmooth",
      labelKey: "actions.keyframes.curveSmooth",
      group: "timeline",
      run: () => keyframes.setSelectedEasing({ type: "ease_in_out" }),
      enabled: keyframes.hasKeyframeSelection,
    },
    {
      id: "keyframes.curveSlowStart",
      labelKey: "actions.keyframes.curveSlowStart",
      group: "timeline",
      run: () => keyframes.setSelectedEasing({ type: "ease_in" }),
      enabled: keyframes.hasKeyframeSelection,
    },
    {
      id: "keyframes.curveBrake",
      labelKey: "actions.keyframes.curveBrake",
      group: "timeline",
      run: () => keyframes.setSelectedEasing({ type: "ease_out" }),
      enabled: keyframes.hasKeyframeSelection,
    },
    {
      id: "keyframes.copyEasing",
      labelKey: "actions.keyframes.copyEasing",
      group: "timeline",
      run: keyframes.copySelectedEasing,
      enabled: keyframes.hasKeyframeSelection,
    },
    {
      id: "keyframes.pasteEasing",
      labelKey: "actions.keyframes.pasteEasing",
      group: "timeline",
      run: keyframes.pasteEasing,
      enabled: () => keyframes.hasKeyframeSelection() && keyframes.easingClipboard.get() != null,
    },
    {
      id: "keyframes.reverse",
      labelKey: "actions.keyframes.reverse",
      group: "timeline",
      run: () => void keyframes.reverseSelection(),
      enabled: keyframes.hasKeyframeSelection,
    },
    {
      id: "keyframes.delete",
      labelKey: "actions.keyframes.delete",
      group: "timeline",
      run: () => void keyframes.deleteSelectedKeyframes(),
      enabled: keyframes.hasKeyframeSelection,
    },
    {
      id: "keyframes.selectClip",
      labelKey: "actions.keyframes.selectClip",
      group: "timeline",
      // Toutes les keyframes des clips sélectionnés : « adoucir toutes les animations ».
      run: () => {
        const seq = sequence();
        const ids = selectionStore.get().clips;
        const clips = seq?.tracks.flatMap((t) => t.clips).filter((c) => ids.includes(c.id)) ?? [];
        keyframes.selectKeyframes(clips.flatMap(keyframes.allRefs));
        toggleExpanded(ids.filter((id) => !timelineStore.get().expanded.includes(id)));
      },
      enabled: hasClips,
    },
    {
      id: "keyframes.toggleLanes",
      labelKey: "actions.keyframes.toggleLanes",
      group: "timeline",
      run: () => toggleExpanded(selectionStore.get().clips),
      enabled: hasClips,
    },
    {
      id: "keyframes.stagger",
      labelKey: "actions.keyframes.stagger",
      group: "timeline",
      // Cascade (0.6-A) : pas réglé dans Réglages > Animation.
      run: () =>
        void keyframes.staggerClips(
          selectionStore.get().clips,
          pref<number>("animation.staggerStep"),
        ),
      enabled: () => keyframes.staggerOrder(sequence(), selectionStore.get().clips).length > 1,
    },
    // Option+K de Final Cut : position, échelle, rotation, opacité à la tête de lecture.
    {
      id: "keyframes.addTransform",
      labelKey: "actions.keyframes.addTransform",
      group: "timeline",
      run: () => void addTransformKeys(),
      enabled: canAddTransformKeys,
    },
    {
      id: "timeline.toggleEnabled",
      labelKey: "actions.timeline.toggleEnabled",
      group: "timeline",
      run: editing.toggleEnabled,
      enabled: hasClips,
    },
    {
      id: "timeline.toggleLink",
      labelKey: "actions.timeline.toggleLink",
      group: "timeline",
      run: editing.toggleLink,
      enabled: hasClips,
    },
    // 0.6-D : un SVG en un clip par calque (formes animables), rattachés à un nul.
    {
      id: "timeline.decomposeSvg",
      labelKey: "actions.timeline.decomposeSvg",
      group: "timeline",
      run: () => void decomposeSelectedSvg(),
      enabled: canDecomposeSelection,
    },
    // Mises en page de Bob (`layout.*`) posées sur les clips image choisis.
    ...LAYOUTS.map(
      ({ id }): Action => ({
        id: `timeline.layout.${id}`,
        labelKey: `actions.timeline.layout${id[0]?.toUpperCase()}${id.slice(1)}`,
        group: "timeline",
        run: () => void applyLayout(id),
        enabled: () => canApplyLayout(id),
      }),
    ),
    // V4 : fondus de durée par défaut, transition par défaut, arrêt sur image, inverse.
    {
      id: "timeline.fadeIn",
      labelKey: "actions.timeline.fadeIn",
      group: "timeline",
      run: () => retouch.fadeSelection("in"),
      enabled: hasClips,
    },
    {
      id: "timeline.fadeOut",
      labelKey: "actions.timeline.fadeOut",
      group: "timeline",
      run: () => retouch.fadeSelection("out"),
      enabled: hasClips,
    },
    {
      id: "timeline.defaultTransition",
      labelKey: "actions.timeline.defaultTransition",
      group: "timeline",
      run: retouch.addDefaultTransition,
      enabled: hasContent,
    },
    // `,` : la plage du média (points I/O, sinon tout) à la tête de lecture ; `.` : en fin.
    {
      id: "media.place",
      labelKey: "actions.media.place",
      group: "timeline",
      run: () =>
        inSource() || hovering()
          ? placeRange("playhead", selectionStore.get().media, timelineStore.get().target)
          : editing.placeSelectedMedia(timelineStore.get().target),
      enabled: () => inSource() || hovering() || selectionStore.get().media.length > 0,
    },
    {
      id: "media.append",
      labelKey: "actions.media.append",
      group: "timeline",
      run: () => placeRange("end", selectionStore.get().media, timelineStore.get().target),
      enabled: () => inSource() || hovering() || selectionStore.get().media.length > 0,
    },
    // Dérush (V1) : favori et rejet sur la plage visée (points I/O, sinon le média entier).
    {
      id: "media.favorite",
      labelKey: "actions.media.favorite",
      group: "timeline",
      run: () => toggleRange("favorite", selectionStore.get().media),
      enabled: () => inSource() || hovering() || selectionStore.get().media.length > 0,
    },
    {
      id: "media.reject",
      labelKey: "actions.media.reject",
      group: "timeline",
      run: () => toggleRange("rejected", selectionStore.get().media),
      enabled: () => inSource() || hovering() || selectionStore.get().media.length > 0,
    },
    {
      id: "media.backToSequence",
      labelKey: "actions.media.backToSequence",
      group: "timeline",
      run: closeSource,
      enabled: inSource,
    },
    // Lecture de la plage I/O, boucle et plein écran du viewer (audit du 2026-11-24).
    {
      id: "playback.playRange",
      labelKey: "actions.playback.playRange",
      group: "playback",
      run: playRange,
      enabled: hasContent,
    },
    {
      id: "playback.loop",
      labelKey: "actions.playback.loop",
      group: "playback",
      run: toggleLoop,
      checked: () => loopStore.get(),
      toggle: true,
    },
    {
      id: "view.viewerFullscreen",
      labelKey: "actions.view.viewerFullscreen",
      group: "view",
      run: () => toggleMaximized("viewer"),
    },
    // Viewer sur une autre fenêtre (0.3.3) : menu Fenêtre, palette, « … » du viewer.
    ...viewerWindowActions,

    // Texte (V3) : posé à la tête de lecture.
    {
      id: "text.add",
      labelKey: "actions.text.add",
      group: "edit",
      run: () => addText(),
      enabled: () => sequence() !== null,
    },
    {
      id: "text.addTitle",
      labelKey: "actions.text.addTitle",
      group: "edit",
      run: () => addText("title"),
      enabled: () => sequence() !== null,
    },
    {
      id: "text.addLowerThird",
      labelKey: "actions.text.addLowerThird",
      group: "edit",
      run: () => addText("lowerThird"),
      enabled: () => sequence() !== null,
    },
    // Formes (0.6) : posées à la tête de lecture, sélectionnées.
    ...SHAPE_KINDS.map(
      (kind): Action => ({
        id: `shape.add.${kind}`,
        labelKey: `actions.shape.add.${kind}`,
        group: "edit",
        run: () => void addShape(kind),
        enabled: () => sequence() !== null,
      }),
    ),
    // Plume (0.6) : dessiner une forme libre dans le viewer (P). Une seconde fois : la ranger.
    {
      id: "shape.pen",
      labelKey: "actions.shape.pen",
      group: "edit",
      run: () => togglePenTool(null),
      enabled: () => sequence() !== null,
    },
    // Barre d'outils du viewer (masques à la After Effects) : V revient à la sélection (V reste
    // l'outil Sélection de la timeline quand aucun outil de dessin n'est pris), Maj+Q fait
    // tourner les formes (Q, la touche d'After Effects, est le rognage), G la plume.
    ...(["select", ...SHAPE_TOOLS] as ViewerTool[]).map(
      (tool): Action => ({
        id: `tool.${tool}`,
        labelKey: `actions.tool.${tool}`,
        group: "edit",
        run: () => chooseTool(tool),
        enabled: () =>
          sequence() !== null &&
          (tool !== "select" || viewerToolStore.get() !== "select" || penStore.get() !== null),
        checked: () => viewerToolStore.get() === tool && penStore.get() === null,
      }),
    ),
    {
      id: "tool.nextShape",
      labelKey: "actions.tool.nextShape",
      group: "edit",
      run: () => chooseTool(nextShapeTool(viewerToolStore.get())),
      enabled: () => sequence() !== null,
    },
    {
      id: "tool.pen",
      labelKey: "actions.tool.pen",
      group: "edit",
      run: () => {
        const seq = sequence();
        togglePenTool(seq ? (maskTarget(seq, selectionStore.get().clips)?.id ?? null) : null);
      },
      enabled: () => sequence() !== null,
      checked: () => penStore.get() !== null,
    },
    // Groupes (0.6-G) : Maj+A (autolayout), Cmd/Ctrl+G, Cmd/Ctrl+Maj+G.
    {
      id: "group.autoLayout",
      labelKey: "actions.group.autoLayout",
      group: "edit",
      run: () => void groupSelection(true),
      enabled: () => {
        const seq = sequence();
        return seq !== null && groupable(seq, selectionStore.get().clips) !== null;
      },
    },
    {
      id: "group.group",
      labelKey: "actions.group.group",
      group: "edit",
      run: () => void groupSelection(false),
      enabled: () => {
        const seq = sequence();
        return seq !== null && groupable(seq, selectionStore.get().clips) !== null;
      },
    },
    {
      id: "group.ungroup",
      labelKey: "actions.group.ungroup",
      group: "edit",
      run: () => void ungroupSelection(),
      enabled: () => selectedGroup() !== null,
    },
    {
      id: "motion.addNull",
      labelKey: "actions.motion.addNull",
      group: "edit",
      run: () => void addNullAtPlayhead(),
      enabled: () => sequence() !== null,
    },
    {
      id: "camera.add",
      labelKey: "actions.camera.add",
      group: "edit",
      run: () => void addCamera(),
      enabled: () => sequence() !== null,
    },
    {
      id: "effects.addLayer",
      labelKey: "actions.effects.addLayer",
      group: "edit",
      run: () => void addEffectLayer(),
      enabled: () => sequence() !== null,
    },
    {
      id: "effects.trackEffects",
      labelKey: "actions.effects.trackEffects",
      group: "edit",
      run: () => selectTrack(effectsTrack()),
      enabled: () => effectsTrack() !== null,
    },
    {
      id: "audio.ducking",
      labelKey: "actions.audio.ducking",
      group: "edit",
      run: duckUnderVoice,
      enabled: () => (sequence()?.tracks.filter((t) => t.kind === "audio").length ?? 0) >= 2,
    },
    // Décaler le calque sélectionné au clavier (1 px de séquence, 10 px avec la variante « Far »).
    ...NUDGES.map(
      ([name, dx, dy]): Action => ({
        id: `motion.nudge${name}`,
        labelKey: `actions.motion.nudge${name}`,
        group: "edit",
        run: () => nudgeLayers(dx, dy),
        enabled: hasClips,
      }),
    ),
    {
      id: "text.importFonts",
      labelKey: "actions.text.importFonts",
      group: "file",
      run: () => void importFonts(),
    },

    // Compositions (V1) : plusieurs séquences, format et cadence modifiables à tout moment.
    {
      id: "composition.settings",
      labelKey: "actions.composition.settings",
      group: "timeline",
      run: () => compositionDialogStore.set(true),
    },
    {
      id: "composition.new",
      labelKey: "actions.composition.new",
      group: "timeline",
      run: () => {
        const project = projectStore.get().project;
        const seq = sequence();
        if (!project || !seq) return;
        const name = nextSequenceName(project, i18n.t("composition.base"));
        void run("history.newComposition", [
          {
            type: "CreateSequence",
            id: newId(),
            name,
            width: seq.width,
            height: seq.height,
            fps: seq.fps,
          },
        ]);
      },
    },
    {
      id: "composition.duplicate",
      labelKey: "actions.composition.duplicate",
      group: "timeline",
      run: () => {
        const seq = sequence();
        if (!seq) return;
        void run("history.duplicateComposition", [
          {
            type: "DuplicateSequence",
            sequence: seq.id,
            new_id: newId(),
            name: i18n.t("composition.copyName", { name: seq.name }),
          },
        ]);
      },
    },
    {
      id: "composition.delete",
      labelKey: "actions.composition.delete",
      group: "timeline",
      run: () => {
        const seq = sequence();
        if (seq) deleteSequenceStore.set(seq.id);
      },
      // La dernière composition ne se supprime pas (`last_sequence`).
      enabled: () => (projectStore.get().project?.sequences.length ?? 0) > 1,
    },

    // IA locale (M5)
    {
      id: "ai.generateCaptions",
      labelKey: "actions.ai.generateCaptions",
      group: "ai",
      run: () => void generateCaptions(),
      enabled: () => hasContent() && !captionsBusy.get(),
    },
    // Kit de marque (2026-11-30) : filigrane, carte de fin, police et couleurs en un geste.
    {
      id: "brand.apply",
      labelKey: "actions.brand.apply",
      group: "edit",
      run: () => void applyBrandKit(),
      enabled: () => hasContent(),
    },
    {
      id: "brand.settings",
      labelKey: "actions.brand.settings",
      group: "edit",
      run: () => openSettings("brand"),
    },
    {
      id: "ai.removeSilences",
      labelKey: "actions.ai.removeSilences",
      group: "ai",
      run: () => void openSilenceRemoval(),
      enabled: () => hasContent() && !silenceBusy.get(),
    },
    // Recadrage vertical sur le visage (manques TikTok P1-4) : séquence verticale, clips choisis.
    {
      id: "ai.reframe",
      labelKey: "actions.ai.reframe",
      group: "ai",
      run: () => void reframeSelection(),
      enabled: canReframe,
    },
    // Suivre une zone (2026-11-30) : un clip vidéo choisi, à la tête de lecture.
    {
      id: "ai.trackRegion",
      labelKey: "actions.ai.trackRegion",
      group: "ai",
      run: startTrackRegion,
      enabled: canTrackRegion,
    },
    {
      id: "ai.transcribe",
      labelKey: "actions.ai.transcribe",
      group: "ai",
      run: () => {
        const media = selectionStore.get().media[0];
        if (media) void transcribe(media);
      },
      enabled: () => selectionStore.get().media.length > 0,
    },
    // Agent (M6) : la palette en mode IA, et ses réglages.
    {
      id: "ai.ask",
      labelKey: "actions.ai.ask",
      group: "ai",
      run: () => agentDraft.set({ open: true, text: "" }),
    },
    {
      id: "ai.settings",
      labelKey: "actions.ai.settings",
      group: "ai",
      run: () => aiSettingsOpen.set(true),
    },

    {
      id: "file.exportCelebration",
      labelKey: "actions.file.exportCelebration",
      group: "file",
      run: () => setCelebrationEnabled(!celebrationEnabled.get()),
      checked: () => celebrationEnabled.get(),
      toggle: true,
    },
    // Thème de l'interface : sombre, clair ou celui du système.
    {
      id: "file.themeDark",
      labelKey: "actions.file.themeDark",
      group: "file",
      run: () => setTheme("dark"),
      checked: () => themeStore.get() === "dark",
    },
    {
      id: "file.themeLight",
      labelKey: "actions.file.themeLight",
      group: "file",
      run: () => setTheme("light"),
      checked: () => themeStore.get() === "light",
    },
    {
      id: "file.themeSystem",
      labelKey: "actions.file.themeSystem",
      group: "file",
      run: () => setTheme("system"),
      checked: () => themeStore.get() === "system",
    },

    // Mises à jour (M7)
    {
      id: "file.checkUpdates",
      labelKey: "actions.file.checkUpdates",
      group: "file",
      run: checkForUpdates,
    },
    {
      id: "file.autoUpdates",
      labelKey: "actions.file.autoUpdates",
      group: "file",
      run: () => void toggleAutoCheck(),
      checked: () => updateSettingsStore.get().auto_check,
      toggle: true,
    },
    {
      id: "file.betaUpdates",
      labelKey: "actions.file.betaUpdates",
      group: "file",
      run: () => void toggleBetaChannel(),
      checked: () => updateSettingsStore.get().channel === "beta",
      toggle: true,
    },

    // Affichage et fenêtre
    {
      id: "view.palette",
      labelKey: "actions.view.palette",
      group: "view",
      run: () => paletteOpen.set(true),
    },
    // Zoom de l'image du viewer (molette et pincement : `useViewerGestures`).
    {
      id: "view.viewerZoomIn",
      labelKey: "actions.view.viewerZoomIn",
      group: "view",
      run: () => stepViewerZoom(1),
    },
    {
      id: "view.viewerZoomOut",
      labelKey: "actions.view.viewerZoomOut",
      group: "view",
      run: () => stepViewerZoom(-1),
    },
    {
      id: "view.viewerZoomFit",
      labelKey: "actions.view.viewerZoomFit",
      group: "view",
      run: () => setViewerZoom(null),
    },
    {
      id: "view.viewerZoomActual",
      labelKey: "actions.view.viewerZoomActual",
      group: "view",
      run: () => setViewerZoom(1),
    },
    {
      id: "window.customizeLayout",
      labelKey: "actions.window.customizeLayout",
      group: "window",
      run: () => customizeStore.set(!customizeStore.get()),
      checked: () => customizeStore.get(),
    },
    {
      // Bibliothèque « Ajouter » (⌘1), dans les layouts qui en ont une (Montage, Keyframes).
      id: "window.toggleLibrary",
      labelKey: "actions.window.toggleLibrary",
      group: "window",
      run: toggleLibrary,
      enabled: () => activeChrome().library,
      checked: () => activeChrome().library && layoutStore.get().library.open,
      toggle: true,
    },
    {
      id: "ai.toggleSidebar",
      labelKey: "actions.ai.toggleSidebar",
      group: "ai",
      run: () => setAgentCollapsed(!layoutStore.get().agentCollapsed),
      checked: () => !layoutStore.get().agentCollapsed,
    },
    {
      id: "window.resetLayout",
      labelKey: "actions.window.resetLayout",
      group: "window",
      run: resetLayoutUndoable,
    },
    // Langue de l'interface : menu Présentation › Langue (macOS) et palette.
    ...LANGUAGES.map(
      (language: Language): Action => ({
        id: `view.language.${language}`,
        labelKey: `languages.${language}`,
        group: "view",
        run: () => setLanguage(language),
        checked: () => i18n.language === language,
      }),
    ),
    ...panelActions(PANELS.filter((p) => !p.hidden)),
    // Montage (Alt+1) : retour au layout livré depuis un layout enregistré ; palette, menu Fenêtre.
    ...WORKSPACES.map(
      (workspace): Action => ({
        id: `workspace.${workspace.id}`,
        labelKey: "actions.window.workspace",
        labelValues: { nameKey: workspace.labelKey },
        group: "window",
        run: () => switchWorkspace(workspace.id),
        checked: () => layoutStore.get().active === workspace.id,
      }),
    ),
  ];
  useActions(list);
}
