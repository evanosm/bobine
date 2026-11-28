import { type KeyboardEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { useEased } from "../../lib/eased";
import { useStore } from "../../lib/store";
import {
  cleanVoice,
  defaultVoiceIntensity,
  holdRawVoice,
  rawVoiceStore,
  removeCleanVoice,
  voiceIntensity,
} from "../../project/audioClean";
import { HeadphonesIcon } from "../ui/icons";
import { usePropLook } from "../ui/propLook";
import { isSliderKey } from "../ui/slider";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";

/**
 * « Nettoyer la voix » (audit 2026-11-24) : un interrupteur et UNE intensité pour la réduction
 * de bruit (`clean_voice` du clip), réglé dans la section Son de l'Inspector pour les clips choisis.
 * À côté, l'avant / après (US-7.2) : maintenir pour écouter sans le nettoyage.
 */
export function VoiceCleanControl({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const propLook = usePropLook();
  const levels = clips.map(voiceIntensity);
  const on = clips.length > 0 && levels.every((l) => l != null);
  const intensity = on ? (levels[0] ?? defaultVoiceIntensity()) : defaultVoiceIntensity();
  const [drag, setDrag] = useState<number | null>(null);
  // Annuler ou l'agent change l'intensité : le curseur glisse, il ne saute pas.
  const eased = useEased(intensity, 140, drag === null);
  if (clips.length === 0) return null;
  const finish = () => {
    if (drag !== null) void cleanVoice(clips, drag).then(() => setDrag(null));
  };
  const toggle = () => void (on ? removeCleanVoice(clips) : cleanVoice(clips, intensity));
  return (
    <div className="flex w-full flex-wrap items-center gap-2">
      {propLook ? (
        <Toggle label={t("mixer.cleanVoice")} checked={on} onChange={toggle} />
      ) : (
        <button
          type="button"
          aria-pressed={on}
          onClick={toggle}
          className={`press h-7 shrink-0 rounded-sm px-2 text-2xs font-semibold transition-colors duration-(--dur-fast) ease-(--ease-out) ${on ? "bg-accent-solid text-accent-fg" : "bg-surface-raised text-fg-muted hover:text-fg"}`}
        >
          {t("mixer.cleanVoice")}
        </button>
      )}
      {on && (
        <input
          type="range"
          min={0.1}
          max={1}
          step={0.05}
          value={drag ?? eased}
          aria-label={t("mixer.cleanVoiceAmount")}
          aria-valuetext={`${Math.round((drag ?? eased) * 100)} %`}
          className={`fade-in min-w-32 flex-1 ${propLook ? "slider-thin" : "accent-fg-muted"}`}
          onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
          onChange={(e) => setDrag(Number(e.target.value))}
          onPointerUp={finish}
          onKeyUp={(e) => isSliderKey(e.key) && finish()}
        />
      )}
      {on && <HoldWithoutClean />}
    </div>
  );
}

/**
 * Avant / après : le son joue sans le nettoyage TANT QUE le bouton est tenu (souris ou Entrée).
 * Relâcher, perdre le focus, quitter la fenêtre ou retirer le bouton remet le nettoyage.
 */
const release = () => holdRawVoice(false);

function HoldWithoutClean() {
  const { t } = useTranslation();
  const held = useStore(rawVoiceStore);
  useEffect(() => {
    window.addEventListener("blur", release);
    return () => {
      window.removeEventListener("blur", release);
      release();
    };
  }, []);
  const onKey = (e: KeyboardEvent, down: boolean) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    holdRawVoice(down);
  };
  return (
    <Tooltip label={t("mixer.holdWithoutCleanHint")} side="top">
      <button
        type="button"
        aria-pressed={held}
        aria-label={t("mixer.holdWithoutCleanHint")}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          holdRawVoice(true);
        }}
        onPointerUp={release}
        onPointerCancel={release}
        onLostPointerCapture={release}
        onKeyDown={(e) => onKey(e, true)}
        onKeyUp={(e) => onKey(e, false)}
        onBlur={release}
        className={`press fade-in grid h-7 shrink-0 select-none grid-cols-[auto_1fr] items-center gap-1.5 rounded-sm px-2 text-2xs font-semibold transition-colors duration-(--dur-fast) ease-(--ease-out) ${held ? "bg-fg text-bg" : "bg-surface-raised text-fg-muted hover:text-fg"}`}
      >
        <HeadphonesIcon size={14} />
        {/* Les deux libellés occupent la même case : le bouton ne change pas de largeur. */}
        <span className="grid">
          <span className={`col-start-1 row-start-1 ${held ? "opacity-0" : ""}`}>
            {t("mixer.holdWithoutClean")}
          </span>
          <span className={`col-start-1 row-start-1 ${held ? "" : "opacity-0"}`} aria-hidden>
            {t("mixer.withoutClean")}
          </span>
        </span>
      </button>
    </Tooltip>
  );
}
