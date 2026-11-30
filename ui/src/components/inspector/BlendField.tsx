import { useTranslation } from "react-i18next";
import type { BlendMode, Clip } from "../../bindings";
import { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { Row } from "../ui/Row";

const MODES: BlendMode[] = ["normal", "screen", "add", "multiply"];
const SELECT = "h-field w-full field px-2 text-sm";

/**
 * Mode de fusion du calque avec ce qui est dessous (P2) : écran et addition éclaircissent (fuites
 * de lumière, étincelles filmées sur noir), multiplication assombrit. Plusieurs clips : le mode
 * du premier, appliqué à tous.
 */
export function BlendField({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const first = clips[0];
  if (!first) return null;
  return (
    <Row label={t("blend.label")} labelWidth="md" className="h-prop">
      <select
        aria-label={t("blend.label")}
        className={SELECT}
        value={first.props.blend_mode ?? "normal"}
        onChange={(e) =>
          void run("history.blendMode", [
            {
              type: "SetBlendMode",
              clips: clips.map((c) => c.id),
              mode: e.target.value as BlendMode,
            },
          ])
        }
      >
        {MODES.map((mode) => (
          <option key={mode} value={mode}>
            {tk(`blend.${mode}`)}
          </option>
        ))}
      </select>
    </Row>
  );
}
