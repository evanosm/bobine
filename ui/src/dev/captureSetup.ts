import { runAction } from "../actions/registry";
import { paletteOpen, paletteSeed } from "../actions/useAppActions";
import { runAgentAction } from "../components/ai/agentView";
import { closeExport, openExport } from "../components/export/exportSession";
import { exportQueueStore } from "../components/export/exportStore";
import type { TextCategory } from "../components/text/textTiles";
import { attachViewer, detachViewer } from "../components/viewer/viewerWindow";
import { confirmInstall, fetchFromMarketplace } from "../extensions/extensions";
import i18n from "../i18n";
import {
  drawerStore,
  openPanel,
  setAgentCollapsed,
  showLibraryTab,
  switchWorkspace,
} from "../layout/store";
import { leaveHome } from "../project/files";
import { importPaths } from "../project/importFiles";
import { sequenceEnd } from "../project/placement";
import { seekTo } from "../project/playhead";
import type { SafeZone } from "../project/textPresets";
import { activeSequence, projectStore } from "../project/useProject";
import { mediaDragStore } from "../state/mediaDrag";
import { whenMediaReady } from "../state/osDrop";
import { selectClips, selectionStore, selectMarker } from "../state/selection";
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
  // (conversation flottante), layout (`workspace:editing`), export sur la scène (`export`, `export:render`), « Mes extensions » (`plugins`), onglet
  // de plugin (`tab:plugin:<id>:<panneau>`), panneau sur la scène (`stage:<id>:<panneau>`). Plusieurs directives : séparées par des virgules.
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
  if (open.startsWith("share:")) await captureShare(open);
  if (open === "palette") paletteOpen.set(true);
  if (open.startsWith("palette:")) {
    paletteSeed.set(open.slice(8));
    paletteOpen.set(true);
  }
  if (open.startsWith("tab:")) showLibraryTab(open.slice(4));
  // `text:<catégorie>` : tiroir Texte ouvert sur une catégorie (titles, subtitles, animated, shapes).
  if (open.startsWith("text:")) {
    const { showTextCategory } = await import("../components/text/TextPanel");
    showTextCategory(open.slice(5) as TextCategory);
    showLibraryTab("text");
  }
  // `safezone:<zone>` : repère de zone sûre affiché dans le viewer (tiktok, reels, shorts, title).
  if (open.startsWith("safezone:")) {
    const { safeZoneStore } = await import("../components/viewer/ViewerOverlay");
    safeZoneStore.set(open.slice(9) as SafeZone);
  }
  // `stage:<id>:<panneau>` : panneau `stage` d’un plugin installé posé sur la scène (0.6.5).
  if (open.startsWith("stage:")) {
    const [extension = "", panel = ""] = open.slice(6).split(":");
    const { openStage } = await import("../extensions/stage");
    openStage({ extension, panel });
  }
  // `install:<id>@<version>` : télécharge, vérifie et installe depuis la marketplace (essai sans clic).
  if (open.startsWith("install:")) {
    const [id = "", version = ""] = open.slice(8).split("@");
    await fetchFromMarketplace(id, version);
    await confirmInstall();
  }
  // `transcribe` ou `transcribe:<recherche>` : la fenêtre « Transcrire » sur le premier média, liste
  // des langues ouverte avec la recherche tapée dans la page (essai sans clic).
  if (open.startsWith("transcribe")) {
    const { transcribePrompt } = await import("../components/ai/models");
    // Le premier média peut arriver après la mise en place : on l'attend (10 s au plus).
    for (let i = 0; i < 600 && !projectStore.get().project?.media[0]; i++) await nextFrames(1);
    const media = projectStore.get().project?.media[0];
    if (media) transcribePrompt.set({ media: media.id });
    await nextFrames(60);
    const field = document.querySelector<HTMLInputElement>("[data-capture-language]");
    field?.focus();
    const query = open.slice("transcribe:".length);
    if (field && query) {
      await nextFrames(10);
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, query);
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }
  }
  if (open === "plugins") runAction("plugins.manage");
  // `run:<action>` : déclenche une action après la mise en place (essai d'un plugin sans clic).
  if (open.startsWith("run:")) {
    await nextFrames(60);
    runAction(open.slice(4));
  }
  if (open.startsWith("drawer:")) openPanel(open.slice(7));
  // `seek:<secondes>` : tête de lecture posée là (aperçu des compositions HyperFrames, 0.9).
  if (open.startsWith("seek:")) {
    await nextFrames(30);
    seekTo(Number(open.slice(5)));
  }
  // `speed:ramp` : courbe « Impact » sur le premier clip choisi, puis la courbe sur le clip (UX-2).
  if (open === "speed:ramp") {
    const { setSpeedPreset } = await import("../project/retouch");
    const id = selectionStore.get().clips[0];
    if (id) setSpeedPreset([id], "impact", true);
    await nextFrames(30);
    runAction("timeline.speedCurve");
  }
  // `paste:attributes` (au moins deux médias vidéo) : flou et vignette sur le premier clip, copié,
  // puis tous les clips vidéo choisis et « Coller les attributs… » ouvert (UX-3).
  if (open === "paste:attributes") {
    const { run } = await import("../project/dispatch");
    const { copySelection } = await import("../project/editing");
    const id = selectionStore.get().clips[0];
    if (id) {
      await run("effects.history.add", [
        {
          type: "AddEffect",
          clips: [id],
          effect: "cap-fx1",
          kind: "gaussian_blur",
          preset: null,
          index: null,
        },
        {
          type: "AddEffect",
          clips: [id],
          effect: "cap-fx2",
          kind: "vignette",
          preset: null,
          index: null,
        },
      ]);
      await nextFrames(10);
      copySelection();
    }
    const seq = activeSequence(projectStore.get().project);
    const video = seq?.tracks.filter((t) => t.kind === "video").flatMap((t) => t.clips) ?? [];
    selectClips(video.map((c) => c.id));
    await nextFrames(10);
    runAction("edit.pasteAttributes");
  }
  // `lane:curve` (avec `tracks`) : zoom adouci de 1 s à 4 s sur le premier clip, lignes de keyframes
  // dépliées, courbe de l'échelle ouverte contre sa ligne, vue Vitesse (UX-4).
  if (open === "lane:curve") {
    const { run } = await import("../project/dispatch");
    const { laneCurveStore } = await import("../components/timeline/laneCurve");
    const id = selectionStore.get().clips[0];
    if (id) {
      const second = 705_600_000;
      await run("history.editKeyframe", [
        {
          type: "SetKeyframe",
          clip: id,
          prop: "scale",
          time: second,
          value: 1,
          easing: { type: "ease_in_out" },
        },
        {
          type: "SetKeyframe",
          clip: id,
          prop: "scale",
          time: 4 * second,
          value: 1.4,
          easing: { type: "ease_in_out" },
        },
      ]);
      await nextFrames(20);
      runAction("keyframes.toggleLanes");
      await nextFrames(20);
      laneCurveStore.set({ clip: id, prop: "scale", mode: "speed" });
    }
  }
  // `effects:search:<texte>` : le panneau Effets ouvert, la recherche tapée dans la page.
  if (open.startsWith("effects:search:")) {
    openPanel("effects");
    await nextFrames(30);
    const field = document.querySelector<HTMLInputElement>(
      `input[aria-label="${i18n.t("effects.search")}"]`,
    );
    if (field) {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(
        field,
        open.slice("effects:search:".length),
      );
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }
  }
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
  // `export` : la colonne Export et les cadres des formats sur l'image ; `export:render` ajoute un
  // rendu fictif à 38 % (pastille et règle assombrie sur la timeline), sans rien encoder.
  if (open === "export") openExport();
  if (open === "export:render") captureRender();
  // `tracks` : la timeline en mode Pistes ; `band:proposal` : une proposition de Bob fictive
  // (trois silences hachurés, pastille « Retirer » dans la bande), rien d'appliqué (Scène, 0.6.1).
  if (open === "tracks") await captureTracks();
  if (open === "band:proposal") await captureBandProposal();
  if (open.startsWith("agent:") && open !== "agent:skills") await captureAgentStates(open);
  if (open.startsWith("derush") || open.startsWith("style:")) await captureDerush(open);
  if (open === "sequence") await captureSequence();
  if (open === "panels") await capturePanels();
  if (open === "medias") await captureMedias();
  if (open === "transition") await captureTransition();
  // `lift` (tiroir Texte ouvert) : la 3e vignette soulevée au-dessus de l'image, zone de dépôt
  // affichée (`DragLift`), sans relâcher ; le pointeur est simulé dans la page, pas sur la machine.
  if (open === "lift") await captureLift();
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
  // `shape` (0.6) : une étoile en dégradé avec contour, tracé progressif animé (0 → 1 en 1 s),
  // rotation continue et flotter, sélectionnée, tête de lecture à 0,6 s ; `shape:behaviors` fait
  // ensuite défiler l'Inspector jusqu'aux comportements.
  if (open === "shape" || open === "shape:behaviors")
    await captureShape(open === "shape:behaviors");
  // `svg` (0.6-D) : le premier clip (un SVG) zoomé à 300 %, net ; `svg:layers` le décompose ensuite
  // en calques (formes et calques images rattachés à un nul) et sélectionne une forme.
  if (open === "svg" || open === "svg:layers") await captureSvg(open === "svg:layers");
  // `markers` : un marqueur sur le clip vidéo, un sur le son (sélectionné), un sur la règle.
  if (open === "markers") await captureMarkers();
  // `scene:text` (Scène, 0.6.1) : un texte au style « Bandeau noir » posé en bas à gauche par la
  // grille, sélectionné, tête de lecture à 0,5 s (mini-barre au-dessus, onglet Texte de
  // l'Inspector) ; `scene:frame` : puis l'onglet Cadre (grille de position) ; `scene:video` : le
  // premier clip vidéo sélectionné à 1 s (mini-barre Scinder, Vitesse, Fondu).
  if (open === "scene:text" || open === "scene:frame")
    await captureSceneText(open === "scene:frame");
  if (open === "scene:video") await captureSceneVideo();
  // Plan de travail (0.6.2) : `canvas:title` pose un titre qui entre par le côté droit (à moitié hors
  // cadre, sélectionné : mini-barre sur la toile), `canvas:image` agrandit la vidéo à 160 %,
  // `canvas:zoom` fait les deux puis zoome le viewer à 100 %.
  if (open === "canvas:title" || open === "canvas:image" || open === "canvas:zoom")
    await captureCanvas(open.slice(7));
  // Inspector par nature (Scène, 0.6.1) : `scene:audio` choisit le premier son, `scene:multi` une vidéo
  // et un texte posé pour l'occasion (valeurs mêlées), `scene:fx` pose un effet sur la vidéo choisie et
  // le déplie (préréglages rendus) ; `inspector:<onglet>` ouvre ensuite cet onglet (`effects`, `animation`…).
  if (open === "scene:audio") await captureSceneAudio();
  if (open === "scene:multi") await captureSceneMulti();
  if (open === "scene:fx") await captureSceneEffect();
  if (open.startsWith("inspector:")) await captureInspectorTab(open.slice(10));
  // `row:<nature>` déplie la ligne fixe de l'Inspector qui porte ce nom (`fade`, `speed`, `entry`…).
  if (open.startsWith("row:")) {
    await nextFrames(30);
    document
      .querySelector<HTMLButtonElement>(`aside [data-row^="${open.slice(4)}:"] > button`)
      ?.click();
  }
  // `autolayout` (0.6-G) : liste à puces + bouton posés, la liste sélectionnée (section
  // Autolayout), tête de lecture à 0,7 s (2 puces sur 3, place de la 3e gardée).
  if (open === "autolayout") await captureAutolayout();
  if (open === "keyframes" || open === "keyframes:speed") await captureKeyframes(open);
  // `fx` (0.5) : couleur, vignette, filtre et courbe de vitesse « Impact » sur le premier clip vidéo, puis un
  // objet nul qui en devient le parent ; le clip reste sélectionné (section Effets et Vitesse de l'Inspector).
  if (open === "fx") await captureEffects();
  // `fxlayer` (0.6-F) : une vignette « Cinéma » sur la piste du premier clip, un calque d'effets
  // « Noir et blanc » au-dessus, sélectionné (section Effets de l'Inspector). `fxtrack` : puis les
  // effets de la piste dans l'Inspector.
  if (open === "fxlayer" || open === "fxtrack") await captureEffectLayer(open === "fxtrack");
  // `camera` (0.6-C) : une caméra au-dessus de tout, zoom lent et roulis, tête de lecture au milieu,
  // caméra sélectionnée (cadre dans le viewer, Inspector du cadre). `camera:layer` : puis le
  // premier clip vidéo sélectionné, en profondeur 1 (section Caméra de l'Inspector).
  if (open === "camera" || open === "camera:layer") await captureCamera(open === "camera:layer");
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
  // `play` : lecture dans la fenêtre principale (essai 0.9, sonde HF).
  if (open === "play") runAction("playback.toggle");
  if (open.startsWith("viewer")) await detachViewer();
  // `viewer:play` : lance aussi la lecture (images présentées dans la fenêtre détachée) ;
  // `viewer:back` : puis rattache au bout de 3 s, en pleine lecture.
  if (open === "viewer:play" || open === "viewer:back") runAction("playback.toggle");
  if (open === "viewer:back") setTimeout(attachViewer, 3000);
}

/**
 * Partage par lien, sans compte ni serveur : un compte Pro fictif (reposé si l'app relit le
 * vrai), puis `share:converting` (version web fabriquée sur la machine, 42 %), `share:new` (envoi
 * à 42 %, lien déjà copiable), `share:preparing` (envoyé, version
 * web en préparation), `share:ready` (prête à regarder), `share:free` (offre Gratuite : la
 * fenêtre explique) ou `share:before` (« Exporter et partager » refusé avant le rendu : stockage
 * plein). `share:account` pose seulement le compte (`export,share:account` : bouton « Exporter et
 * partager » de la colonne) ; `export` avant une autre directive ouvre la colonne derrière.
 */
async function captureShare(open: string): Promise<void> {
  const { accountStore } = await import("../components/account/account");
  const share = await import("../components/share/share");
  const free = open === "share:free";
  const sent = open === "share:preparing" || open === "share:ready";
  const converting = open === "share:converting";
  const fake = {
    configured: true,
    signed_in: true,
    email: "evan@exemple.fr",
    first_name: "Evan",
    access: free
      ? { status: "free", reason: "no_account" }
      : { status: "active", claims: { sub: "capture", plan: "pro", seats: 1, credits: 1500 } },
    pricing_available: true,
    mcp_allowed: false,
  };
  // Compte fictif incomplet (dev seulement) : seuls `plan` et `status` sont lus ici.
  const keep = () => {
    if (accountStore.get() !== (fake as never)) accountStore.set(fake as never);
  };
  keep();
  accountStore.subscribe(keep);
  if (open === "share:account") return;
  // `share:consent` : envoi refusé, le compte n'a pas donné l'accord (bouton vers /accord).
  if (open === "share:consent") {
    share.shareDialogStore.set({
      path: "/exports/Lancement printemps.mp4",
      task: null,
      starting: false,
      error: { code: "consent_required", used: null, limit: null, detail: "" },
    });
    return;
  }
  if (open === "share:before") {
    share.shareDialogStore.set({
      path: "",
      task: null,
      starting: false,
      before: true,
      error: { code: "quota", used: 9_400_000_000, limit: 10_000_000_000, detail: "" },
    });
    return;
  }
  share.uploadsStore.set({
    capture: {
      task: "capture",
      fileId: converting ? null : "f1",
      name: "Lancement printemps.mp4",
      bytes: 1_240_000_000,
      progress: sent ? 1 : 0.42,
      etaS: sent || converting ? null : 190,
      state: converting ? "preparing" : sent ? "sent" : "uploading",
      link: converting
        ? null
        : {
            id: "l1",
            slug: "a1AbCdEfGhIjKlMnOpQrSt",
            url: "https://genez.app/v/a1AbCdEfGhIjKlMnOpQrSt",
          },
      linkError: null,
      web: open === "share:ready" ? "ready" : sent ? "pending" : "uploading",
      error: null,
    },
  });
  share.shareDialogStore.set({
    path: "/exports/Lancement printemps.mp4",
    task: free ? null : "capture",
    error: null,
    starting: false,
  });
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

async function captureCamera(layer: boolean): Promise<void> {
  const { run } = await import("../project/dispatch");
  const { seekTo } = await import("../project/playhead");
  const { CAMERA_PRESETS, cameraPresetCommands } = await import("../project/cameraPresets");
  const { cameraLinkCommands } = await import("../project/camera");
  await nextFrames(30);
  seekTo(0);
  runAction("camera.add");
  await nextFrames(30);
  const sequence = activeSequence(projectStore.get().project);
  const camera = sequence?.tracks.flatMap((t) => t.clips).find((c) => c.source.type === "camera");
  const video = sequence?.tracks.flatMap((t) => t.clips).find((c) => c.source.type === "media");
  const zoom = CAMERA_PRESETS.find((p) => p.id === "slow_zoom");
  if (!sequence || !camera || !zoom) return;
  await run("history.cameraPreset", cameraPresetCommands(zoom, camera, 0, sequence), {
    name: "capture",
  });
  await run("history.cameraFrame", [
    { type: "SetClipProp", clip: camera.id, prop: "rotation", value: 4 },
    { type: "SetClipProp", clip: camera.id, prop: "position", value: { x: 160, y: -40 } },
  ]);
  seekTo(flicksToSeconds(camera.timeline_start + camera.duration / 2));
  if (layer && video) {
    await run("history.cameraLink", cameraLinkCommands([video.id], { depth: 1 }));
    selectClips([video.id]);
  } else selectClips([camera.id]);
}

async function captureEffectLayer(showTrack: boolean): Promise<void> {
  const { run } = await import("../project/dispatch");
  const { newId } = await import("../lib/store");
  const { selectTrack } = await import("../state/selection");
  await nextFrames(30);
  const sequence = activeSequence(projectStore.get().project);
  const track = sequence?.tracks.find((t) => t.clips.some((c) => c.source.type === "media"));
  const clip = track?.clips.find((c) => c.source.type === "media");
  if (!sequence || !track || !clip) return;
  await run("effects.history.addTrack", [
    {
      type: "AddTrackEffect",
      track: track.id,
      effect: newId(),
      kind: "vignette",
      preset: "cinema",
    },
  ]);
  selectClips([clip.id]);
  runAction("effects.addLayer");
  await nextFrames(30);
  const layer = activeSequence(projectStore.get().project)
    ?.tracks.flatMap((t) => t.clips)
    .find((c) => c.source.type === "adjustment");
  if (!layer) return;
  await run("effects.history.add", [
    { type: "AddEffect", clips: [layer.id], effect: newId(), kind: "filter", preset: "mono" },
  ]);
  if (showTrack) selectTrack(track.id);
  else selectClips([layer.id]);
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
      openExport();
      await show(`${tag}-export`);
      closeExport();
    }
  };
  await cycle("large");
  await show("resize", 6000);
  await cycle("etroit");
  await win.setTitle("capture:fin");
}

/**
 * `VITE_CAPTURE_OPEN=keyframes` (0.6-A) : le premier clip animé en position et en échelle, ses
 * lignes dépliées, les deux keyframes d'échelle choisies (poignées de bord du bloc), la tête de
 * lecture entre deux keyframes (chemin de mouvement, auto-key), la ligne Position ouverte dans
 * l'Inspector avec ses courbes ; `keyframes:speed` passe le graphe en vitesse. Les « clics »
 * sont des `click()` du DOM de l'app, aucun événement de la machine.
 */
async function captureKeyframes(open: string): Promise<void> {
  const video = activeSequence(projectStore.get().project)
    ?.tracks.flatMap((t) => t.clips)
    .find((c) => c.source.type === "media");
  if (!video) return;
  const { run } = await import("../project/dispatch");
  const S = 705_600_000;
  await run("history.setProp", [
    {
      type: "SetKeyframe",
      clip: video.id,
      prop: "position",
      time: 0,
      value: { x: -500, y: -220 },
      easing: { type: "linear" },
    },
    {
      type: "SetKeyframe",
      clip: video.id,
      prop: "position",
      time: S,
      value: { x: 300, y: -160 },
      easing: { type: "ease_out" },
    },
    {
      type: "SetKeyframe",
      clip: video.id,
      prop: "position",
      time: 2 * S,
      value: { x: 360, y: 240 },
      easing: { type: "ease_in_out" },
    },
    { type: "SetKeyframe", clip: video.id, prop: "scale", time: 0, value: 0.5, easing: null },
    { type: "SetKeyframe", clip: video.id, prop: "scale", time: 2 * S, value: 0.6, easing: null },
  ]);
  selectClips([video.id]);
  runAction("keyframes.toggleLanes");
  const { selectKeyframes } = await import("../project/keyframes");
  selectKeyframes([
    { clip: video.id, prop: "scale", time: 0 },
    { clip: video.id, prop: "scale", time: 2 * S },
  ]);
  const { seekTo } = await import("../project/playhead");
  seekTo(flicksToSeconds(video.timeline_start) + 0.5);
  for (let i = 0; i < 4; i++) runAction("timeline.zoomIn");
  await new Promise((r) => setTimeout(r, 1500));
  const i18n = (await import("../i18n")).default;
  const button = (text: string) =>
    [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === text);
  for (const b of document.querySelectorAll<HTMLButtonElement>(
    '[data-row^="motion."] > button[aria-expanded="false"]',
  ))
    b.click();
  await nextFrames(10);
  button(i18n.t("keyframes.graph.title"))?.click();
  await nextFrames(10);
  if (open === "keyframes:speed") button(i18n.t("keyframes.graph.modes.speed"))?.click();
  await nextFrames(10);
  button(i18n.t("keyframes.graph.title"))?.scrollIntoView({ block: "start" });
}

async function captureShape(scrollToBehaviors: boolean): Promise<void> {
  const { run } = await import("../project/dispatch");
  const { newId } = await import("../lib/store");
  const { addShapeCommands, defaultShape, makePaint } = await import("../project/shapes");
  const { seekTo } = await import("../project/playhead");
  await nextFrames(30);
  const project = projectStore.get().project;
  const sequence = activeSequence(project);
  if (!project || !sequence) return;
  const base = defaultShape("star", sequence);
  const side = Math.min(sequence.width, sequence.height) * 0.25;
  const shape = {
    ...base,
    fill: makePaint("linear_gradient", "#E5484D", "#FFB800", { width: side, height: side }, 60),
    stroke: {
      paint: { type: "solid" as const, color: "#FFFFFF" },
      width: { type: "static" as const, value: 8 },
      join: "round" as const,
      cap: "round" as const,
    },
  };
  const added = addShapeCommands(project, 0, shape, { x: 0, y: 0 });
  if (!added) return;
  const second = 705_600_000;
  const trim = (time: number, value: number) => ({
    type: "SetKeyframe" as const,
    clip: added.clip,
    prop: "trim_end" as const,
    time,
    value,
    easing: { type: "ease_out" as const },
  });
  await run("history.addShape", [
    ...added.commands,
    trim(0, 0),
    trim(second, 1),
    {
      type: "AddBehavior",
      clips: [added.clip],
      behavior: newId(),
      kind: "spin",
      params: { speed: 30 },
    },
    { type: "AddBehavior", clips: [added.clip], behavior: newId(), kind: "float", params: {} },
  ]);
  selectClips([added.clip]);
  seekTo(0.6);
  if (scrollToBehaviors) {
    await nextFrames(30);
    document
      .querySelector('[data-section="inspector.behaviors"]')
      ?.scrollIntoView({ block: "start" });
  }
}

async function captureAutolayout(): Promise<void> {
  const { run } = await import("../project/dispatch");
  const { groupPresetCommands } = await import("../project/groupPresets");
  const { seekTo } = await import("../project/playhead");
  const { tk } = await import("../i18n");
  await nextFrames(30);
  const texts: Record<string, string> = {};
  for (const key of ["button", "tag", "bullet1", "bullet2", "bullet3", "name", "role"]) {
    texts[key] = tk(`group.samples.${key}`);
  }
  const project = projectStore.get().project;
  if (!project) return;
  const button = groupPresetCommands(project, "button", 0, texts);
  if (button) await run("history.addGroupPreset", button.commands, { name: "button" });
  await nextFrames(10);
  const next = projectStore.get().project;
  const list = next ? groupPresetCommands(next, "bullets", 0, texts) : null;
  if (!list) return;
  await run("history.addGroupPreset", list.commands, { name: "bullets" });
  // Le bouton en haut, la liste à gauche : deux groupes distincts à l'image.
  if (button) {
    await run("history.editGroup", [
      { type: "SetClipProp", clip: button.group, prop: "position", value: { x: 420, y: -280 } },
      { type: "SetClipProp", clip: list.group, prop: "position", value: { x: -380, y: 40 } },
      // Marges et fond : les zones d'écart et de marges se voient autour de la liste.
      ...(["top", "right", "bottom", "left"] as const).map((side) => ({
        type: "SetClipProp" as const,
        clip: list.group,
        prop: { layout_padding: { side } },
        value: 32,
      })),
      {
        type: "SetGroupBackground",
        group: list.group,
        background: {
          fill: { type: "solid", color: "#111111CC" },
          stroke: null,
          corner_radius: { type: "static", value: 16 },
        },
      },
    ]);
  }
  selectClips([list.group]);
  seekTo(0.7);
}

async function captureSvg(decompose: boolean): Promise<void> {
  const { run } = await import("../project/dispatch");
  await nextFrames(30);
  const sequence = activeSequence(projectStore.get().project);
  const clip = sequence?.tracks.flatMap((t) => t.clips).find((c) => c.source.type === "media");
  if (!clip) return;
  await run("history.transform", [{ type: "SetClipProp", clip: clip.id, prop: "scale", value: 3 }]);
  selectClips([clip.id]);
  if (!decompose) return;
  await nextFrames(30);
  runAction("timeline.decomposeSvg");
  await new Promise((resolve) => setTimeout(resolve, 2000));
  const shape = activeSequence(projectStore.get().project)
    ?.tracks.flatMap((t) => t.clips)
    .find((c) => c.source.type === "shape");
  if (shape) selectClips([shape.id]);
}

/** Glisser d'une vignette du tiroir Texte, figé au-dessus de l'image (tiroir de la Scène, 0.6.1). */
async function captureLift(): Promise<void> {
  await nextFrames(90);
  const { rememberTile } = await import("../layout/DragLift");
  const { graphicDragStore } = await import("../state/graphicDrag");
  const tile = document.querySelectorAll<HTMLElement>("[data-library] [data-drawer-tile]")[2];
  const viewer = document.querySelector<HTMLElement>("[data-viewer-drop]")?.getBoundingClientRect();
  if (!tile || !viewer) return;
  const from = tile.getBoundingClientRect();
  rememberTile(tile, from.left + from.width / 2, from.top + from.height / 3);
  const x = viewer.left + viewer.width * 0.62;
  const y = viewer.top + viewer.height * 0.7;
  graphicDragStore.set({ item: { type: "text", template: "lowerThird" }, x, y, dropped: false });
}

/** `scene:text` / `scene:frame` : texte stylé et placé par la grille, sélectionné (Scène, 0.6.1). */
async function captureSceneText(frameTab: boolean): Promise<void> {
  const { addText } = await import("../components/text/textActions");
  const { run } = await import("../project/dispatch");
  const { seekTo } = await import("../project/playhead");
  const { lookStyle, cellPosition } = await import("../project/textPresets");
  const { graphicSizesStore } = await import("../project/graphicSizes");
  const i18n = (await import("../i18n")).default;
  await nextFrames(30);
  selectClips([]);
  seekTo(0.5);
  addText();
  await nextFrames(30);
  const sequence = activeSequence(projectStore.get().project);
  const text = sequence?.tracks.flatMap((t) => t.clips).find((c) => c.source.type === "text");
  if (!sequence || !text || text.source.type !== "text") return;
  await run("history.applyLook", [
    { type: "SetTextStyle", clips: [text.id], style: lookStyle("blackBand", 96) },
  ]);
  await nextFrames(30);
  // Taille mesurée par Rust après le style (bandeau compris) : la case en dépend.
  for (let i = 0; i < 60 && !(graphicSizesStore.get().get(text.id)?.width ?? 0); i++)
    await nextFrames(5);
  const size = graphicSizesStore.get().get(text.id) ?? { width: 0, height: 0 };
  await run("history.setProp", [
    {
      type: "SetClipProp",
      clip: text.id,
      prop: "position",
      value: cellPosition({ col: 0, row: 2 }, sequence, size),
    },
  ]);
  selectClips([text.id]);
  if (!frameTab) return;
  await nextFrames(30);
  const label = i18n.t("inspector.tabs.frame");
  [...document.querySelectorAll<HTMLButtonElement>('[role="radio"]')]
    .find((b) => b.textContent === label)
    ?.click();
}

/** `canvas:*` : titre à moitié hors du cadre, image agrandie, viewer zoomé (plan de travail, 0.6.2). */
async function captureCanvas(kind: string): Promise<void> {
  const { addText } = await import("../components/text/textActions");
  const { run } = await import("../project/dispatch");
  const { seekTo } = await import("../project/playhead");
  const { lookStyle } = await import("../project/textPresets");
  const { graphicSizesStore } = await import("../project/graphicSizes");
  await nextFrames(30);
  selectClips([]);
  seekTo(0.5);
  const sequence = activeSequence(projectStore.get().project);
  const video = sequence?.tracks
    .find((t) => t.kind === "video")
    ?.clips.find((c) => c.source.type === "media");
  if (!sequence || !video) return;
  if (kind !== "title") {
    await run("history.setProp", [
      { type: "SetClipProp", clip: video.id, prop: "scale", value: 1.6 },
    ]);
  }
  if (kind === "image") {
    selectClips([video.id]);
    return;
  }
  addText();
  await nextFrames(30);
  const text = activeSequence(projectStore.get().project)
    ?.tracks.flatMap((t) => t.clips)
    .find((c) => c.source.type === "text");
  if (!text) return;
  await run("history.applyLook", [
    { type: "SetTextStyle", clips: [text.id], style: lookStyle("blackBand", 96) },
  ]);
  await nextFrames(30);
  for (let i = 0; i < 60 && !(graphicSizesStore.get().get(text.id)?.width ?? 0); i++)
    await nextFrames(5);
  const size = graphicSizesStore.get().get(text.id) ?? { width: 0, height: 0 };
  // Centre sur le bord droit du cadre : la moitié du titre dépasse.
  await run("history.setProp", [
    {
      type: "SetClipProp",
      clip: text.id,
      prop: "position",
      value: { x: Math.round(sequence.width / 2 - size.width * 0.15), y: 120 },
    },
  ]);
  selectClips([text.id]);
  if (kind === "zoom") {
    const { setViewerZoom } = await import("../components/viewer/viewerView");
    await nextFrames(20);
    setViewerZoom(1);
  }
}

/** `scene:video` : le premier clip vidéo sélectionné, tête de lecture à 1 s (Scène, 0.6.1). */
async function captureSceneVideo(): Promise<void> {
  const { seekTo } = await import("../project/playhead");
  await nextFrames(30);
  const clip = activeSequence(projectStore.get().project)
    ?.tracks.find((t) => t.kind === "video")
    ?.clips.find((c) => c.source.type === "media");
  seekTo(1);
  if (clip) selectClips([clip.id]);
}

/** Rendu fictif pour les captures : une tâche « encodage à 38 % » sur toute la séquence. */
function captureRender(): void {
  const sequence = activeSequence(projectStore.get().project);
  const end = sequence ? sequenceEnd(sequence) : 0;
  exportQueueStore.set([
    {
      id: "capture-render",
      label: "YouTube 1080p",
      path: "/tmp/capture.mp4",
      range: { start: 0, end },
      status: { state: "encoding", progress: 0.38, eta_seconds: 64, fps: 120 },
    },
  ]);
}

/** `tracks` (Scène, 0.6.1) : la timeline en mode Pistes (la scène se réduit). */
async function captureTracks(): Promise<void> {
  const { settleMode } = await import("../components/timeline/timelineMode");
  await nextFrames(10);
  settleMode("tracks");
}

/**
 * `band:proposal` (Scène, 0.6.1) : une proposition de Bob fictive, trois silences retirés à 40,
 * 50 et 62 % de la séquence (zones hachurées dans la bande et dans les pistes, pastille « Retirer »).
 * Rien n'est appliqué sans clic.
 */
async function captureBandProposal(): Promise<void> {
  const [{ propose }, { default: i18n }, { formatDuration }] = await Promise.all([
    import("../project/proposal"),
    import("../i18n"),
    import("../components/export/exportStore"),
  ]);
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const end = sequenceEnd(sequence);
  const tracks = sequence.tracks.map((t) => t.id);
  const cuts = [0.4, 0.5, 0.62].map((at, i) => ({
    start: Math.round(end * at),
    end: Math.round(end * (at + 0.02 + i * 0.005)),
  }));
  const removed = cuts.reduce((sum, c) => sum + flicksToSeconds(c.end - c.start), 0);
  propose({
    label: i18n.t("silences.label", { removed: formatDuration(removed) }),
    origin: "ai",
    commands: cuts.map((c, i) => ({
      type: "RippleDeleteRange",
      tracks,
      start: c.start,
      end: c.end,
      id_prefix: `capture-cut-${i}`,
    })),
    cuts,
    changed: [],
    removedSeconds: removed,
    totalSeconds: flicksToSeconds(end),
    summary: [],
    adjust: null,
  });
}

/** `scene:audio` : le premier clip d'une piste audio sélectionné (Inspector d'un son). */
async function captureSceneAudio(): Promise<void> {
  await nextFrames(30);
  const clip = activeSequence(projectStore.get().project)?.tracks.find((t) => t.kind === "audio")
    ?.clips[0];
  if (clip) selectClips([clip.id]);
}

/** `scene:multi` : la première vidéo et un texte posé exprès, choisis ensemble (valeurs mêlées). */
async function captureSceneMulti(): Promise<void> {
  const { addText } = await import("../components/text/textActions");
  const { seekTo } = await import("../project/playhead");
  await nextFrames(30);
  selectClips([]);
  seekTo(1);
  addText();
  await nextFrames(30);
  const clips = activeSequence(projectStore.get().project)?.tracks.flatMap((t) => t.clips) ?? [];
  const video = clips.find((c) => c.source.type === "media");
  const text = clips.find((c) => c.source.type === "text");
  if (video && text) selectClips([video.id, text.id]);
}

/** `scene:fx` : un effet posé sur la première vidéo, choisie, onglet Effets (préréglages rendus). */
async function captureSceneEffect(): Promise<void> {
  const { applyTile, EFFECT_TILES } = await import("../project/effects");
  const { seekTo } = await import("../project/playhead");
  await nextFrames(30);
  const sequence = activeSequence(projectStore.get().project);
  const video = sequence?.tracks.find((t) => t.kind === "video")?.clips[0];
  const tile = EFFECT_TILES.find((t) => t.kind !== "punch_in");
  if (!sequence || !video || !tile) return;
  seekTo(1);
  await applyTile(tile, [video], sequence, 1);
  selectClips([video.id]);
  await captureInspectorTab("effects");
}

/** `inspector:<onglet>` : clique l'onglet de l'Inspector qui porte ce nom (dans la page). */
async function captureInspectorTab(tab: string): Promise<void> {
  await nextFrames(30);
  const label = (await import("../i18n")).tk(`inspector.tabs.${tab}`);
  [...document.querySelectorAll<HTMLButtonElement>('aside [role="radio"]')]
    .find((b) => b.textContent === label)
    ?.click();
}

/**
 * Dérush et habillage de la sélection (lots D3, E1), sans compte ni modèle (compte fictif posé
 * dans le magasin, la page seulement) :
 * - `derush` : moments posés sur le premier média (gardés, à voir, écartés, deux variantes,
 *   un à la main), panneau Dérush ouvert, premier moment choisi ;
 * - `derush:running` : le dérush en cours (étape « Découpage en moments ») ;
 * - `derush:preview` : une proposition de dérush fictive en aperçu (rien d'appliqué) ;
 * - `style:open` : la fenêtre « Habiller la sélection » ouverte sur le premier clip ;
 * - `style:ready` : un effet prêt, la pastille sur la pilule.
 */
async function captureDerush(open: string): Promise<void> {
  const [{ accountStore }, { derushStore }, { styleStore }, { run }] = await Promise.all([
    import("../components/account/account"),
    import("../components/derush/derush"),
    import("../components/ai/styleSelection"),
    import("../project/dispatch"),
  ]);
  accountStore.set({
    configured: true,
    signed_in: true,
    email: null,
    first_name: null,
    access: { status: "free", reason: "no_account" },
    pricing_available: false,
    mcp_allowed: false,
  });
  for (let i = 0; i < 600 && !projectStore.get().project?.media[0]?.info; i++) await nextFrames(1);
  const asset = projectStore.get().project?.media[0];
  if (!asset?.info) return;
  const second = 705_600_000;
  const length = asset.info.duration;
  const moments = [
    { at: 0.02, len: 3, kind: "favorite", label: "Accroche face caméra, voix posée" },
    { at: 0.14, len: 4, kind: "rejected", label: "Autre prise", group: "g1" },
    { at: 0.24, len: 4, kind: "favorite", label: "Phrase sur le prix, la plus nette", group: "g1" },
    { at: 0.36, len: 2.5, kind: "maybe", label: "Réaction qui fait sourire, un peu floue" },
    { at: 0.5, len: 5, kind: "rejected", label: "Plan bougé, exposition trop basse" },
    { at: 0.64, len: 3.5, kind: "favorite", label: "Démonstration du produit en main" },
    { at: 0.8, len: 2, kind: "maybe", label: "Fin possible", byHand: true },
  ] as const;
  const list = moments.map((m, i) => {
    const start = Math.round(length * m.at);
    return {
      type: "SetMediaRange" as const,
      media: asset.id,
      id: `cap-mom-${i}`,
      kind: m.kind,
      start,
      end: Math.min(length, start + Math.round(m.len * second)),
      label: m.label,
      group: "group" in m ? m.group : null,
      by_ai: !("byHand" in m),
    };
  });
  if (open === "derush:preview") {
    const proposal = {
      transaction: { label: "Dérush", origin: "ai" as const, commands: list },
      diff: { added: [], modified: [], removed: [], duration_before: 0, duration_after: 0 },
    };
    derushStore.set({
      phase: "preview",
      result: {
        proposal: proposal as unknown as import("../bindings").ValidProposal_Serialize,
        summary: "Sept moments dans ce rush : trois à garder, deux à revoir, deux à écarter.",
        moments: 7,
        kept: 3,
        maybe: 2,
        rejected: 2,
        credits: 6,
        credits_remaining: 412,
      },
    });
  } else if (open.startsWith("derush")) {
    await run("derush.history.favorite", list);
  }
  if (open === "derush:running") {
    derushStore.set({
      phase: "running",
      stage: "moments",
      watch: false,
      transcribe: false,
      cancelling: false,
    });
  }
  if (open.startsWith("derush")) {
    const { openDerush } = await import("../components/ai/useAgentActions");
    openDerush();
    await nextFrames(30);
    document.getElementById("moment-cap-mom-0")?.click();
    return;
  }
  const first = activeSequence(projectStore.get().project)?.tracks.find((t) => t.clips.length > 0)
    ?.clips[0];
  if (first) selectClips([first.id]);
  await nextFrames(20);
  if (open === "style:open") {
    styleStore.set((s) => ({ ...s, open: true, prompt: "Titre punchy sur la première phrase" }));
  }
  if (open === "style:ready") {
    styleStore.set((s) => ({
      ...s,
      phase: "ready",
      effect: "cap-effect",
      message: "Titre « Le prix qui change tout » posé sur la première phrase, avec un flash.",
      ask: null,
    }));
  }
}

/**
 * `agent:mcp` (0.6.3) : deux actions d'un agent externe fictives (la plus récente en carte, l'autre
 * repliée), `agent:proposal` : une proposition de Bob fictive avec la conversation ouverte,
 * `agent:working` : Bob au travail (étapes, réflexion). Rien n'est appliqué ; aucun compte requis
 * (compte fictif posé dans le magasin, la page seulement).
 */
async function captureAgentStates(open: string): Promise<void> {
  const [{ accountStore }, agent, conversation, { propose }, { tk }] = await Promise.all([
    import("../components/account/account"),
    import("../components/ai/agent"),
    import("../components/ai/conversation"),
    import("../project/proposal"),
    import("../i18n"),
  ]);
  await nextFrames(30);
  if (open === "agent:cursor" || open === "agent:cursor:thinking") {
    // Curseur de Bob posé au milieu de la fenêtre, une cible surlignée à côté (lit) ou rien
    // (réfléchit). Reposé toutes les 2 s : le curseur se cache seul après la dernière étape.
    const { cursorStore, AGENT_NAME } = await import("../components/ai/cursor");
    const show = () => {
      const x = Math.round(window.innerWidth * 0.42);
      const y = Math.round(window.innerHeight * 0.38);
      const reading = open === "agent:cursor";
      cursorStore.set({
        status: reading ? "reading" : "thinking",
        name: AGENT_NAME,
        x,
        y,
        highlight: reading ? { x: x - 140, y: y - 40, width: 120, height: 28 } : null,
        label: reading ? "lit la transcription de C0008" : null,
        step: null,
      });
    };
    show();
    setInterval(show, 2000);
    return;
  }
  if (open === "agent:mcp") {
    const base = { added: 0, modified: 0, removed: 0, deltaSeconds: 0, state: "applied" } as const;
    const items = () => [
      {
        ...base,
        id: "cap-1",
        client: "Claude Code",
        label: "Titres animés",
        headline: tk("agentSummary.groups.added", { count: 3 }),
        summary: [],
      },
      {
        ...base,
        id: "cap-2",
        client: "Claude Code",
        label: "Relecture sous-titres TikTok 4",
        headline: `${tk("agentSummary.groups.texts", { count: 1 })}, ${tk("agentSummary.groups.removed", { count: 2 })}`,
        summary: [
          tk("agentSummary.SetTextContent", {
            clip: "un clip",
            text: "« TikTok 4 — Le grec à 4,50 € »",
          }),
          tk("agentSummary.DeleteClips", { clips: tk("agentSummary.clipCount", { count: 2 }) }),
        ],
        removed: 2,
        deltaSeconds: -4.1,
      },
    ];
    // La carte expire seule après 12 s : on la repose tant que la page est ouverte (capture).
    const show = () => {
      if (agent.mcpActivityStore.get().length === 0) agent.mcpActivityStore.set(items());
    };
    show();
    setInterval(show, 2000);
    return;
  }
  accountStore.set({
    configured: true,
    signed_in: true,
    email: null,
    first_name: null,
    access: { status: "free", reason: "no_account" },
    pricing_available: false,
    mcp_allowed: false,
  });
  setAgentCollapsed(false);
  await nextFrames(10);
  const user: import("../components/ai/conversation").ChatMessage = {
    id: "u1",
    role: "user",
    text: "Retire les silences",
    chips: [],
  };
  const steps = [
    { tool: "get_sequence_summary", input: "", result: "", ok: true },
    { tool: "get_silences", input: "", result: "", ok: true },
  ];
  if (open === "agent:working") {
    conversation.conversationsStore.set((s) => ({
      ...s,
      list: [
        {
          id: "cap",
          createdAt: Date.now(),
          messages: [
            user,
            {
              id: "a1",
              role: "agent",
              text: "",
              steps,
              streaming: true,
              error: false,
              proposal: null,
            },
          ],
        },
      ],
    }));
    return;
  }
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const end = sequenceEnd(sequence);
  const tracks = sequence.tracks.map((t) => t.id);
  const commands = [0.3, 0.5, 0.7].map((at, i) => ({
    type: "RippleDeleteRange" as const,
    tracks,
    start: Math.round(end * at),
    end: Math.round(end * (at + 0.03)),
    id_prefix: `cap-${i}`,
  }));
  conversation.conversationsStore.set((s) => ({
    ...s,
    list: [
      {
        id: "cap",
        createdAt: Date.now(),
        messages: [
          user,
          {
            id: "a1",
            role: "agent",
            text: "J'ai trouvé 3 silences.",
            steps,
            streaming: false,
            error: false,
            proposal: null,
          },
        ],
      },
    ],
  }));
  propose({
    label: "Supprimer les silences",
    origin: "ai",
    commands,
    cuts: commands.map((c) => ({ start: c.start, end: c.end })),
    changed: [],
    removedSeconds: 4.1,
    totalSeconds: flicksToSeconds(end),
    summary: (await import("../components/ai/describe")).describeCommands(
      commands,
      projectStore.get().project,
    ),
    adjust: null,
  });
}
