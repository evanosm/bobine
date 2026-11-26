import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Rational } from "../../bindings";
import { FRAME_RATES, formatRate, rateFromNumber, sameRate } from "../../project/compositions";

const CUSTOM = "custom";

/** Cadence : 23,976 à 120 i/s, ou personnalisée (saisie, convertie en rationnel exact). */
export function FrameRateField({
  value,
  onChange,
}: {
  value: Rational;
  onChange: (fps: Rational) => void;
}) {
  const { t, i18n } = useTranslation();
  const known = FRAME_RATES.findIndex((r) => sameRate(r, value));
  const [custom, setCustom] = useState(known < 0);
  const [text, setText] = useState(String(Math.round((value.num / value.den) * 1000) / 1000));
  useEffect(() => {
    if (known >= 0) setCustom(false);
  }, [known]);

  const commit = () => {
    const fps = rateFromNumber(Number(text.replace(",", ".")));
    if (fps) onChange(fps);
  };

  return (
    <div className="flex items-center gap-2 text-sm text-fg-muted">
      <select
        aria-label={t("composition.frameRate")}
        value={custom ? CUSTOM : String(known)}
        onChange={(e) => {
          if (e.target.value === CUSTOM) {
            setCustom(true);
            return;
          }
          const fps = FRAME_RATES[Number(e.target.value)];
          if (fps) onChange(fps);
        }}
        className="h-7 w-40 field px-1.5 text-fg outline-none"
      >
        {FRAME_RATES.map((rate, index) => (
          <option key={`${rate.num}/${rate.den}`} value={String(index)}>
            {t("composition.fpsValue", { fps: formatRate(rate, i18n.language) })}
          </option>
        ))}
        <option value={CUSTOM}>{t("composition.customRate")}</option>
      </select>
      {custom && (
        <input
          aria-label={t("composition.customRate")}
          inputMode="decimal"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && commit()}
          className="tabular h-7 w-20 field px-2 text-fg outline-none"
        />
      )}
    </div>
  );
}
