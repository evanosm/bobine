import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { createStore, useStore } from "../../lib/store";
import { meanRate } from "../../project/clipTiming";
import { setSpeed } from "../../project/retouch";
import { NumberField } from "../ui/NumberField";
import { Toggle } from "../ui/Toggle";

/** Mode ripple du changement de vitesse : la suite suit (par défaut) ou non. */
const rippleStore = createStore(true);

const QUICK_SPEEDS = [0.25, 0.5, 1, 2, 4];

/**
 * Vitesse (V4), dépliée depuis sa ligne de la pile : seul endroit où on la règle en détail.
 * La vitesse, les valeurs rapides et le mode ripple.
 */
export function SpeedFields({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const ripple = useStore(rippleStore);
  const media = clips.filter((c) => c.source.type === "media");
  const first = media[0];
  if (!first) return null;
  const ids = media.map((c) => c.id);
  const speed = first.props.speed ?? { type: "constant" as const, rate: 1 };
  const percent = Math.round(meanRate(first) * 100);
  return (
    <>
      <NumberField
        label={t("speed.speed")}
        value={percent}
        unit="%"
        min={10}
        max={1000}
        step={5}
        defaultValue={100}
        onCommit={(v) => setSpeed(ids, Math.min(10, Math.max(0.1, v / 100)), ripple)}
      />
      <div className="flex gap-1 pl-5.5">
        {QUICK_SPEEDS.map((rate) => (
          <button
            key={rate}
            type="button"
            onClick={() => setSpeed(ids, rate, ripple)}
            className={`h-field flex-1 rounded-md text-2xs tabular ${
              speed.rate === rate
                ? "bg-accent-solid text-accent-fg"
                : "bg-surface-raised text-fg-muted hover:text-fg"
            }`}
          >
            {`${rate * 100} %`}
          </button>
        ))}
      </div>
      <div className="pl-5.5">
        <Toggle label={t("speed.ripple")} checked={ripple} onChange={rippleStore.set} />
      </div>
    </>
  );
}
