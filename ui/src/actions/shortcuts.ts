import { commands } from "../bindings";
import i18n from "../i18n";
import { reportIpcError } from "../lib/ipc";
import { createStore } from "../lib/store";
import { homeStore } from "../state/home";
import defaults from "./default-shortcuts.json";
import { getAction, isEnabled } from "./registry";

/**
 * Raccourcis clavier (knowledge/04) : définis par CARACTÈRE (`event.key`), pas par position
 * physique, pour que Ctrl/Cmd+Z annule bien sur un clavier AZERTY comme QWERTY.
 *
 * Les valeurs par défaut sont dans `default-shortcuts.json` (proches de Premiere et Final Cut).
 * L'utilisateur les surcharge dans Réglages > Raccourcis (`shortcutEditor.ts`), qui écrit
 * `shortcuts.json` dans le dossier de config de l'app (action par action, `[]` = aucune touche).
 *
 * Format d'une combinaison : modificateurs puis touche, séparés par `+`, en minuscules.
 * `mod` = Cmd sur macOS, Ctrl ailleurs. Ex. `mod+shift+z`, `alt+arrowleft`, `space`.
 *
 * Exception : une touche notée `code:<KeyboardEvent.code>` est lue par POSITION PHYSIQUE
 * (`alt+code:digit1`). Sert aux chiffres des layouts (`Alt+1` à `Alt+7`, knowledge/12) : en
 * AZERTY, la touche « 1 » donne « & » sans Maj. Et à l'agent (V2) : `mod+<` par caractère, plus
 * `mod+code:intlbackslash` (la touche `<` à droite de Maj gauche en AZERTY) ; en QWERTY US,
 * `<` s'obtient avec Maj+virgule et donne aussi `mod+<`.
 */
export type Bindings = Record<string, string[]>;

export const IS_MAC = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
export const IS_WINDOWS = typeof navigator !== "undefined" && /win/i.test(navigator.platform);

/** Raccourcis du préréglage « Bobine » (livrés avec l'app). */
export const DEFAULT_BINDINGS = defaults as Bindings;

export const bindingsStore = createStore<Bindings>(DEFAULT_BINDINGS);

/**
 * Surcharges de l'utilisateur (action → combinaisons, `[]` = aucune touche), telles que
 * `shortcuts.json` les garde. `bindingsStore` = défauts + surcharges (R-5, fenêtre Réglages).
 */
export const overridesStore = createStore<Bindings>({});

/** Pose les surcharges, recalcule les raccourcis actifs et les écrit dans `shortcuts.json`. */
export function setUserOverrides(overrides: Bindings): void {
  overridesStore.set(overrides);
  bindingsStore.set(mergeBindings(DEFAULT_BINDINGS, overrides));
  void commands.writeUiConfig("shortcuts", JSON.stringify(overrides, null, 2)).catch(() => {
    // Confort seulement : sans fichier, les raccourcis valent pour la session.
  });
}

/** Combinaison normalisée d'un événement clavier. */
export function comboFromEvent(
  e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
): string {
  const parts: string[] = [];
  const key = e.key === " " ? "space" : e.key.toLowerCase();
  const isSymbol = e.key.length === 1 && !/[a-z0-9]/i.test(e.key);
  // Un symbole tapé avec AltGr (Ctrl+Alt sous Windows) ou Option (macOS) : le modificateur sert
  // à OBTENIR le caractère (`[` en AZERTY), il ne fait pas partie du raccourci (audit shell-3).
  const altGr = !IS_MAC && isSymbol && e.ctrlKey && e.altKey;
  const option = IS_MAC && isSymbol && e.altKey && !e.metaKey && !e.ctrlKey;
  const mod = IS_MAC ? e.metaKey : e.ctrlKey;
  if (mod && !altGr) parts.push("mod");
  if (IS_MAC && e.ctrlKey) parts.push("ctrl");
  if (e.altKey && !altGr && !option) parts.push("alt");
  // Shift fait partie du caractère pour les symboles (`?`, `+`) : on ne le garde que pour
  // les lettres et les touches nommées.
  if (e.shiftKey && !isSymbol) parts.push("shift");
  parts.push(key);
  return parts.join("+");
}

/** Combinaison par position physique (`alt+code:digit1`), voir l'en-tête du fichier. */
export function codeComboFromEvent(
  e: Pick<KeyboardEvent, "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
): string {
  const parts: string[] = [];
  if (IS_MAC ? e.metaKey : e.ctrlKey) parts.push("mod");
  if (IS_MAC && e.ctrlKey) parts.push("ctrl");
  if (e.altKey) parts.push("alt");
  if (e.shiftKey) parts.push("shift");
  parts.push(`code:${e.code.toLowerCase()}`);
  return parts.join("+");
}

/** Fusionne les surcharges de l'utilisateur avec les valeurs par défaut (action par action). */
export function mergeBindings(base: Bindings, overrides: unknown): Bindings {
  if (typeof overrides !== "object" || overrides === null) return base;
  const merged: Bindings = { ...base };
  for (const [id, value] of Object.entries(overrides)) {
    if (Array.isArray(value) && value.every((v) => typeof v === "string")) merged[id] = value;
  }
  return merged;
}

/** Actions déclenchées par une combinaison (plusieurs si le même raccourci est partagé). */
export function actionsForCombo(bindings: Bindings, combo: string): string[] {
  return Object.entries(bindings)
    .filter(([, combos]) => combos.includes(combo))
    .map(([id]) => id);
}

/** Libellé lisible d'une combinaison : « Ctrl+Maj+Z » / « ⇧⌘Z ». Noms des touches traduits. */
export function formatCombo(combo: string): string {
  const names: Record<string, string> = IS_MAC
    ? { mod: "⌘", ctrl: "⌃", alt: "⌥", shift: "⇧" }
    : { mod: "Ctrl", ctrl: "Ctrl", alt: "Alt", shift: i18n.t("keys.shift") };
  const keys: Record<string, string> = {
    space: i18n.t("keys.space"),
    arrowleft: "←",
    arrowright: "→",
    arrowup: "↑",
    arrowdown: "↓",
    delete: i18n.t("keys.delete"),
    backspace: "⌫",
    escape: i18n.t("keys.escape"),
    enter: "↵",
    home: i18n.t("keys.home"),
    end: i18n.t("keys.end"),
  };
  const parts = combo.split("+").map((p, i, all) => {
    if (i === all.length - 1) {
      // `code:digit1` → « 1 », `code:keya` → « A ».
      if (p.startsWith("code:"))
        return p
          .slice(5)
          .replace(/^(digit|key)/, "")
          .toUpperCase();
      return keys[p] ?? p.toUpperCase();
    }
    return names[p] ?? p;
  });
  return parts.join(IS_MAC ? "" : "+");
}

export function shortcutFor(actionId: string): string | undefined {
  return bindingsStore.get()[actionId]?.[0];
}

/** Touches qu'un curseur (`range`, `role=slider`) garde pour lui : il se règle au clavier. */
const SLIDER_KEYS = [
  "ArrowLeft",
  "ArrowRight",
  "ArrowUp",
  "ArrowDown",
  "Home",
  "End",
  "PageUp",
  "PageDown",
];

/** Champs `input` où l'on n'écrit pas de texte. */
const NON_TEXT_INPUTS = [
  "range",
  "checkbox",
  "radio",
  "button",
  "submit",
  "reset",
  "color",
  "file",
];

/** Champ où l'on écrit du texte : Espace y tape un espace, jamais la lecture. */
export function isTextEntry(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable || target instanceof HTMLTextAreaElement) return true;
  return target instanceof HTMLInputElement && !NON_TEXT_INPUTS.includes(target.type);
}

/**
 * Espace lance ou arrête la lecture quel que soit le focus (demande du 2026-11-25) : bouton,
 * vignette, liste, curseur… Seuls un champ de texte, l'accueil, un menu ou un dialog ouvert la
 * gardent pour eux.
 */
export function spaceGoesToPlayback(
  e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">,
  home: boolean,
  overlayOpen: boolean,
  textEntry: boolean,
): boolean {
  if (e.key !== " " || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return false;
  return !home && !overlayOpen && !textEntry;
}

export function isTyping(target: EventTarget | null, key = ""): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  const slider =
    (target instanceof HTMLInputElement && target.type === "range") ||
    target.getAttribute("role") === "slider";
  if (slider) return SLIDER_KEYS.includes(key);
  return (
    target instanceof HTMLInputElement &&
    !["range", "checkbox", "radio", "button"].includes(target.type)
  );
}

/**
 * Sur l'écran d'accueil, le projet est caché derrière : seules les actions de fichier, d'aide et
 * la palette répondent (audit shell-1 : Espace lisait, Suppr effaçait un projet invisible).
 */
export function allowedOnHome(action: { id: string; group: string }): boolean {
  if (action.id === "view.palette") return true;
  if (action.id === "file.import" || action.id === "file.importFolder") return false;
  if (action.id === "file.export") return false;
  return action.group === "file" || action.group === "help" || action.group === "plugins";
}

/**
 * Dernière combinaison avec ⌘ / Ctrl tapée au clavier. Sous macOS, WebKit donne d'abord la touche
 * à la page, puis au menu natif si la page ne l'a pas prise : le menu s'en sert pour ne pas
 * rejouer une action déjà traitée (ou ignorée exprès) par le clavier (`nativeMenu.ts`).
 */
let lastModCombos: { combos: string[]; at: number } | null = null;
const KEYBOARD_ECHO_MS = 300;

export function pressedJustNow(combos: readonly string[], now = performance.now()): boolean {
  if (!lastModCombos || now - lastModCombos.at > KEYBOARD_ECHO_MS) return false;
  return lastModCombos.combos.some((combo) => combos.includes(combo));
}

/** Écoute le clavier pour toute l'app. À appeler une fois au démarrage. */
export function startShortcuts(): () => void {
  void commands
    .readUiConfig("shortcuts")
    .then((text) => {
      if (!text) return;
      try {
        const overrides = mergeBindings({}, JSON.parse(text));
        overridesStore.set(overrides);
        bindingsStore.set(mergeBindings(DEFAULT_BINDINGS, overrides));
      } catch {
        // fichier invalide : on garde les raccourcis par défaut
      }
    })
    .catch(reportIpcError);
  /** Action à deux temps en cours (touche enfoncée) : son `keyUp` attend le relâchement. */
  let held: { action: string; code: string } | null = null;
  const release = () => {
    if (!held) return;
    const action = getAction(held.action);
    held = null;
    action?.keyUp?.();
  };
  // En capture : vu même si un composant arrête la propagation de la touche.
  const traceModCombo = (e: KeyboardEvent) => {
    if (!e.metaKey && !e.ctrlKey) return;
    lastModCombos = { combos: [comboFromEvent(e), codeComboFromEvent(e)], at: performance.now() };
  };
  const onKey = (e: KeyboardEvent) => {
    // Ctrl/Cmd+R (vitesse, audit 2026-11-24) : le plugin prevent-default l'a déjà « prévenu »
    // (rechargement de la page bloqué en release), mais il est à nous.
    if (e.defaultPrevented && comboFromEvent(e) !== "mod+r") return;
    const typing = isTyping(e.target, e.key);
    const home = homeStore.get();
    const bindings = bindingsStore.get();
    const ids = [
      ...actionsForCombo(bindings, comboFromEvent(e)),
      ...actionsForCombo(bindings, codeComboFromEvent(e)),
    ];
    if (ids.length === 0) return;
    for (const id of ids) {
      const action = getAction(id);
      if (!action || !isEnabled(action)) continue;
      if (home && !allowedOnHome(action)) continue;
      if (typing && !action.whileTyping) continue;
      // Un menu ou un dialog ouvert gère lui-même son clavier.
      if (!action.whileTyping && document.querySelector("[role=menu], [role=dialog]")) return;
      e.preventDefault();
      if (action.keyDown) {
        // Répétition automatique de la touche maintenue : ignorée.
        if (e.repeat || held) return;
        held = { action: action.id, code: e.code };
        action.keyDown();
      } else {
        action.run();
      }
      return;
    }
  };
  // Relâcher la touche OU son modificateur (Ctrl, Cmd) termine le geste.
  const onKeyUp = (e: KeyboardEvent) => {
    if (held && (e.code === held.code || e.key === "Control" || e.key === "Meta")) release();
  };
  // En capture : Espace passe avant tout composant (vignettes, liste de fichiers, boutons).
  const onSpace = (e: KeyboardEvent) => {
    const overlayOpen = document.querySelector("[role=menu], [role=dialog]") !== null;
    if (!spaceGoesToPlayback(e, homeStore.get(), overlayOpen, isTextEntry(e.target))) return;
    const action = actionsForCombo(bindingsStore.get(), "space")
      .map((id) => getAction(id))
      .find((a) => a && isEnabled(a));
    if (!action) return;
    e.preventDefault();
    e.stopPropagation();
    // Touche maintenue : la répétition automatique ne relance pas la lecture en boucle.
    if (!e.repeat) action.run();
  };
  window.addEventListener("keydown", traceModCombo, true);
  window.addEventListener("keydown", onSpace, true);
  window.addEventListener("keydown", onKey);
  window.addEventListener("keyup", onKeyUp);
  // La fenêtre perd le focus pendant le maintien : on relâche (le micro ne reste pas ouvert).
  window.addEventListener("blur", release);
  return () => {
    window.removeEventListener("keydown", traceModCombo, true);
    window.removeEventListener("keydown", onSpace, true);
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("keyup", onKeyUp);
    window.removeEventListener("blur", release);
  };
}
