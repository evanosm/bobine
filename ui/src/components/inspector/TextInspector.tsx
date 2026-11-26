import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Sequence, TextSource, TextStylePatch_Deserialize } from "../../bindings";
import { tk } from "../../i18n";
import { textOf } from "../../project/clipSource";
import { run } from "../../project/dispatch";
import { TITLE_TEMPLATES, templateStyle } from "../../project/textPresets";
import { Section } from "../ui/Section";
import { ChipButton } from "./styleFields";
import { TextStyleFields } from "./TextStyleFields";

/**
 * Style d'un texte (V3) : son contenu, les modèles, puis police, remplissage et le reste.
 * Chaque réglage envoie UNE commande (`SetTextStyle`, `SetTextContent`) : une étape
 * d'annulation, et exactement ce que l'agent enverrait. Plusieurs clips : tous à la fois.
 */
export function TextInspector({ clips, sequence }: { clips: Clip[]; sequence: Sequence }) {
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

  return (
    <>
      {texts.length === 1 && <ContentField clip={first.clip} text={first.text} />}

      <Section id="inspector.text.templates" title={t("text.inspector.templates")}>
        <div className="grid grid-cols-2 gap-1">
          {TITLE_TEMPLATES.map((template) => (
            <ChipButton
              key={template}
              onClick={() => {
                const preset = templateStyle(template, sequence);
                void run(
                  "history.applyTemplate",
                  [
                    { type: "SetTextStyle", clips: ids, style: preset.style },
                    ...ids.map((clip) => ({
                      type: "SetClipProp" as const,
                      clip,
                      prop: "position" as const,
                      value: preset.position,
                    })),
                  ],
                  { name: tk(`text.templates.${template}`) },
                );
              }}
            >
              {tk(`text.templates.${template}`)}
            </ChipButton>
          ))}
        </div>
      </Section>

      <TextStyleFields idPrefix="inspector.text" style={first.text.style} set={set} />
    </>
  );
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
