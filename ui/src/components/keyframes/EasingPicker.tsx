import { save } from "@tauri-apps/plugin-dialog";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Easing } from "../../bindings";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import {
  asBezier,
  type EasingPreset,
  easingName,
  isPreset,
  MAIN_PRESETS,
  MORE_PRESETS,
  removeUserEasing,
  saveUserEasing,
  serializeLibrary,
  userEasings,
  withIntensity,
} from "../../project/easings";
import { Button } from "../ui/Button";
import { ChevronDownIcon, DownloadIcon, SaveIcon, TrashIcon } from "../ui/icons";
import { NameDialog } from "../ui/NameDialog";
import { NumberField } from "../ui/NumberField";
import { radioKeyDown } from "../ui/radioGroup";
import { isSliderKey } from "../ui/slider";
import { CurveEditor } from "./CurveEditor";
import { EasingThumb, EasingThumbs } from "./EasingThumbs";

/**
 * Choix de l'easing d'une ou plusieurs keyframes (knowledge/12, V5) en trois niveaux :
 * 1. 8 vignettes animées au survol, appliquées en un clic, et un curseur d'intensité ;
 * 2. « Plus… » : les autres courbes, les ressorts et la bibliothèque de l'utilisateur ;
 * 3. « Avancé » : l'éditeur cubic-bezier ou le rebond d'un ressort, « Enregistrer comme
 *    préréglage », export de la bibliothèque en JSON.
 * `value` à `null` : sélection aux easings différents (aucune vignette cochée).
 */
export function EasingPicker({
  value,
  onChange,
  valueAt,
  large = false,
}: {
  value: Easing | null;
  onChange: (easing: Easing) => void;
  valueAt?: ((p: number) => string) | undefined;
  /** Panneau Courbe du layout Keyframes : éditeur en grand, « Avancé » ouvert. */
  large?: boolean;
}) {
  const { t } = useTranslation();
  const library = useStore(userEasings);
  // Intensité (Jitter) : relative à la dernière courbe choisie, remise à 100 % quand la
  // sélection change.
  const [base, setBase] = useState<Easing | null>(value);
  const [intensity, setIntensity] = useState(100);
  const valueKey = JSON.stringify(value);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `valueKey` résume `value`
  useEffect(() => {
    if (!base || !value || JSON.stringify(withIntensity(base, intensity / 100)) !== valueKey) {
      setBase(value);
      setIntensity(100);
    }
  }, [valueKey]);
  const [more, setMore] = useState(false);
  const [advanced, setAdvanced] = useState(large);
  const [naming, setNaming] = useState(false);

  const pick = (easing: Easing) => {
    setBase(easing);
    onChange(withIntensity(easing, intensity / 100));
  };
  const commitIntensity = () => {
    if (!base) return;
    const next = withIntensity(base, intensity / 100);
    if (JSON.stringify(next) !== valueKey) onChange(next);
  };
  const name = value ? easingName(value) : null;

  const exportLibrary = async () => {
    const path = await save({
      defaultPath: "bobine-easings.json",
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!path) return;
    try {
      await commands.exportEasings(path, serializeLibrary(userEasings.get()));
      notify("ok", t("easings.exported"));
    } catch (error) {
      notify("error", `${t("easings.exportFailed")} ${String(error)}`);
    }
  };

  const thumbs = (list: EasingPreset[]) => (
    <EasingThumbs
      label={t("easings.presets")}
      presets={list}
      value={value != null ? base : null}
      onPick={pick}
      columns={4}
    />
  );

  return (
    // En grand (panneau Courbe) : préréglages et éditeur côte à côte si la place le permet.
    <div className={large ? "@container" : ""}>
      <div className={large ? "grid gap-x-6 gap-y-2 @2xl:grid-cols-2" : "flex flex-col gap-2"}>
        <div className="flex flex-col gap-2">
          <p className="text-2xs text-fg-muted">
            {value == null
              ? t("easings.mixed")
              : name === "custom"
                ? t("easings.names.custom")
                : tk(`easings.names.${name}`)}
          </p>
          {thumbs(MAIN_PRESETS)}

          <label className="flex items-center gap-2 text-sm text-fg-muted">
            <span className="w-20 shrink-0">{t("easings.intensity")}</span>
            <input
              type="range"
              min={0}
              max={100}
              step={5}
              value={intensity}
              disabled={!base || base.type === "linear" || base.type === "hold"}
              className="min-w-0 flex-1 accent-accent"
              onChange={(e) => setIntensity(Number(e.target.value))}
              // Une transaction quand on lâche le curseur, pas une par cran, et aucune sans
              // changement (simple clic, Tab).
              onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
              onPointerUp={commitIntensity}
              onKeyUp={(e) => isSliderKey(e.key) && commitIntensity()}
            />
            <span className="tabular w-10 text-right text-fg">{intensity} %</span>
          </label>

          <Disclosure open={more} onToggle={() => setMore(!more)} label={t("easings.more")}>
            {thumbs(MORE_PRESETS)}
            {library.length > 0 && (
              <>
                <p className="pt-1 text-2xs font-semibold text-fg-muted">{t("easings.library")}</p>
                <div
                  role="radiogroup"
                  aria-label={t("easings.library")}
                  onKeyDown={radioKeyDown}
                  className="grid grid-cols-4 gap-1"
                >
                  {library.map((u) => (
                    <div key={u.name} className="group relative">
                      <EasingThumb
                        easing={u.easing}
                        label={u.name}
                        selected={value != null && isPreset(value, u.easing)}
                        onPick={() => pick(u.easing)}
                      />
                      <button
                        type="button"
                        aria-label={t("easings.removeFromLibrary", { name: u.name })}
                        title={t("easings.removeFromLibrary", { name: u.name })}
                        className="absolute top-0.5 right-0.5 flex h-5 w-5 items-center justify-center rounded-sm bg-surface text-fg-muted opacity-0 group-hover:opacity-100 hover:text-fg focus-visible:opacity-100"
                        onClick={() => void removeUserEasing(u.name)}
                      >
                        <TrashIcon size={12} aria-hidden />
                      </button>
                    </div>
                  ))}
                </div>
              </>
            )}
          </Disclosure>
        </div>

        <div className="flex flex-col gap-2">
          <Disclosure
            open={advanced}
            onToggle={() => setAdvanced(!advanced)}
            label={t("easings.advanced")}
          >
            <fieldset className="flex gap-1">
              <legend className="sr-only">{t("easings.kind")}</legend>
              {(["curve", "spring"] as const).map((kind) => {
                const active =
                  kind === "spring" ? value?.type === "spring" : value?.type !== "spring";
                return (
                  <button
                    key={kind}
                    type="button"
                    aria-pressed={active}
                    className={`press h-7 flex-1 rounded-md text-sm ${active ? "bg-surface-raised text-fg" : "text-fg-muted hover:text-fg"}`}
                    onClick={() => {
                      if (active) return;
                      pick(
                        kind === "spring"
                          ? { type: "spring", bounce: 0.4 }
                          : {
                              type: "bezier",
                              ...(asBezier(value ?? { type: "ease_in_out" }) ?? {
                                x1: 0.42,
                                y1: 0,
                                x2: 0.58,
                                y2: 1,
                              }),
                            },
                      );
                    }}
                  >
                    {t(`easings.kinds.${kind}`)}
                  </button>
                );
              })}
            </fieldset>
            {value?.type === "spring" ? (
              <NumberField
                label={t("easings.bounce")}
                value={Math.round((value.bounce ?? 0) * 100)}
                unit="%"
                min={0}
                max={100}
                defaultValue={40}
                onCommit={(v) => pick({ type: "spring", bounce: v / 100 })}
              />
            ) : (
              <CurveEditor
                easing={value ?? { type: "ease_in_out" }}
                onCommit={pick}
                size={large ? 280 : 200}
                valueAt={valueAt}
              />
            )}
            <div className="flex flex-wrap gap-1 pt-1">
              <Button
                variant="ghost"
                icon={SaveIcon}
                disabled={!value}
                onClick={() => setNaming(true)}
              >
                {t("easings.saveAsPreset")}
              </Button>
              <Button
                variant="ghost"
                icon={DownloadIcon}
                disabled={library.length === 0}
                onClick={() => void exportLibrary()}
              >
                {t("easings.exportLibrary")}
              </Button>
            </div>
          </Disclosure>
        </div>

        <NameDialog
          open={naming}
          title={t("easings.saveAsPreset")}
          label={t("easings.presetName")}
          onClose={() => setNaming(false)}
          onSubmit={(presetName) => {
            if (value) void saveUserEasing(presetName, value);
          }}
        />
      </div>
    </div>
  );
}

function Disclosure({
  open,
  onToggle,
  label,
  children,
}: {
  open: boolean;
  onToggle: () => void;
  label: string;
  children: ReactNode;
}) {
  return (
    <section className="flex flex-col gap-1.5 border-t border-border pt-1.5">
      <button
        type="button"
        aria-expanded={open}
        onClick={onToggle}
        className="flex h-6 items-center gap-1 text-left text-2xs font-semibold text-fg-muted hover:text-fg"
      >
        <ChevronDownIcon
          size={14}
          aria-hidden
          className={`transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "" : "-rotate-90"}`}
        />
        {label}
      </button>
      {open && children}
    </section>
  );
}
