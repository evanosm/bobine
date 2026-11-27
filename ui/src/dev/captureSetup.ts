import { runAction } from "../actions/registry";
import { paletteOpen, paletteSeed } from "../actions/useAppActions";
import { runAgentAction } from "../components/ai/agentView";
import { attachViewer, detachViewer } from "../components/viewer/viewerWindow";
import { confirmInstall, fetchFromMarketplace } from "../extensions/extensions";
import {
  drawerStore,
  openPanel,
  setAgentCollapsed,
  showLibraryTab,
  switchWorkspace,
} from "../layout/store";
import { leaveHome } from "../project/files";
import { importPaths } from "../project/importFiles";
import { activeSequence, projectStore } from "../project/useProject";
import { mediaDragStore } from "../state/mediaDrag";
import { whenMediaReady } from "../state/osDrop";
import { selectClips, selectMarker } from "../state/selection";
import { flicksToSeconds } from "../time";

/**
 * Développement seulement : `VITE_CAPTURE_MEDIA="a.mp4,b.wav" pnpm tauri dev` ouvre un montage
 * prêt à capturer (médias importés, posés sur la timeline, premier clip sélectionné), sans
 * simuler de clic. Passe par les mêmes chemins qu'un dépôt de fichiers de l'OS sur la timeline.
 * `VITE_CAPTURE_THEME=light` impose un thème sans l'enregistrer (`main.tsx`).
 */
export async function captureSetup(list: string): Promise<void> {
  leaveHome();
  const paths = list
    .split(",")
    .map((p) => p.trim())
    .filter(Boolean);
  const media = await whenMediaReady(await importPaths(paths));
  await nextFrames(10);
  const zone = document.querySelector("[data-timeline-drop]")?.getBoundingClientRect();
  if (!zone || media.length === 0) return;
  mediaDragStore.set({ media, x: zone.left + 8, y: zone.top + 48, dropped: true });
  mediaDragStore.set(null);
  await nextFrames(10);
  const first = activeSequence(projectStore.get().project)?.tracks.find((t) => t.clips.length > 0)
    ?.clips[0];
  if (first) selectClips([first.id]);
  // `VITE_CAPTURE_OPEN` : palette, panneau (`drawer:media`, onglet de la bibliothèque), agent
  // (conversation flottante), layout (`workspace:export`), « Mes extensions » (`plugins`), onglet
  // de plugin (`tab:plugin:<id>:<panneau>`). Plusieurs directives : séparées par des virgules.
  for (const open of (import.meta.env.VITE_CAPTURE_OPEN ?? "").split(",")) await captureOpen(open);
}

/** Une directive de `VITE_CAPTURE_OPEN` ; `credits:buy` marche aussi sans média ni compte (`App.tsx`). */
export async function captureOpen(open: string): Promise<void> {
  // `credits:buy` : l'écran d'achat de crédits ; `credits:buy:<montant>` choisit ce montant (carte
  // ou montant libre) par un événement dans la page.
  if (open.startsWith("credits:buy")) {
    const { buyCreditsOpen } = await import("../components/account/account");
    buyCreditsOpen.set(true);
    const amount = open.slice("credits:buy:".length);
    if (amount) {
      await nextFrames(30);
      document.querySelector<HTMLElement>(`[data-capture-amount="${amount}"]`)?.click();
      const custom = document.querySelector<HTMLInputElement>("[data-capture-custom]");
      if (custom && !document.querySelector(`[data-capture-amount="${amount}"]`)) {
        custom.focus();
        // Saisie dans la page : le setter natif, puis l'événement que React écoute.
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(
          custom,
          amount,
        );
        custom.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }
  }
  if (open === "palette") paletteOpen.set(true);
  if (open.startsWith("palette:")) {
    paletteSeed.set(open.slice(8));
    paletteOpen.set(true);
  }
  if (open.startsWith("tab:")) showLibraryTab(open.slice(4));
  // `install:<id>@<version>` : télécharge, vérifie et installe depuis la marketplace (essai sans clic).
  if (open.startsWith("install:")) {
    const [id = "", version = ""] = open.slice(8).split("@");
    await fetchFromMarketplace(id, version);
    await confirmInstall();
  }
  if (open === "plugins") runAction("plugins.manage");
  // `run:<action>` : déclenche une action après la mise en place (essai d'un plugin sans clic).
  if (open.startsWith("run:")) {
    await nextFrames(60);
    runAction(open.slice(4));
  }
  if (open.startsWith("drawer:")) openPanel(open.slice(7));
  if (open === "agent") setAgentCollapsed(false);
  // `agent:skills` : la conversation et le menu des skills ouverts (Entrée sur le bouton, dans la page).
  if (open === "agent:skills") {
    setAgentCollapsed(false);
    // Après la mise au point du champ de Bob et le passage de la fenêtre au premier plan, qui
    // fermeraient le menu.
    await new Promise((resolve) => setTimeout(resolve, 25_000));
    document
      .querySelector("[data-skill-picker]")
      ?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  }
  // `skills:find` : l'entrée « Trouver des skills… » (catalogue filtré sur les skills).
  if (open === "skills:find") runAgentAction({ type: "findSkills" });
  if (open.startsWith("workspace:")) switchWorkspace(open.slice(10));
  if (open === "sequence") await captureSequence();
  if (open === "panels") await capturePanels();
  if (open === "medias") await captureMedias();
  if (open === "transition") await captureTransition();
  // `textanim` : un titre animé (cascade) posé et sélectionné, réglages avancés de l'animateur ouverts.
  if (open === "textanim") {
    const { addText } = await import("../components/text/textActions");
    const { writeSectionOpen } = await import("../components/ui/sectionMemory");
    writeSectionOpen("inspector.text.animator.more", true);
    selectClips([]);
    addText(undefined, undefined, "cascadeUp");
    await nextFrames(30);
    const text = activeSequence(projectStore.get().project)
      ?.tracks.flatMap((t) => t.clips)
      .find((c) => c.source.type === "text");
    if (text) selectClips([text.id]);
    await nextFrames(30);
    const easing = (await import("../i18n")).default.t("textAnimators.easing");
    document
      .querySelector(`[role="radiogroup"][aria-label="${easing}"]`)
      ?.scrollIntoView({ block: "center" });
  }
  // `markers` : un marqueur sur le clip vidéo, un sur le son (sélectionné), un sur la règle.
  if (open === "markers") await captureMarkers();
  // `fx` (0.5) : couleur, vignette, filtre et courbe de vitesse « Impact » sur le premier clip vidéo, puis un
  // objet nul qui en devient le parent ; le clip reste sélectionné (section Effets et Vitesse de l'Inspector).
  if (open === "fx") await captureEffects();
  // `fx:speed` : fait défiler l'Inspector jusqu'à l'éditeur de la courbe de vitesse.
  if (open === "fx:speed") {
    await nextFrames(30);
    const label = (await import("../i18n")).default.t("speed.curve");
    document.querySelector(`svg[aria-label="${label}"]`)?.scrollIntoView({ block: "center" });
  }
  // `select` : (re)sélectionne le premier clip après les autres directives (panneau de plugin qui suit
  // la sélection).
  if (open === "select") {
    await nextFrames(30);
    const first = activeSequence(projectStore.get().project)?.tracks.find((t) => t.clips.length > 0)
      ?.clips[0];
    if (first) selectClips([first.id]);
  }
  // `voice:clean` : nettoie la voix du clip sélectionné ; `voice:hold` : tient l'avant / après.
  if (open.startsWith("voice:")) {
    const { cleanVoice, holdRawVoice } = await import("../project/audioClean");
    const { selectionStore } = await import("../state/selection");
    const ids = new Set(selectionStore.get().clips);
    const clips =
      activeSequence(projectStore.get().project)
        ?.tracks.flatMap((t) => t.clips)
        .filter((c) => ids.has(c.id)) ?? [];
    if (open === "voice:clean") await cleanVoice(clips, 0.6);
    if (open === "voice:hold") holdRawVoice(true);
  }
  // Viewer détaché (0.3.3) : sa fenêtre s'ouvre sur l'autre écran s'il y en a un.
  if (open.startsWith("viewer")) await detachViewer();
  // `viewer:play` : lance aussi la lecture (images présentées dans la fenêtre détachée) ;
  // `viewer:back` : puis rattache au bout de 3 s, en pleine lecture.
  if (open === "viewer:play" || open === "viewer:back") runAction("playback.toggle");
  if (open === "viewer:back") setTimeout(attachViewer, 3000);
}

async function captureEffects(): Promise<void> {
  const { run } = await import("../project/dispatch");
  const { tileCommands } = await import("../project/effects");
  const { newId } = await import("../lib/store");
  await nextFrames(30);
  const sequence = activeSequence(projectStore.get().project);
  const track = sequence?.tracks.find((t) => t.clips.some((c) => c.source.type === "media"));
  const clip = track?.clips.find((c) => c.source.type === "media");
  if (!sequence || !track || !clip) return;
  const tiles = [
    { id: "color", kind: "color", preset: null },
    { id: "vignette", kind: "vignette", preset: null },
    { id: "filter", kind: "filter", preset: "cinema" },
  ] as const;
  for (const tile of tiles) {
    await run("effects.history.add", tileCommands(tile, [clip], sequence, 0));
  }
  await run("effects.history.add", [
    { type: "SetSpeedCurve", clips: [clip.id], preset: "impact", ripple: true },
  ]);
  // Un nul sur une piste vidéo libre au-dessus, parent du clip.
  const nullId = newId();
  const nullTrack = newId();
  await run("effects.history.add", [
    { type: "AddTrack", id: nullTrack, kind: "video", index: null },
    {
      type: "AddNull",
      id: nullId,
      track: nullTrack,
      at: clip.timeline_start,
      duration: clip.duration,
    },
    { type: "SetParent", clips: [clip.id], parent: nullId },
  ]);
  selectClips([clip.id]);
}

async function captureMarkers(): Promise<void> {
  const { addMarker } = await import("../project/editing");
  const { seekTo } = await import("../project/playhead");
  const seq = () => activeSequence(projectStore.get().project);
  const place = async (seconds: number, label: string) => {
    seekTo(seconds);
    await nextFrames(10);
    addMarker(label);
    await nextFrames(20);
  };
  const clip = seq()?.tracks.find((t) => t.clips.length > 0)?.clips[0];
  if (!clip) return;
  await place(1, "Clip");
  const audio = seq()
    ?.tracks.filter((t) => t.kind === "audio")
    .flatMap((t) => t.clips)[0];
  if (audio) selectClips([audio.id]);
  await place(3, "Son");
  selectClips([]);
  // Après la fin du clip : sans clip sous la tête, le marqueur va sur la règle.
  await place(flicksToSeconds(clip.timeline_start + clip.duration) + 2, "Règle");
  // Le marqueur « Son » sélectionné : son nom s'affiche en étiquette.
  const son = seq()?.markers.find((m) => m.label === "Son");
  if (son) selectMarker(son.id);
  seekTo(0.5);
}

/**
 * `VITE_CAPTURE_OPEN=transition` (avec deux vidéos) : fondu sur la première coupe, sélectionné
 * (poignées des bords), puis l'aperçu du bord droit glissé (fonctions du vrai geste), puis la
 * transaction du relâchement. Titres de fenêtre `capture:<n>-<nom>` comme `medias`.
 */
export async function captureTransition(): Promise<void> {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const { addTransition } = await import("../project/retouch");
  const { run } = await import("../project/dispatch");
  const { selectTransition } = await import("../state/selection");
  const { captureOverlayStore } = await import("./captureOverlay");
  const { EMPTY_OVERLAY } = await import("../components/timeline/draw");
  const { moveTransitionEdge, startTransitionEdge, transitionEdgeCommands, transitionTip } =
    await import("../components/timeline/transitionEdge");
  const win = getCurrentWindow();
  let n = 0;
  const show = async (name: string) => {
    await nextFrames(30);
    n += 1;
    await win.setTitle(`capture:${String(n).padStart(2, "0")}-${name}`);
    await new Promise((r) => setTimeout(r, 3000));
  };
  const videoTrack = () =>
    activeSequence(projectStore.get().project)?.tracks.find(
      (t) => t.kind === "video" && t.clips.length > 1,
    );
  const left = videoTrack()?.clips[0];
  if (!left || !(await addTransition(left.id, "crossfade", 1))) return;
  await nextFrames(10);
  const track = videoTrack();
  const tr = track?.transitions?.[0];
  const fps = activeSequence(projectStore.get().project)?.fps;
  if (!track || !tr || !fps) return;
  const d = startTransitionEdge(track, tr.id, "end", 0);
  if (!d) return;
  // Vue rapprochée sur la coupe : la transition fait une centaine de pixels.
  const { setView } = await import("../components/timeline/viewState");
  setView((v) => ({ ...v, pxPerSecond: 120, scrollX: Math.max(0, d.cut - 5) }));
  selectClips([]);
  selectTransition(tr.id);
  await show("transition-selectionnee");
  // Bord droit tiré de 1 s vers la droite : 3 s prévues (aperçu seul, rien n'est envoyé).
  const seconds = moveTransitionEdge(d, 100, d.cut + d.origin / 2 + 1, fps);
  captureOverlayStore.set({
    ...EMPTY_OVERLAY,
    transitionDrag: { id: tr.id, seconds, label: transitionTip(seconds, fps) },
  });
  await show("transition-bord-glisse");
  captureOverlayStore.set(null);
  await run("history.transitionParams", transitionEdgeCommands(d));
  await show("transition-relachee");
  await win.setTitle("capture:fin");
}

/**
 * `VITE_CAPTURE_OPEN=medias` (avec un DOSSIER dans `VITE_CAPTURE_MEDIA`) : panneau Médias en
 * liste, regroupé par dossier, puis filtré (vidéo, puis vidéo verticale).
 */
export async function captureMedias(): Promise<void> {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const { filtersStore, groupedStore } = await import("../components/media/MediaPanel");
  const { NO_FILTERS } = await import("../components/media/mediaList");
  const win = getCurrentWindow();
  let n = 0;
  const show = async (name: string) => {
    await nextFrames(30);
    n += 1;
    await win.setTitle(`capture:${String(n).padStart(2, "0")}-${name}`);
    await new Promise((r) => setTimeout(r, 2500));
  };
  selectClips([]);
  showLibraryTab("media");
  await show("medias-liste");
  groupedStore.set(true);
  await show("medias-dossiers");
  filtersStore.set({ ...NO_FILTERS, kind: "video" });
  await show("medias-filtre-video");
  filtersStore.set({ ...NO_FILTERS, kind: "video", orientation: "portrait" });
  await show("medias-filtre-verticale");
  await win.setTitle("capture:fin");
}

/**
 * `VITE_CAPTURE_OPEN=panels` : audit des panneaux de réglage (Inspector chargé d'animation,
 * Transitions, texte), titre de
 * fenêtre `capture:<n>-<nom>` comme `sequence`. Le compte « Pro » n'existe qu'en mémoire.
 */
export async function capturePanels(): Promise<void> {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const { addText } = await import("../components/text/textActions");
  const win = getCurrentWindow();
  let n = 0;
  const show = async (name: string, hold = 2500) => {
    await nextFrames(30);
    n += 1;
    await win.setTitle(`capture:${String(n).padStart(2, "0")}-${name}`);
    await new Promise((r) => setTimeout(r, hold));
  };
  const clips = () =>
    activeSequence(projectStore.get().project)?.tracks.flatMap((t) => t.clips) ?? [];
  const video = clips()[0];
  if (!video) return;
  switchWorkspace("editing");
  selectClips([video.id]);
  await show("inspector-nu");
  const { run } = await import("../project/dispatch");
  await run("history.setProp", [
    { type: "SetKeyframe", clip: video.id, prop: "scale", time: 0, value: 1, easing: null },
    {
      type: "SetKeyframe",
      clip: video.id,
      prop: "scale",
      time: 2 * 705_600_000,
      value: 1.2,
      easing: null,
    },
  ]);
  selectClips([video.id]);
  await show("inspector-animation");
  showLibraryTab("transitions");
  await show("bibliotheque-transitions");
  drawerStore.set(null);
  switchWorkspace("editing");
  addText();
  await nextFrames(20);
  await show("inspector-texte");
  selectClips([video.id]);
  await win.setTitle("capture:fin");
}

function nextFrames(count: number): Promise<void> {
  return new Promise((resolve) => {
    const step = (left: number) =>
      left === 0 ? resolve() : requestAnimationFrame(() => step(left - 1));
    step(count);
  });
}

/**
 * `VITE_CAPTURE_OPEN=sequence` : audit visuel sans clic. L'app enchaîne les écrans (accueil,
 * montage, palette, tiroirs, layouts), en sombre puis en clair, et annonce chacun
 * dans le titre de la fenêtre (`capture:<n>-<nom>`). Un script capture la fenêtre à chaque
 * changement de titre. `capture:resize` laisse le temps de redimensionner la fenêtre ; le cycle
 * recommence ensuite à la nouvelle taille.
 */
export async function captureSequence(): Promise<void> {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const { setTheme } = await import("../styles/theme");
  const { homeStore } = await import("../state/home");
  const win = getCurrentWindow();
  let n = 0;
  const show = async (name: string, hold = 2500) => {
    await nextFrames(30);
    n += 1;
    await win.setTitle(`capture:${String(n).padStart(2, "0")}-${name}`);
    await new Promise((r) => setTimeout(r, hold));
  };
  const reset = () => {
    paletteOpen.set(false);
    drawerStore.set(null);
  };
  const cycle = async (label: string) => {
    for (const theme of ["dark", "light"] as const) {
      setTheme(theme);
      const tag = `${label}-${theme}`;
      reset();
      homeStore.set(true);
      await show(`${tag}-accueil`);
      leaveHome();
      switchWorkspace("editing");
      await show(`${tag}-montage`);
      const first = activeSequence(projectStore.get().project)?.tracks.find(
        (t) => t.clips.length > 0,
      )?.clips[0];
      if (first) selectClips([first.id]);
      await show(`${tag}-montage-selection`);
      selectClips([]);
      paletteOpen.set(true);
      await show(`${tag}-palette`);
      paletteOpen.set(false);
      setAgentCollapsed(false);
      await show(`${tag}-agent`);
      setAgentCollapsed(true);
      for (const drawer of ["media", "text", "transcript", "transitions"]) {
        showLibraryTab(drawer);
        await show(`${tag}-bibliotheque-${drawer}`);
      }
      drawerStore.set(null);
      for (const workspace of ["export"]) {
        switchWorkspace(workspace);
        await show(`${tag}-layout-${workspace}`);
      }
      switchWorkspace("editing");
    }
  };
  await cycle("large");
  await show("resize", 6000);
  await cycle("etroit");
  await win.setTitle("capture:fin");
}
