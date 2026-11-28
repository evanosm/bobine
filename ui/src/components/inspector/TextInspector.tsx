import { type CSSProperties, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, TextSource, TextStylePatch_Deserialize } from "../../bindings";
import { tk } from "../../i18n";
import { textOf } from "../../project/clipSource";
import { run } from "../../project/dispatch";
import { lookOf, lookStyle, TEXT_LOOKS, type TextLook } from "../../project/textPresets";
import { loadEmbeddedFont } from "../text/embeddedFonts";
import { Tiles } from "../ui/Tiles";
import { CaptionInspector } from "./CaptionInspector";
import { BlockTitle } from "./FrameBlock";
import { TextStyleFields } from "./TextStyleFields";

/**
 * Style d'un texte (V3) : son contenu, les styles prêts en vignettes (Scène, règle 6), puis
 * police, remplissage et le reste. Chaque réglage envoie UNE transaction (`SetTextStyle`,
 * `SetTextContent`) : une étape d'annulation, et exactement ce que l'agent enverrait.
 * Plusieurs clips : tous à la fois.
 */
export function TextInspector({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const texts = clips.flatMap((c) => {
    const text = textOf(c);
    return text ? [{ clip: c, text }] : [];
  });
  const first = texts[0];
  if (!first) return null;
  const ids = texts.map((x) => x.clip.id);
  const set = (patch: TextStylePatch_Deserialize, what: string) =>
    void run("history.setTextStyle", [{ type: "SetTextStyle", clips: ids, style: patch }], {
      prop: what,
    });
  // Un style prêt suit la taille de police de chaque texte (bandeau, contour) : une commande
  // par texte, une seule étape d'annulation.
  const applyLook = (look: TextLook) =>
    void run(
      "history.applyLook",
      texts.map(({ clip, text }) => ({
        type: "SetTextStyle" as const,
        clips: [clip.id],
        style: lookStyle(look, text.style.font_size ?? 96),
      })),
      { name: tk(`text.looks.${look}`) },
    );
  const active = lookOf(first.text.style);

  return (
    <>
      {texts.length === 1 && <ContentField clip={first.clip} text={first.text} />}
      {texts.length === 1 && first.text.caption && <CaptionInspector clip={first.clip} />}
      <BlockTitle>{t("text.looks.heading")}</BlockTitle>
      <LookTiles
        active={texts.every((x) => lookOf(x.text.style) === active) ? active : null}
        onPick={applyLook}
      />
      <TextStyleFields idPrefix="inspector.text" style={first.text.style} set={set} />
    </>
  );
}

/**
 * Styles prêts en grille 3 × 2 (Scène) : « Aa » dessiné dans chaque style, la vignette du style
 * porté cernée d'accent. Groupe radio au clavier (flèches).
 */
function LookTiles({
  active,
  onPick,
}: {
  active: TextLook | null;
  onPick: (look: TextLook) => void;
}) {
  const { t } = useTranslation();
  const [, setLoaded] = useState(0);
  // Polices embarquées des styles : chargées une fois, l'aperçu se redessine ensuite.
  useEffect(() => {
    let alive = true;
    const families = new Set(TEXT_LOOKS.map((look) => lookStyle(look, 96).font_family ?? ""));
    void Promise.all([...families].map(loadEmbeddedFont)).then(() => {
      if (alive) setLoaded((n) => n + 1);
    });
    return () => {
      alive = false;
    };
  }, []);
  return (
    <Tiles
      label={t("text.looks.heading")}
      columns={3}
      active={active}
      onPick={onPick}
      items={TEXT_LOOKS.map((look) => ({
        id: look,
        label: tk(`text.looks.${look}`),
        content: (
          <span aria-hidden style={lookCss(look)} className="text-lg leading-none">
            {t("text.looks.sample")}
          </span>
        ),
      }))}
    />
  );
}

/**
 * « Aa » dans un style prêt, d'après le MÊME patch que celui envoyé au moteur : police, graisse,
 * remplissage, contour et bandeau. Le blanc suit le texte de l'interface (lisible en thème
 * clair) ; sur un bandeau il reste blanc.
 */
function lookCss(look: TextLook): CSSProperties {
  const style = lookStyle(look, 96);
  const band = style.background?.enabled ? style.background.color : null;
  const fill = style.fill?.type === "solid" ? style.fill.color.toUpperCase() : "#FFFFFFFF";
  const white = fill === "#FFFFFFFF";
  const color = band ? "#FFFFFF" : white ? "var(--color-fg)" : fill.slice(0, 7);
  return {
    fontFamily: `"${style.font_family ?? "Montserrat"}", sans-serif`,
    fontWeight: style.font_weight ?? 800,
    color: fill.endsWith("00") ? "transparent" : color,
    WebkitTextStroke: style.stroke?.enabled ? "1px var(--color-fg)" : undefined,
    backgroundColor: band ? band.slice(0, 7) : undefined,
    padding: band ? "2px 7px" : undefined,
    borderRadius: band ? "var(--radius-xs)" : undefined,
  };
}

/** Texte du clip : modifiable ici (et par double-clic dans le viewer). */
function ContentField({ clip, text }: { clip: Clip; text: TextSource }) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(text.text);
  useEffect(() => setDraft(text.text), [text.text]);
  const commit = () => {
    if (draft !== text.text) {
      void run("history.editText", [{ type: "SetTextContent", clip: clip.id, text: draft }]);
    }
  };
  return (
    <label className="flex flex-col gap-1 pb-1.5">
      <span className="text-2xs font-semibold text-fg-muted">{t("text.inspector.content")}</span>
      <textarea
        value={draft}
        rows={3}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          // Ctrl/Cmd+Entrée valide ; Entrée seule passe à la ligne.
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            commit();
          }
          if (e.key === "Escape") setDraft(text.text);
        }}
        className="min-h-16 w-full resize-y field px-2 py-1.5 text-sm text-fg outline-none"
      />
    </label>
  );
}
