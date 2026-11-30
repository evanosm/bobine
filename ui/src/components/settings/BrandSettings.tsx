import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type BrandKit_Serialize as BrandKit,
  type Corner,
  commands,
  type WatermarkKind,
} from "../../bindings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { CAPTION_STYLES } from "../../project/captionStyles";
import {
  brandKitsStore,
  loadBrandKits,
  newBrandKit,
  reportBrandError,
  saveBrandKit,
} from "../brandkit/brandKit";
import { FontPicker } from "../inspector/styleFields";
import { Button } from "../ui/Button";
import { ColorInput } from "../ui/ColorInput";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Segmented } from "../ui/Segmented";
import { Toggle } from "../ui/Toggle";
import { Applied, useApplied } from "./Applied";

const CORNERS: Corner[] = ["top_left", "top_right", "bottom_left", "bottom_right"];
const LOGO_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "svg"];

/** Un champ de texte de réglage, enregistré à la sortie du champ ou par Entrée. */
function TextLine({
  label,
  value,
  onCommit,
  maxLength,
}: {
  label: string;
  value: string;
  onCommit: (text: string) => void;
  maxLength: number;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => {
    if (draft.trim() !== value) onCommit(draft.trim());
  };
  return (
    <Row label={label} size="md" as="label">
      <input
        value={draft}
        maxLength={maxLength}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && commit()}
        className="h-field w-full field px-2 text-sm text-fg outline-none"
      />
    </Row>
  );
}

/**
 * Réglages > Marque (2026-11-30) : le kit de marque du compte (logo, police, couleurs, filigrane,
 * carte de fin, style des sous-titres). Un kit pour Gratuit et Starter, plusieurs au-delà
 * (`limit`, du jeton de droits). Chaque changement est enregistré dans la foulée, comme les
 * autres réglages ; Rust le garde sur la machine et l'envoie au compte.
 */
export function BrandSettings() {
  const { t } = useTranslation();
  const view = useStore(brandKitsStore);
  const [shownId, setShownId] = useState<string | null>(null);
  const [saved, flash] = useApplied();

  useEffect(() => {
    void loadBrandKits();
  }, []);

  if (!view) return null;
  const kit = view.kits.find((k) => k.id === (shownId ?? view.active)) ?? view.kits[0];
  const canAdd = view.kits.length < view.limit;

  const create = async () => {
    const fresh = newBrandKit(
      view.kits.length === 0 ? t("brandKit.firstName") : t("brandKit.otherName"),
    );
    if (await saveBrandKit(fresh)) setShownId(fresh.id);
  };

  if (!kit) {
    return (
      <div className="flex flex-col items-start gap-3 py-6">
        <p className="text-sm text-fg-muted">{t("brandKit.empty")}</p>
        <Button variant="primary" onClick={() => void create()}>
          {t("brandKit.create")}
        </Button>
      </div>
    );
  }

  const change = async (patch: Partial<BrandKit>) => {
    if (await saveBrandKit({ ...kit, ...patch })) flash();
  };
  const watermark = (patch: Partial<BrandKit["watermark"]>) =>
    void change({ watermark: { ...kit.watermark, ...patch } });
  const endCard = (patch: Partial<BrandKit["end_card"]>) =>
    void change({ end_card: { ...kit.end_card, ...patch } });

  const chooseLogo = async () => {
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: t("brandKit.logoFiles"), extensions: LOGO_EXTENSIONS }],
    });
    if (typeof picked !== "string") return;
    try {
      const logo = await commands.importBrandLogo(kit.id, picked);
      await change({ logo });
    } catch (error) {
      reportBrandError(error);
    }
  };

  const remove = async () => {
    try {
      brandKitsStore.set(await commands.deleteBrandKit(kit.id));
      setShownId(null);
    } catch (error) {
      reportBrandError(error);
    }
  };

  const makeActive = async (id: string) => {
    setShownId(id);
    try {
      brandKitsStore.set(await commands.setActiveBrandKit(id));
    } catch (error) {
      reportBrandError(error);
    }
  };

  const look = kit.captions_look ?? "default";

  return (
    <div className="flex flex-col gap-4">
      {(view.kits.length > 1 || canAdd) && view.limit > 1 && (
        <section className="flex flex-wrap items-center gap-2">
          {view.kits.length > 1 && (
            <Segmented
              label={t("brandKit.kits")}
              value={kit.id}
              onChange={(id) => void makeActive(id)}
              options={view.kits.map((k) => ({ value: k.id, label: k.name }))}
            />
          )}
          {canAdd && (
            <Button variant="ghost" onClick={() => void create()}>
              {t("brandKit.add")}
            </Button>
          )}
        </section>
      )}

      <section className="flex flex-col gap-1">
        <div className="flex items-center justify-between">
          <h3 className="text-2xs font-semibold text-fg-muted">{t("brandKit.identity")}</h3>
          <Applied shown={saved} />
        </div>
        <TextLine
          label={t("brandKit.name")}
          value={kit.name}
          maxLength={60}
          onCommit={(name) => name && void change({ name })}
        />
        <Row label={t("brandKit.logo")} size="md" contentClassName="flex items-center gap-2">
          {kit.logo && (
            <span className="text-sm text-fg tabular-nums">
              {t("brandKit.logoSize", { width: kit.logo.info.width, height: kit.logo.info.height })}
            </span>
          )}
          <Button variant="ghost" onClick={() => void chooseLogo()}>
            {kit.logo ? t("brandKit.replaceLogo") : t("brandKit.chooseLogo")}
          </Button>
          {kit.logo && (
            <Button
              variant="ghost"
              onClick={() =>
                void change({
                  logo: null,
                  watermark: {
                    ...kit.watermark,
                    enabled: kit.watermark.enabled && kit.watermark.kind !== "logo",
                  },
                })
              }
            >
              {t("brandKit.removeLogo")}
            </Button>
          )}
        </Row>
        <Row label={t("brandKit.font")} size="md">
          <FontPicker value={kit.font} onChange={(font) => void change({ font })} />
        </Row>
        {(["primary", "accent", "text"] as const).map((key) => (
          <Row key={key} label={t(`brandKit.colors.${key}`)} size="md">
            <ColorInput
              value={kit.colors[key]}
              aria-label={t(`brandKit.colors.${key}`)}
              onCommit={(hex) =>
                void change({ colors: { ...kit.colors, [key]: hex.slice(0, 7).toUpperCase() } })
              }
            />
          </Row>
        ))}
      </section>

      <section className="flex flex-col gap-1 border-t border-border pt-3">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("brandKit.watermark")}</h3>
        <Toggle
          label={t("brandKit.watermarkOn")}
          checked={kit.watermark.enabled}
          onChange={(enabled) =>
            watermark({
              enabled,
              // Sans logo, le filigrane part en texte (le nom du kit) plutôt que d'être refusé.
              ...(enabled && !kit.logo
                ? { kind: "text" as WatermarkKind, text: kit.watermark.text || kit.name }
                : {}),
            })
          }
        />
        {kit.watermark.enabled && (
          <>
            <Row label={t("brandKit.watermarkKind")} size="md">
              <Segmented<WatermarkKind>
                value={kit.watermark.kind}
                onChange={(kind) =>
                  watermark({ kind, text: kit.watermark.text || (kind === "text" ? kit.name : "") })
                }
                options={[
                  {
                    value: "logo",
                    label: t("brandKit.kinds.logo"),
                    disabled: !kit.logo,
                    reason: t("brandKit.needsLogo"),
                  },
                  { value: "text", label: t("brandKit.kinds.text") },
                ]}
              />
            </Row>
            {kit.watermark.kind === "text" && (
              <TextLine
                label={t("brandKit.watermarkText")}
                value={kit.watermark.text}
                maxLength={120}
                onCommit={(text) => text && watermark({ text })}
              />
            )}
            <Row label={t("brandKit.corner")} size="md">
              <Segmented<Corner>
                value={kit.watermark.corner}
                onChange={(corner) => watermark({ corner })}
                options={CORNERS.map((c) => ({ value: c, label: tk(`brandKit.corners.${c}`) }))}
              />
            </Row>
            <NumberField
              label={t("brandKit.size")}
              value={kit.watermark.size}
              unit="%"
              precision={0}
              defaultValue={12}
              min={3}
              max={40}
              onCommit={(size) => watermark({ size: Math.round(size) })}
            />
            <NumberField
              label={t("brandKit.opacity")}
              value={Math.round((kit.watermark.opacity ?? 1) * 100)}
              unit="%"
              precision={0}
              defaultValue={85}
              min={5}
              max={100}
              onCommit={(v) => watermark({ opacity: Math.round(v) / 100 })}
            />
          </>
        )}
      </section>

      <section className="flex flex-col gap-1 border-t border-border pt-3">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("brandKit.endCard")}</h3>
        <Toggle
          label={t("brandKit.endCardOn")}
          checked={kit.end_card.enabled}
          onChange={(enabled) =>
            endCard({ enabled, text: kit.end_card.text || (enabled ? kit.name : "") })
          }
        />
        {kit.end_card.enabled && (
          <>
            <TextLine
              label={t("brandKit.endCardText")}
              value={kit.end_card.text}
              maxLength={120}
              onCommit={(text) => text && endCard({ text })}
            />
            <NumberField
              label={t("brandKit.duration")}
              value={kit.end_card.duration_ms / 1000}
              unit="s"
              precision={1}
              step={0.5}
              defaultValue={2}
              min={0.5}
              max={10}
              onCommit={(s) => endCard({ duration_ms: Math.round(s * 1000) })}
            />
          </>
        )}
      </section>

      <section className="flex flex-col gap-1 border-t border-border pt-3">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("brandKit.captions")}</h3>
        <Row label={t("brandKit.captionsLook")} size="md">
          <select
            value={look}
            aria-label={t("brandKit.captionsLook")}
            onChange={(e) =>
              void change({ captions_look: e.target.value === "default" ? null : e.target.value })
            }
            className="h-field w-full field px-2 text-sm text-fg outline-none"
          >
            <option value="default">{t("brandKit.lookDefault")}</option>
            {CAPTION_STYLES.map((id) => (
              <option key={id} value={id}>
                {tk(`captions.styles.${id}`)}
              </option>
            ))}
          </select>
        </Row>
      </section>

      <section className="border-t border-border pt-3">
        <Button variant="ghost" onClick={() => void remove()}>
          {t("brandKit.delete")}
        </Button>
      </section>
    </div>
  );
}
