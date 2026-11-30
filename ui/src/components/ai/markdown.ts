/**
 * Sous-ensemble SÛR du Markdown des réponses de Bob (2026-12-01) : gras, italique, code en ligne,
 * listes à puces et numérotées, titres (rendus en gras), blocs de code, paragraphes et retours à
 * la ligne. Le texte vient d'un modèle : on n'en tire qu'un arbre de nœuds TEXTE, rendu en
 * éléments React par `BobText` ; aucun HTML n'est jamais interprété, et un lien reste du texte.
 */

export type Inline =
  | { kind: "text"; text: string }
  | { kind: "strong"; children: Inline[] }
  | { kind: "em"; children: Inline[] }
  | { kind: "code"; text: string };

export type Block =
  /** Lignes d'un paragraphe : un retour à la ligne entre deux. */
  | { kind: "paragraph"; lines: Inline[][] }
  | { kind: "heading"; content: Inline[] }
  | { kind: "list"; ordered: boolean; start: number; items: Inline[][] }
  | { kind: "code"; text: string };

const HEADING = /^ {0,3}#{1,6}\s+(.*?)(?:\s+#+)?\s*$/;
const BULLET = /^\s*[-*+]\s+(.*)$/;
const NUMBERED = /^\s*(\d{1,9})[.)]\s+(.*)$/;
const FENCE = /^\s*```/;
const RULE = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/;

/** Découpe le texte en blocs. */
export function parseMarkdown(source: string): Block[] {
  const blocks: Block[] = [];
  // Changé aussi par `close` : sans le `as`, TypeScript le croirait toujours `null` ici.
  let current = null as Block | null;
  let code: string[] | null = null;
  const close = () => {
    if (current) blocks.push(current);
    current = null;
  };
  for (const line of source.replace(/\r\n?/g, "\n").split("\n")) {
    if (code) {
      if (FENCE.test(line)) {
        blocks.push({ kind: "code", text: code.join("\n") });
        code = null;
      } else {
        code.push(line);
      }
      continue;
    }
    if (FENCE.test(line)) {
      close();
      code = [];
      continue;
    }
    if (line.trim() === "" || RULE.test(line)) {
      close();
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      close();
      blocks.push({ kind: "heading", content: parseInline(heading[1] ?? "") });
      continue;
    }
    const numbered = NUMBERED.exec(line);
    const bullet = numbered ? null : BULLET.exec(line);
    if (numbered || bullet) {
      const ordered = numbered !== null;
      const text = (numbered ? numbered[2] : bullet?.[1]) ?? "";
      const list = current;
      if (list?.kind === "list" && list.ordered === ordered) {
        list.items.push(parseInline(text));
      } else {
        close();
        current = {
          kind: "list",
          ordered,
          start: numbered ? Number(numbered[1]) : 1,
          items: [parseInline(text)],
        };
      }
      continue;
    }
    const open = current;
    // Ligne en retrait sous une puce : suite de l'élément.
    if (open?.kind === "list" && /^\s+/.test(line)) {
      const last = open.items.length - 1;
      open.items[last] = merge([
        ...(open.items[last] ?? []),
        { kind: "text", text: " " },
        ...parseInline(line.trim()),
      ]);
      continue;
    }
    if (open?.kind === "paragraph") {
      open.lines.push(parseInline(line));
    } else {
      close();
      current = { kind: "paragraph", lines: [parseInline(line)] };
    }
  }
  // Bloc de code jamais refermé (réponse en cours) : montré tel quel.
  if (code) blocks.push({ kind: "code", text: code.join("\n") });
  close();
  return blocks;
}

const isSpace = (c: string | undefined) => c === undefined || /\s/.test(c);
const isWord = (c: string | undefined) => c !== undefined && /[\p{L}\p{N}]/u.test(c);

/** Gras, italique, code en ligne ; tout le reste est du texte (un `*` isolé reste un `*`). */
export function parseInline(text: string): Inline[] {
  const out: Inline[] = [];
  let plain = "";
  const flush = () => {
    if (plain) out.push({ kind: "text", text: plain });
    plain = "";
  };
  let i = 0;
  while (i < text.length) {
    const c = text[i] ?? "";
    // `\*` : le caractère lui-même.
    if (c === "\\" && /[\\`*_#[\]()\-+.!]/.test(text[i + 1] ?? "")) {
      plain += text[i + 1];
      i += 2;
      continue;
    }
    if (c === "`") {
      const end = text.indexOf("`", i + 1);
      if (end > i + 1) {
        flush();
        out.push({ kind: "code", text: text.slice(i + 1, end) });
        i = end + 1;
        continue;
      }
    }
    if (c === "*" || c === "_") {
      const double = text[i + 1] === c;
      const marker = double ? c + c : c;
      const end = closing(text, i, marker);
      if (end !== null) {
        flush();
        const children = parseInline(text.slice(i + marker.length, end));
        out.push(double ? { kind: "strong", children } : { kind: "em", children });
        i = end + marker.length;
        continue;
      }
      // Pas de fermeture : le marqueur entier reste du texte (« ** » ne devient pas deux « * »).
      plain += marker;
      i += marker.length;
      continue;
    }
    plain += c;
    i += 1;
  }
  flush();
  return merge(out);
}

/**
 * Position du marqueur qui ferme celui ouvert en `start`, ou `null`. Comme en Markdown : l'ouvrant
 * est suivi d'un caractère non blanc, le fermant précédé d'un non blanc ; `_` ne s'ouvre ni ne se
 * ferme au milieu d'un mot (`nom_de_fichier`).
 */
function closing(text: string, start: number, marker: string): number | null {
  const after = start + marker.length;
  const underscore = marker[0] === "_";
  if (isSpace(text[after])) return null;
  if (underscore && isWord(text[start - 1])) return null;
  let at = text.indexOf(marker, after + 1);
  while (at !== -1) {
    const before = text[at - 1];
    const next = text[at + marker.length];
    // `**` simple : un `*` collé de plus appartient au gras (`***x***`), on cherche plus loin.
    const glued = marker.length === 1 && next === marker;
    if (!isSpace(before) && !glued && !(underscore && isWord(next))) return at;
    at = text.indexOf(marker, at + (glued ? 2 : 1));
  }
  return null;
}

/** Fusionne les textes voisins. */
function merge(nodes: Inline[]): Inline[] {
  const out: Inline[] = [];
  for (const node of nodes) {
    const last = out[out.length - 1];
    if (node.kind === "text" && last?.kind === "text") {
      out[out.length - 1] = { kind: "text", text: last.text + node.text };
    } else {
      out.push(node);
    }
  }
  return out;
}
