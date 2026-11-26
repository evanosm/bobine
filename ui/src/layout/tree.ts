/**
 * Layout des panneaux (knowledge/04, « Panneaux et layout ») : un ARBRE sérialisable en JSON.
 * Les nœuds intérieurs sont des séparations (horizontales ou verticales) avec des tailles ;
 * les feuilles sont des groupes d'onglets. Aucune position n'est codée dans les composants.
 *
 * Toutes les fonctions sont PURES : elles renvoient un nouvel arbre sans modifier l'ancien
 * (comme un reducer). Elles sont testées dans `tree.test.ts`.
 */

export type SplitNode = {
  type: "split";
  id: string;
  /** `row` : enfants côte à côte ; `column` : enfants empilés. */
  direction: "row" | "column";
  children: LayoutNode[];
  /** Part de chaque enfant, somme = 1. */
  sizes: number[];
};

export type TabsNode = {
  type: "tabs";
  id: string;
  /** Ids de panneaux du registre, dans l'ordre des onglets. */
  panels: string[];
  active: string;
};

export type LayoutNode = SplitNode | TabsNode;

/** Côté d'un groupe d'onglets où l'on dépose un panneau (`center` = nouvel onglet). */
export type DropZone = "center" | "left" | "right" | "top" | "bottom";

/** Panneaux qui doivent toujours exister après réparation d'un layout. */
export const REQUIRED_PANELS = ["viewer", "timeline"] as const;

/** Taille minimale d'une part, pour qu'un panneau ne disparaisse jamais complètement. */
export const MIN_SIZE = 0.05;

let counter = 0;
/** Id de nœud (unique dans la session ; les ids ne servent qu'à l'affichage). */
export function nodeId(prefix: string): string {
  counter += 1;
  return `${prefix}-${Date.now().toString(36)}-${counter}`;
}

export function tabs(id: string, panels: string[], active = panels[0] ?? ""): TabsNode {
  return { type: "tabs", id, panels, active };
}

export function split(
  id: string,
  direction: SplitNode["direction"],
  children: LayoutNode[],
  sizes: number[],
): SplitNode {
  return { type: "split", id, direction, children, sizes };
}

/**
 * Layout « Montage » par défaut (V0, knowledge/12) : viewer (~60 % de la hauteur), timeline
 * dessous. La colonne d'icônes, l'Inspector contextuel et la sidebar agent sont autour de
 * l'arbre (voir `workspaces.ts`), pas dedans.
 */
export function defaultLayout(): LayoutNode {
  return split(
    "root",
    "column",
    [tabs("center", ["viewer"]), tabs("bottom", ["timeline"])],
    [0.6, 0.4],
  );
}

/** Layout « Export » : l'écran d'export en grand, viewer à sa gauche, timeline réduite (points I/O). */
export function exportLayout(): LayoutNode {
  return split(
    "root",
    "column",
    [
      split("top", "row", [tabs("center", ["viewer"]), tabs("right", ["export"])], [0.42, 0.58]),
      tabs("bottom", ["timeline"]),
    ],
    [0.74, 0.26],
  );
}

/**
 * Ancre un panneau dans l'arbre (« Épingler », ou ouverture depuis le menu Fenêtre dans un
 * layout sans colonne d'icônes) : en onglet du groupe latéral `side` s'il existe, sinon dans
 * une nouvelle colonne à droite (25 %). Un panneau déjà présent est simplement activé.
 */
export function dockPanel(node: LayoutNode, panel: string): LayoutNode {
  if (panelsIn(node).includes(panel)) return activatePanel(node, panel);
  const side = allTabs(node).find((t) => t.id === "side");
  if (side) return addPanel(node, panel, side.panels[0]);
  return (
    cleanup(split(nodeId("split"), "row", [node, tabs("side", [panel])], [0.75, 0.25])) ?? node
  );
}

/**
 * Panneaux « de contenu » : seuls dans leur groupe, ils n'ont pas de barre d'onglets (V0, « la
 * structure se ressent, elle ne se voit pas »). « Personnaliser le layout » la fait réapparaître
 * pour glisser ou fermer.
 */
const BARE_PANELS = ["viewer", "timeline", "export"];

/** Un groupe d'onglets montre-t-il sa barre d'onglets ? */
export function showsTabBar(panels: readonly string[], customizing: boolean): boolean {
  if (customizing) return true;
  return !(panels.length === 1 && BARE_PANELS.includes(panels[0] ?? ""));
}

/** Tous les panneaux présents dans l'arbre, dans l'ordre de lecture. */
export function panelsIn(node: LayoutNode): string[] {
  if (node.type === "tabs") return [...node.panels];
  return node.children.flatMap(panelsIn);
}

export function findTabsWithPanel(node: LayoutNode, panel: string): TabsNode | null {
  if (node.type === "tabs") return node.panels.includes(panel) ? node : null;
  for (const child of node.children) {
    const found = findTabsWithPanel(child, panel);
    if (found) return found;
  }
  return null;
}

function allTabs(node: LayoutNode): TabsNode[] {
  if (node.type === "tabs") return [node];
  return node.children.flatMap(allTabs);
}

/** Remet les tailles d'une séparation en parts positives qui somment à 1. */
export function normalizeSizes(sizes: number[], count: number): number[] {
  const usable = sizes.length === count && sizes.every((s) => Number.isFinite(s) && s > 0);
  const base = usable ? sizes : Array.from({ length: count }, () => 1);
  const clamped = base.map((s) => Math.max(s, MIN_SIZE));
  const total = clamped.reduce((a, b) => a + b, 0);
  return clamped.map((s) => s / total);
}

/**
 * Nettoie un arbre : groupes vides retirés, onglet actif valide, séparations à un seul
 * enfant remplacées par cet enfant, séparations imbriquées de même direction fusionnées.
 * Renvoie `null` si plus rien ne reste.
 */
export function cleanup(node: LayoutNode): LayoutNode | null {
  if (node.type === "tabs") {
    if (node.panels.length === 0) return null;
    const active = node.panels.includes(node.active) ? node.active : (node.panels[0] ?? "");
    return active === node.active ? node : { ...node, active };
  }
  const children: LayoutNode[] = [];
  const sizes: number[] = [];
  node.children.forEach((child, i) => {
    const kept = cleanup(child);
    if (!kept) return;
    const size = node.sizes[i] ?? 1 / node.children.length;
    // Une séparation de même direction dans une autre : ses enfants remontent d'un niveau.
    if (kept.type === "split" && kept.direction === node.direction) {
      kept.children.forEach((grandchild, j) => {
        children.push(grandchild);
        sizes.push(size * (kept.sizes[j] ?? 0));
      });
    } else {
      children.push(kept);
      sizes.push(size);
    }
  });
  if (children.length === 0) return null;
  if (children.length === 1) return children[0] ?? null;
  return { ...node, children, sizes: normalizeSizes(sizes, children.length) };
}

/** Retire un panneau (fermeture). */
export function removePanel(node: LayoutNode, panel: string): LayoutNode | null {
  const strip = (n: LayoutNode): LayoutNode =>
    n.type === "tabs"
      ? { ...n, panels: n.panels.filter((p) => p !== panel) }
      : { ...n, children: n.children.map(strip) };
  return cleanup(strip(node));
}

/** Rend un onglet actif dans son groupe. */
export function activatePanel(node: LayoutNode, panel: string): LayoutNode {
  if (node.type === "tabs") return node.panels.includes(panel) ? { ...node, active: panel } : node;
  return { ...node, children: node.children.map((c) => activatePanel(c, panel)) };
}

/**
 * Rouvre un panneau fermé : nouvel onglet du groupe qui contient `near` (l'Inspector par
 * défaut), sinon du premier groupe. Un panneau déjà présent est simplement activé.
 */
export function addPanel(node: LayoutNode | null, panel: string, near = "inspector"): LayoutNode {
  if (!node) return tabs(nodeId("tabs"), [panel]);
  if (panelsIn(node).includes(panel)) return activatePanel(node, panel);
  const target = findTabsWithPanel(node, near) ?? allTabs(node)[0];
  if (!target) return tabs(nodeId("tabs"), [panel]);
  const insert = (n: LayoutNode): LayoutNode => {
    if (n.type === "tabs") {
      return n.id === target.id ? { ...n, panels: [...n.panels, panel], active: panel } : n;
    }
    return { ...n, children: n.children.map(insert) };
  };
  return insert(node);
}

/** Change les tailles d'une séparation (glissement d'un séparateur). */
export function resizeSplit(node: LayoutNode, splitId: string, sizes: number[]): LayoutNode {
  if (node.type === "tabs") return node;
  if (node.id === splitId) return { ...node, sizes: normalizeSizes(sizes, node.children.length) };
  return { ...node, children: node.children.map((c) => resizeSplit(c, splitId, sizes)) };
}

/**
 * Déplace un panneau vers un groupe d'onglets : au centre (nouvel onglet) ou sur un bord
 * (le groupe est coupé en deux, le panneau prend 35 % de la place).
 */
export function movePanel(
  node: LayoutNode,
  panel: string,
  targetTabsId: string,
  zone: DropZone,
): LayoutNode {
  const source = findTabsWithPanel(node, panel);
  if (!source) return node;
  // Déposer le seul onglet d'un groupe sur ce même groupe ne change rien.
  if (source.id === targetTabsId && (zone === "center" || source.panels.length === 1)) return node;

  const without = (n: LayoutNode): LayoutNode =>
    n.type === "tabs"
      ? { ...n, panels: n.panels.filter((p) => p !== panel) }
      : { ...n, children: n.children.map(without) };

  const place = (n: LayoutNode): LayoutNode => {
    if (n.type === "split") return { ...n, children: n.children.map(place) };
    if (n.id !== targetTabsId) return n;
    if (zone === "center") return { ...n, panels: [...n.panels, panel], active: panel };
    const added = tabs(nodeId("tabs"), [panel]);
    const direction = zone === "left" || zone === "right" ? "row" : "column";
    const first = zone === "left" || zone === "top";
    return split(
      nodeId("split"),
      direction,
      first ? [added, n] : [n, added],
      first ? [0.35, 0.65] : [0.65, 0.35],
    );
  };

  // On place AVANT de nettoyer : le groupe cible peut être celui qu'on vient de vider.
  return cleanup(place(without(node))) ?? defaultLayout();
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/**
 * Panneaux à instances multiples (0.3) : `<type>:<id>`, un par objet de l'utilisateur (un
 * panneau `browser:<id>` par accès rapide du panneau Fichiers). Ils sont gardés dans les
 * layouts même si l'objet a disparu : le panneau le dit et propose de se fermer (pas de crash,
 * pas de layout réparé en silence au démarrage, avant que les accès rapides ne soient lus).
 */
const INSTANCE_PANEL = /^browser:[A-Za-z0-9_-]{1,64}$/;

export function isInstancePanel(id: string): boolean {
  return INSTANCE_PANEL.test(id);
}

/** Lit un nœud inconnu (JSON) ; `null` si sa forme est invalide. */
function parseNode(raw: unknown, known: ReadonlySet<string>, seen: Set<string>): LayoutNode | null {
  if (!isObject(raw)) return null;
  const id = typeof raw.id === "string" ? raw.id : nodeId("node");
  if (raw.type === "tabs" && Array.isArray(raw.panels)) {
    const panels = raw.panels.filter(
      // Panneau inconnu (version plus ancienne ou plus récente) ou en double : ignoré.
      (p): p is string =>
        typeof p === "string" && (known.has(p) || isInstancePanel(p)) && !seen.has(p),
    );
    for (const p of panels) seen.add(p);
    const active = typeof raw.active === "string" ? raw.active : (panels[0] ?? "");
    return tabs(id, panels, active);
  }
  if (raw.type === "split" && Array.isArray(raw.children)) {
    const direction = raw.direction === "column" ? "column" : "row";
    const children: LayoutNode[] = [];
    const sizes: number[] = [];
    const rawSizes = Array.isArray(raw.sizes) ? raw.sizes : [];
    raw.children.forEach((c, i) => {
      const child = parseNode(c, known, seen);
      if (child) {
        children.push(child);
        const s = rawSizes[i];
        sizes.push(typeof s === "number" ? s : 1);
      }
    });
    return split(id, direction, children, sizes);
  }
  return null;
}

/**
 * Répare un layout lu sur le disque (knowledge/04) : forme invalide → layout par défaut ;
 * panneaux inconnus ignorés ; Viewer et Timeline toujours présents. Ne lève jamais.
 */
export function repairLayout(raw: unknown, knownPanels: readonly string[]): LayoutNode {
  const known = new Set(knownPanels);
  const parsed = parseNode(raw, known, new Set());
  let node = parsed ? cleanup(parsed) : null;
  if (!node) return defaultLayout();
  const present = panelsIn(node);
  if (!present.includes("timeline")) {
    node = cleanup(
      split(nodeId("split"), "column", [node, tabs(nodeId("tabs"), ["timeline"])], [0.6, 0.4]),
    );
  }
  if (node && !panelsIn(node).includes("viewer")) {
    node = addPanel(node, "viewer", panelsIn(node)[0]);
    node = activatePanel(node, "viewer");
  }
  return node ?? defaultLayout();
}
