import * as Popover from "@radix-ui/react-popover";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type FontList, type Paint } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { loadEmbeddedFont } from "../text/embeddedFonts";
import { importFonts } from "../text/textActions";
import { ColorInput } from "../ui/ColorInput";
import { ChevronDownIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";

/** Champs de style partagés par Texte et Forme (section Style). */

const RECENT_KEY = "bobine.fonts.recent";

function readRecent(): string[] {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(parsed) ? parsed.filter((f): f is string => typeof f === "string") : [];
  } catch {
    return [];
  }
}

/** Les polices choisies récemment (confort de cette machine, pas du projet). */
function rememberFont(font: string): void {
  try {
    const next = [font, ...readRecent().filter((f) => f !== font)].slice(0, 5);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    // stockage indisponible : pas de récentes
  }
}

/**
 * Choix de la police (audit du 2026-11-24, P1-6) : recherche, chaque ligne dans sa police, les
 * récentes puis les polices embarquées en tête. La liste a une hauteur fixe : filtrer ne fait pas
 * sauter la fenêtre.
 */
export function FontPicker({
  value,
  onChange,
}: {
  value: string;
  onChange: (font: string) => void;
}) {
  const { t } = useTranslation();
  const [fonts, setFonts] = useState<FontList | null>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [recent, setRecent] = useState<string[]>([]);
  useEffect(() => {
    let cancelled = false;
    void commands
      .listFonts()
      .then((list) => {
        if (!cancelled) setFonts(list);
      })
      .catch(reportIpcError);
    return () => {
      cancelled = true;
    };
  }, []);
  const known =
    fonts == null ||
    [...fonts.embedded, ...fonts.project, ...fonts.system, "emoji"].includes(value);
  // Des centaines de polices du système : les groupes ne sont recalculés que si la liste ou la
  // recherche change, pas à chaque rendu de l'Inspector pendant la lecture (audit panels-3).
  const groups = useMemo(() => {
    const wanted = query.trim().toLocaleLowerCase();
    const keep = (list: readonly string[]) =>
      list.filter((f) => !wanted || f.toLocaleLowerCase().includes(wanted));
    const all = fonts ? [...fonts.embedded, ...fonts.project, ...fonts.system] : [value];
    return [
      {
        id: "recent",
        label: t("text.fonts.recent"),
        fonts: keep(recent.filter((f) => all.includes(f))),
      },
      { id: "embedded", label: t("text.fonts.embedded"), fonts: keep(fonts?.embedded ?? [value]) },
      { id: "project", label: t("text.fonts.project"), fonts: keep(fonts?.project ?? []) },
      { id: "system", label: t("text.fonts.system"), fonts: keep(fonts?.system ?? []) },
    ].filter((g) => g.fonts.length > 0);
  }, [fonts, query, recent, value, t]);
  // Les polices embarquées ne sont chargées dans la page qu'à l'ouverture de la liste.
  useEffect(() => {
    if (open && fonts) for (const f of fonts.embedded) void loadEmbeddedFont(f);
  }, [open, fonts]);

  const choose = (font: string) => {
    rememberFont(font);
    onChange(font);
    setOpen(false);
  };
  const first = groups[0]?.fonts[0];
  return (
    <div className="flex items-center gap-1 py-0.5">
      <Popover.Root
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (next) {
            setQuery("");
            setRecent(readRecent());
          }
        }}
      >
        <Popover.Trigger asChild>
          <button
            type="button"
            aria-label={t("text.inspector.font")}
            className="press flex h-field min-w-0 flex-1 items-center gap-1 field px-2 text-left text-sm"
          >
            <span className="min-w-0 flex-1 truncate" style={{ fontFamily: fontStack(value) }}>
              {known ? value : t("text.fonts.missing", { font: value })}
            </span>
            <ChevronDownIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
          </button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content
            align="start"
            sideOffset={4}
            className="float-in z-50 flex h-80 w-64 flex-col overflow-hidden rounded-lg border border-border bg-surface shadow-[var(--shadow-float)]"
          >
            <div className="border-b border-border p-2">
              <SearchField label={t("text.fonts.search")} value={query} onChange={setQuery} />
            </div>
            {/* biome-ignore lint/a11y/noStaticElementInteractions: Entrée dans le champ de recherche choisit la première police */}
            <div
              className="min-h-0 flex-1 overflow-y-auto py-1"
              onKeyDown={(e) => {
                if (e.key === "Enter" && first && e.target instanceof HTMLInputElement)
                  choose(first);
              }}
            >
              {groups.length === 0 && (
                <p className="p-4 text-center text-2xs text-fg-subtle">{t("text.fonts.noMatch")}</p>
              )}
              {groups.map((group) => (
                <div key={group.id}>
                  <h4 className="px-3 pt-1.5 pb-0.5 text-2xs font-semibold text-fg-subtle">
                    {group.label}
                  </h4>
                  {group.fonts.map((font) => (
                    <button
                      key={font}
                      type="button"
                      onClick={() => choose(font)}
                      aria-current={font === value}
                      style={{
                        fontFamily: fontStack(font),
                        contentVisibility: "auto",
                        containIntrinsicSize: "auto 28px",
                      }}
                      className={`flex h-7 w-full items-center px-3 text-left text-sm transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-field-hover ${
                        font === value ? "bg-accent-subtle text-fg" : "text-fg"
                      }`}
                    >
                      <span className="truncate">{font}</span>
                    </button>
                  ))}
                </div>
              ))}
              <button
                type="button"
                onClick={() => choose("emoji")}
                className="flex h-7 w-full items-center px-3 text-left text-sm text-fg-muted hover:bg-field-hover"
              >
                {t("text.fonts.emoji")}
              </button>
            </div>
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                void importFonts();
              }}
              className="h-8 shrink-0 border-t border-border px-3 text-left text-sm text-fg-muted hover:bg-field-hover hover:text-fg"
            >
              {t("text.fonts.import")}
            </button>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    </div>
  );
}

/** Pile CSS d'une police du projet : la police, puis une famille de secours. */
function fontStack(font: string): string {
  return font === "emoji" ? "sans-serif" : `"${font}", sans-serif`;
}

/** Couleur pleine ou dégradé linéaire (deux couleurs et un angle). */
export function PaintField({
  paint,
  onChange,
}: {
  paint: Paint;
  onChange: (paint: Paint) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Row label={t("text.inspector.paint")}>
        <Segmented
          size="sm"
          value={paint.type}
          options={[
            { value: "solid", label: t("text.inspector.solid") },
            { value: "linear_gradient", label: t("text.inspector.gradient") },
          ]}
          onChange={(type) =>
            onChange(
              type === "solid"
                ? { type: "solid", color: paint.type === "solid" ? paint.color : paint.from }
                : {
                    type: "linear_gradient",
                    from: paint.type === "solid" ? paint.color : paint.from,
                    to: "#FFB800",
                    angle: 90,
                  },
            )
          }
        />
      </Row>
      {paint.type === "solid" ? (
        <ColorField
          label={t("text.inspector.color")}
          value={paint.color}
          onChange={(color) => onChange({ type: "solid", color })}
        />
      ) : (
        <>
          <ColorField
            label={t("text.inspector.from")}
            value={paint.from}
            onChange={(from) => onChange({ ...paint, from })}
          />
          <ColorField
            label={t("text.inspector.to")}
            value={paint.to}
            onChange={(to) => onChange({ ...paint, to })}
          />
          <NumberField
            label={t("text.inspector.angle")}
            value={paint.angle}
            unit="°"
            min={-360}
            max={360}
            defaultValue={90}
            onCommit={(angle) => onChange({ ...paint, angle })}
          />
        </>
      )}
    </>
  );
}

/** Couleur `#RRGGBB[AA]` : sélecteur du système pour la teinte, l'opacité est conservée. */
export function ColorField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (hex: string) => void;
}) {
  const rgb = value.slice(0, 7);
  const alpha = value.length === 9 ? value.slice(7) : "";
  return (
    <Row label={label}>
      <span className="flex items-center gap-2">
        <ColorInput aria-label={label} value={rgb} onCommit={(hex) => onChange(`${hex}${alpha}`)} />
        <span className="tabular font-mono text-2xs text-fg-muted">{value}</span>
      </span>
    </Row>
  );
}

export function ChipButton({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="h-field rounded-md border border-border bg-surface-raised px-2.5 text-left text-2xs text-fg hover:border-border-strong"
    >
      {children}
    </button>
  );
}
