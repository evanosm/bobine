import type { NativeMenu, NativeMenuItem, NativeRole, TopMenuRole } from "../bindings";
import { commands, events } from "../bindings";
import { viewerDetachedStore } from "../components/viewer/viewerWindow";
import i18n, { tk } from "../i18n";
import { layoutStore } from "../layout/store";
import { listenSafe } from "../lib/tauriEvent";
import { projectStore } from "../project/useProject";
import { prefsStore } from "../settings/prefs";
import { homeStore } from "../state/home";
import { selectionStore } from "../state/selection";
import {
  type Action,
  actionLabel,
  actionsVersion,
  allActions,
  getAction,
  isEnabled,
  isHidden,
} from "./registry";
import {
  allowedOnHome,
  type Bindings,
  bindingsStore,
  IS_MAC,
  isTyping,
  pressedJustNow,
} from "./shortcuts";

/**
 * Menu natif de macOS (refonte UI, lot 6), GÉNÉRÉ depuis le registre d'actions : mêmes libellés
 * traduits, raccourcis affichés, réglages en cases à cocher. Le Rust le pose
 * (`crates/app/src/native.rs`) et renvoie l'id de l'action cliquée, exécutée ici.
 *
 * Seule la PLACE des actions est décrite ici. Une action absente du registre disparaît du menu
 * (séparateurs et sous-menus vides compris) ; un préfixe (`workspace.`) prend toutes les actions
 * qui commencent ainsi, dans l'ordre d'enregistrement.
 */
export type MenuEntry =
  | string
  | { native: NativeRole }
  | { prefix: string }
  | { submenu: string; items: MenuEntry[] };

export type TopMenu = { labelKey: string; role?: TopMenuRole; items: MenuEntry[] };

export const SEPARATOR = "-";

/**
 * Un seul jeu de menus pour les deux plateformes (R-2 et R-4, audit du 2026-11-24) : le menu
 * natif de macOS et le menu « … » de la barre de Windows (`TopBarMenu.tsx`) sortent de cette
 * description. Ordre de la HIG : App, Fichier, Édition, Présentation, menus propres à l'app,
 * Fenêtre, Aide. Langue, thème, mises à jour et animation de fin d'export vivent dans Réglages.
 */
export const MENU_SPEC: TopMenu[] = [
  {
    labelKey: "app.name",
    items: [
      { native: "about" },
      SEPARATOR,
      "app.settings",
      "account.open",
      SEPARATOR,
      { native: "services" },
      SEPARATOR,
      { native: "hide" },
      { native: "hideOthers" },
      { native: "showAll" },
      SEPARATOR,
      { native: "quit" },
    ],
  },
  {
    labelKey: "menu.file",
    items: [
      "file.home",
      "file.new",
      "file.open",
      SEPARATOR,
      "file.import",
      "file.importFolder",
      "browser.addFolder",
      SEPARATOR,
      "file.save",
      "file.saveAs",
      SEPARATOR,
      "file.export",
      "file.share",
      SEPARATOR,
      {
        submenu: "menu.compositions",
        items: [
          "composition.settings",
          "composition.new",
          "composition.duplicate",
          "composition.delete",
        ],
      },
      {
        submenu: "menu.media",
        items: [
          "media.place",
          "media.append",
          "media.favorite",
          "media.reject",
          "media.backToSequence",
        ],
      },
      SEPARATOR,
      { native: "closeWindow" },
    ],
  },
  {
    labelKey: "menu.edit",
    items: [
      "edit.undo",
      "edit.redo",
      SEPARATOR,
      // Couper, copier, coller : ceux de macOS, pour que les champs de texte les gèrent eux-mêmes.
      // Hors champ, ⌘C / ⌘X / ⌘V vont d'abord au clavier de l'UI (clips) ; les actions de clips
      // restent aussi dans la palette.
      { native: "cut" },
      { native: "copy" },
      { native: "paste" },
      "edit.delete",
      "edit.rippleDelete",
      SEPARATOR,
      { native: "selectAll" },
      "edit.deselect",
      SEPARATOR,
      "group.autoLayout",
      "group.group",
      "group.ungroup",
    ],
  },
  {
    labelKey: "menu.view",
    items: [
      "view.palette",
      SEPARATOR,
      {
        submenu: "menu.playback",
        items: [
          "playback.toggle",
          "playback.play",
          "playback.pause",
          "playback.back",
          SEPARATOR,
          "playback.previousFrame",
          "playback.nextFrame",
          "playback.back10",
          "playback.forward10",
          SEPARATOR,
          "playback.start",
          "playback.end",
          SEPARATOR,
          "playback.playRange",
          "playback.loop",
        ],
      },
      { submenu: "menu.playbackQuality", items: [{ prefix: "playback.quality." }] },
      SEPARATOR,
      "view.viewerZoomIn",
      "view.viewerZoomOut",
      "view.viewerZoomFit",
      "view.viewerZoomActual",
      "view.viewerFullscreen",
      SEPARATOR,
      "timeline.zoomIn",
      "timeline.zoomOut",
      "timeline.zoomFit",
      SEPARATOR,
      {
        submenu: "menu.workspaces",
        items: [
          { prefix: "workspace." },
          SEPARATOR,
          "window.saveLayout",
          "window.customizeLayout",
          "window.resetLayout",
          "window.deleteLayout",
        ],
      },
      SEPARATOR,
      { native: "fullscreen" },
    ],
  },
  {
    labelKey: "menu.clip",
    items: [
      "timeline.cut",
      SEPARATOR,
      "timeline.toggleEnabled",
      "timeline.toggleLink",
      "timeline.fadeIn",
      "timeline.fadeOut",
      "timeline.defaultTransition",
      SEPARATOR,
      "timeline.rippleTrimStart",
      "timeline.rippleTrimEnd",
      "timeline.selectAtPlayhead",
      "timeline.nudgeLeft",
      "timeline.nudgeRight",
      "timeline.previousEdit",
      "timeline.nextEdit",
      SEPARATOR,
      {
        submenu: "menu.tools",
        items: [
          "timeline.toolSelect",
          "timeline.toolBlade",
          "timeline.toolRoll",
          "timeline.toolSlip",
          "timeline.toolSlide",
          SEPARATOR,
          "timeline.snapping",
        ],
      },
      {
        submenu: "menu.keyframes",
        items: [
          "keyframes.previous",
          "keyframes.next",
          SEPARATOR,
          "keyframes.curveSmooth",
          "keyframes.curveSlowStart",
          "keyframes.curveBrake",
          "keyframes.copyEasing",
          "keyframes.pasteEasing",
          "keyframes.reverse",
          "keyframes.delete",
          SEPARATOR,
          "keyframes.selectClip",
          "keyframes.toggleLanes",
          "keyframes.stagger",
        ],
      },
    ],
  },
  {
    labelKey: "menu.markers",
    items: [
      "timeline.addMarker",
      SEPARATOR,
      "timeline.markIn",
      "timeline.markOut",
      "timeline.clearInOut",
      SEPARATOR,
    ],
  },
  {
    labelKey: "menu.add",
    items: [
      "text.add",
      "text.addTitle",
      "text.addLowerThird",
      SEPARATOR,
      "shape.add.rectangle",
      "shape.add.ellipse",
      "shape.add.polygon",
      "shape.add.star",
      "audio.ducking",
      SEPARATOR,
      "text.importFonts",
      SEPARATOR,
      "brand.apply",
      "brand.settings",
    ],
  },
  {
    labelKey: "menu.ai",
    items: [
      "ai.agent",
      "ai.ask",
      "ai.pick",
      SEPARATOR,
      "ai.transcribe",
      "ai.generateCaptions",
      "ai.removeSilences",
      SEPARATOR,
      "ai.applyProposal",
      "ai.rejectProposal",
      SEPARATOR,
      "ai.settings",
    ],
  },
  // Extensions (comme Figma : juste avant Fenêtre). Les commandes des plugins s'y ajouteront (lot P2).
  {
    labelKey: "menu.plugins",
    items: [
      { prefix: "plugin." },
      SEPARATOR,
      "plugins.browse",
      "plugins.manage",
      SEPARATOR,
      "plugins.installFile",
      "plugins.loadDev",
    ],
  },
  {
    labelKey: "menu.window",
    role: "window",
    items: [
      { native: "minimize" },
      { native: "zoom" },
      SEPARATOR,
      "window.toggleLibrary",
      "window.maximize",
      "window.detachViewer",
      "window.attachViewer",
      { submenu: "menu.panels", items: [{ prefix: "window.toggle." }] },
      { submenu: "menu.quickAccess", items: [{ prefix: "browser.openPanel." }] },
      "ai.toggleSidebar",
      SEPARATOR,
      { native: "bringAllToFront" },
    ],
  },
  {
    labelKey: "menu.help",
    role: "help",
    items: [
      "help.search",
      "help.shortcuts",
      SEPARATOR,
      "help.whatsNew",
      SEPARATOR,
      "help.feedback",
      "help.logs",
      "help.notices",
    ],
  },
];

/** Libellé d'une entrée fournie par macOS. */
const NATIVE_LABELS: Record<NativeRole, string> = {
  about: "menu.native.about",
  services: "menu.native.services",
  hide: "menu.native.hide",
  hideOthers: "menu.native.hideOthers",
  showAll: "menu.native.showAll",
  quit: "menu.native.quit",
  cut: "menu.native.cut",
  copy: "menu.native.copy",
  paste: "menu.native.paste",
  selectAll: "menu.native.selectAll",
  minimize: "menu.native.minimize",
  zoom: "menu.native.zoom",
  fullscreen: "menu.native.fullscreen",
  closeWindow: "menu.native.closeWindow",
  bringAllToFront: "menu.native.bringAllToFront",
};

/** Noms de touches de Tauri (`muda`) pour nos touches nommées et symboles. */
const ACCELERATOR_KEYS: Record<string, string> = {
  "=": "Equal",
  "-": "Minus",
  ",": "Comma",
  ".": "Period",
  "/": "Slash",
  ";": "Semicolon",
  enter: "Enter",
  escape: "Escape",
  space: "Space",
  delete: "Delete",
  backspace: "Backspace",
  arrowleft: "ArrowLeft",
  arrowright: "ArrowRight",
  arrowup: "ArrowUp",
  arrowdown: "ArrowDown",
  home: "Home",
  end: "End",
};

const MODIFIERS: Record<string, string> = {
  mod: "CmdOrCtrl",
  ctrl: "Ctrl",
  alt: "Alt",
  shift: "Shift",
};

/**
 * Combinaison de Bobine (`mod+shift+z`) → raccourci de Tauri (`CmdOrCtrl+Shift+Z`). Seulement
 * avec ⌘ : macOS n'envoie au menu que ces combinaisons ; une touche seule (Espace, J, K, L) reste
 * au clavier de l'UI, qui sait quand on écrit dans un champ. `null` si la touche n'a pas de nom.
 */
export function toAccelerator(combo: string): string | null {
  const parts = combo.split("+");
  const key = parts.pop() ?? "";
  if (!parts.includes("mod")) return null;
  const modifiers = parts.map((part) => MODIFIERS[part]);
  if (modifiers.some((m) => m === undefined)) return null;
  let name: string | undefined;
  if (key.startsWith("code:")) {
    const code = key.slice(5);
    if (/^digit\d$/.test(code)) name = code.slice(5);
    else if (/^key[a-z]$/.test(code)) name = code.slice(3).toUpperCase();
  } else if (/^[a-z0-9]$/.test(key)) name = key.toUpperCase();
  else if (/^f\d{1,2}$/.test(key)) name = key.toUpperCase();
  else name = ACCELERATOR_KEYS[key];
  return name ? [...modifiers, name].join("+") : null;
}

/** Premier raccourci de l'action affichable au menu. Jamais pour un geste en deux temps
 * (`Ctrl+<` de l'agent) : le menu le déclencherait d'un coup, sans le relâchement. */
function acceleratorFor(action: Action, bindings: Bindings): string | null {
  if (action.keyDown) return null;
  for (const combo of bindings[action.id] ?? []) {
    const accelerator = toAccelerator(combo);
    if (accelerator) return accelerator;
  }
  return null;
}

/** Retire les séparateurs en tête, en fin et doublés (une action absente en laisse). */
function tidy(items: NativeMenuItem[]): NativeMenuItem[] {
  const out: NativeMenuItem[] = [];
  for (const item of items) {
    if (item.kind === "separator" && (out.length === 0 || out.at(-1)?.kind === "separator")) {
      continue;
    }
    out.push(item);
  }
  if (out.at(-1)?.kind === "separator") out.pop();
  return out;
}

type BuildContext = { bindings: Bindings; home: boolean; actions: Action[] };

function actionItem(action: Action, ctx: BuildContext): NativeMenuItem {
  return {
    kind: "action",
    id: action.id,
    label: actionLabel(action),
    accelerator: acceleratorFor(action, ctx.bindings),
    enabled: isEnabled(action) && (!ctx.home || allowedOnHome(action)),
    checked: action.checked ? action.checked() : null,
  };
}

function buildItems(entries: MenuEntry[], ctx: BuildContext): NativeMenuItem[] {
  const items: NativeMenuItem[] = [];
  for (const entry of entries) {
    if (entry === SEPARATOR) {
      items.push({ kind: "separator" });
    } else if (typeof entry === "string") {
      const action = getAction(entry);
      if (action && !isHidden(entry)) items.push(actionItem(action, ctx));
    } else if ("native" in entry) {
      items.push({ kind: "native", role: entry.native, label: tk(NATIVE_LABELS[entry.native]) });
    } else if ("prefix" in entry) {
      for (const action of ctx.actions) {
        if (action.id.startsWith(entry.prefix) && !isHidden(action.id))
          items.push(actionItem(action, ctx));
      }
    } else {
      const sub = buildItems(entry.items, ctx);
      if (sub.length > 0) items.push({ kind: "submenu", label: tk(entry.submenu), items: sub });
    }
  }
  return tidy(items);
}

/** Description complète du menu, dans l'état courant (langue, raccourcis, actions). */
export function buildNativeMenu(): NativeMenu {
  const ctx: BuildContext = {
    bindings: bindingsStore.get(),
    home: homeStore.get(),
    actions: allActions(),
  };
  return {
    menus: MENU_SPEC.map((top) => ({
      label: tk(top.labelKey),
      role: top.role ?? null,
      items: buildItems(top.items, ctx),
    })),
  };
}

/** Annuler / Rétablir pendant qu'on écrit dans un champ : c'est la frappe qu'on annule. */
const TEXT_COMMANDS: Record<string, "undo" | "redo"> = {
  "edit.undo": "undo",
  "edit.redo": "redo",
};

/**
 * Clic dans le menu natif. Un raccourci clavier arrive ici aussi quand l'UI ne l'a pas pris (on
 * écrit dans un champ, un dialog est ouvert) : il garde alors le sens qu'il avait au clavier
 * (rien, ou annuler la frappe), au lieu de toucher au projet.
 */
export function onNativeMenuAction(id: string): void {
  const textCommand = TEXT_COMMANDS[id];
  if (textCommand && typeof document !== "undefined" && isTyping(document.activeElement)) {
    document.execCommand(textCommand);
    return;
  }
  if (pressedJustNow(bindingsStore.get()[id] ?? [])) return;
  const action = getAction(id);
  if (!action) return;
  if (homeStore.get() && !allowedOnHome(action)) return;
  if (!isEnabled(action)) return;
  action.run();
}

/**
 * Pose le menu natif et le tient à jour (macOS seulement) : langue, raccourcis, actions
 * enregistrées, et l'état des entrées (grisées, cochées), relu après chaque geste. N'envoie au
 * Rust que ce qui a changé. À appeler une fois, dans la fenêtre principale.
 */
export function startNativeMenu(): () => void {
  if (!IS_MAC) return () => {};
  let sent = "";
  let timer: ReturnType<typeof setTimeout> | null = null;
  const send = () => {
    timer = null;
    const menu = buildNativeMenu();
    const json = JSON.stringify(menu);
    if (json === sent) return;
    sent = json;
    commands.setNativeMenu(menu).catch(() => {
      sent = "";
    });
  };
  // Regroupe les changements d'un même geste (clic, touche, transaction) en un envoi.
  const schedule = () => {
    if (timer === null) timer = setTimeout(send, 30);
  };
  send();
  const stops = [
    actionsVersion.subscribe(schedule),
    bindingsStore.subscribe(schedule),
    homeStore.subscribe(schedule),
    projectStore.subscribe(schedule),
    selectionStore.subscribe(schedule),
    layoutStore.subscribe(schedule),
    prefsStore.subscribe(schedule),
    viewerDetachedStore.subscribe(schedule),
  ];
  i18n.on("languageChanged", schedule);
  const gestures = ["pointerup", "keyup", "focus"] as const;
  for (const name of gestures) window.addEventListener(name, schedule, true);
  const unlisten = listenSafe(() =>
    events.nativeMenuAction.listen((event) => onNativeMenuAction(event.payload.id)),
  );
  return () => {
    for (const stop of stops) stop();
    i18n.off("languageChanged", schedule);
    for (const name of gestures) window.removeEventListener(name, schedule, true);
    if (timer !== null) clearTimeout(timer);
    unlisten();
  };
}
