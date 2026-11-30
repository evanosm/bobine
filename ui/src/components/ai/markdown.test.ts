import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { BobText } from "./BobText";
import { parseInline, parseMarkdown } from "./markdown";

const html = (text: string) => renderToStaticMarkup(createElement(BobText, { text }));

describe("Markdown des réponses de Bob", () => {
  it("le gras et l'italique deviennent des nœuds, sans les astérisques", () => {
    expect(parseInline("J'ai **coupé 3 silences** et _gardé_ la *fin*.")).toEqual([
      { kind: "text", text: "J'ai " },
      { kind: "strong", children: [{ kind: "text", text: "coupé 3 silences" }] },
      { kind: "text", text: " et " },
      { kind: "em", children: [{ kind: "text", text: "gardé" }] },
      { kind: "text", text: " la " },
      { kind: "em", children: [{ kind: "text", text: "fin" }] },
      { kind: "text", text: "." },
    ]);
    expect(html("**Titre** posé")).toContain("<strong");
    expect(html("**Titre** posé")).not.toContain("**");
  });

  it("le code en ligne garde son contenu tel quel", () => {
    expect(parseInline("piste `s.v1` et `**x**`")).toEqual([
      { kind: "text", text: "piste " },
      { kind: "code", text: "s.v1" },
      { kind: "text", text: " et " },
      { kind: "code", text: "**x**" },
    ]);
  });

  it("des astérisques isolés et les noms de fichiers restent du texte", () => {
    for (const text of [
      "2 * 3 = 6",
      "un * seul",
      "note: **pas fermé",
      "plan_1_final.mov",
      "x*",
      "5 ** 2",
    ]) {
      expect(parseInline(text)).toEqual([{ kind: "text", text }]);
    }
    expect(parseInline("\\*pas italique\\*")).toEqual([{ kind: "text", text: "*pas italique*" }]);
  });

  it("listes à puces et numérotées, titres en gras, paragraphes et retours à la ligne", () => {
    const blocks = parseMarkdown(
      "## Ce que j'ai fait\nJ'ai regardé tes rushs.\nVoici le bilan :\n\n- plan 1 : **sombre**\n* plan 2 : net\n  et bien cadré\n\n3. couper\n4. exporter",
    );
    expect(blocks.map((b) => b.kind)).toEqual(["heading", "paragraph", "list", "list"]);
    expect(blocks[1]).toMatchObject({ kind: "paragraph", lines: [[{}], [{}]] });
    expect(blocks[2]).toMatchObject({ kind: "list", ordered: false });
    expect(blocks[2]?.kind === "list" && blocks[2].items[1]).toEqual([
      { kind: "text", text: "plan 2 : net et bien cadré" },
    ]);
    expect(blocks[3]).toMatchObject({ kind: "list", ordered: true, start: 3 });
    const out = html("## Bilan\n\n1. un\n2. deux\n\nfin\nsuite");
    expect(out).toContain('<p class="font-semibold">');
    expect(out).toContain('<ol class="list-decimal');
    expect(out).toContain("<br/>");
    expect(out).not.toContain("##");
  });

  it("le HTML écrit par le modèle est affiché comme du texte, jamais interprété", () => {
    const out = html('<img src=x onerror="alert(1)"> **<b>gras</b>** [lien](javascript:alert(1))');
    expect(out).not.toContain("<img");
    expect(out).not.toContain("<b>");
    expect(out).not.toContain("<a");
    expect(out).toContain("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;");
    expect(out).toContain("[lien](javascript:alert(1))");
  });

  it("un bloc de code est gardé tel quel, même pas encore refermé", () => {
    expect(parseMarkdown("```\n**brut**\n```")).toEqual([{ kind: "code", text: "**brut**" }]);
    expect(parseMarkdown("```\nen cours")).toEqual([{ kind: "code", text: "en cours" }]);
  });
});
