import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { NewProjectSettings, Rational } from "../../bindings";
import { useStore } from "../../lib/store";
import { ratioLabel } from "../../project/compositions";
import { createProject, newProjectStore } from "../../project/files";
import { PresetGrid } from "../composition/CompositionDialog";
import { FrameRateField } from "../composition/FrameRateField";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { ChevronDownIcon, ChevronRightIcon } from "../ui/icons";
import { Row } from "../ui/Row";

/**
 * « Nouveau projet » (V1, knowledge/12) : préréglages visuels et « Automatique (d'après le
 * premier clip) », sélectionné par défaut. « Avancé » est replié : résolution exacte, cadence,
 * fréquence d'échantillonnage, espace couleur de travail.
 */
export function NewProjectDialog() {
  const { open, files } = useStore(newProjectStore);
  if (!open) return null;
  return <NewProjectForm files={files} />;
}

function NewProjectForm({ files }: { files: string[] }) {
  const { t } = useTranslation();
  // `null` = Automatique : la séquence prendra le format du premier clip vidéo.
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  const [fps, setFps] = useState<Rational>({ num: 30, den: 1 });
  const [advanced, setAdvanced] = useState(false);
  const [busy, setBusy] = useState(false);

  const close = () => newProjectStore.set({ open: false, files: [] });
  const create = async () => {
    setBusy(true);
    const settings: NewProjectSettings | null = size ? { ...size, fps } : null;
    await createProject(settings, files);
    setBusy(false);
  };

  return (
    <Dialog
      onClose={close}
      title={t("home.newProjectTitle")}
      description={files.length > 0 ? t("home.droppedFiles", { count: files.length }) : undefined}
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" onClick={() => void create()} disabled={busy}>
            {t("home.create")}
          </Button>
        </>
      }
    >
      <PresetGrid
        width={size?.width ?? null}
        height={size?.height ?? null}
        onPick={(preset) => setSize({ width: preset.width, height: preset.height })}
        automatic={{ selected: size == null, onPick: () => setSize(null) }}
      />

      <button
        type="button"
        aria-expanded={advanced}
        onClick={() => setAdvanced(!advanced)}
        className="flex items-center gap-1 self-start text-sm text-fg-muted hover:text-fg"
      >
        {advanced ? (
          <ChevronDownIcon size={16} aria-hidden />
        ) : (
          <ChevronRightIcon size={16} aria-hidden />
        )}
        {t("home.advanced")}
      </button>
      {advanced && (
        <div className="flex flex-col gap-2 rounded-md bg-surface p-3 text-sm text-fg-muted">
          {size != null && (
            <>
              <Row
                label={t("composition.size")}
                labelWidth="xl"
                gap="md"
                contentClassName="flex items-center"
              >
                <SizeFields size={size} onChange={setSize} />
              </Row>
              <Row
                label={t("composition.frameRate")}
                labelWidth="xl"
                gap="md"
                contentClassName="flex items-center"
              >
                <FrameRateField value={fps} onChange={setFps} />
              </Row>
            </>
          )}
          <Row label={t("home.sampleRate")} labelWidth="xl" gap="md">
            48 kHz
          </Row>
          <Row label={t("home.colorSpace")} labelWidth="xl" gap="md">
            {t("home.colorSpaceValue")}
          </Row>
        </div>
      )}
    </Dialog>
  );
}

function SizeFields({
  size,
  onChange,
}: {
  size: { width: number; height: number } | null;
  onChange: (size: { width: number; height: number }) => void;
}) {
  const { t } = useTranslation();
  const current = size ?? { width: 1920, height: 1080 };
  const set = (key: "width" | "height", text: string) => {
    const n = Math.round(Number(text));
    if (Number.isFinite(n) && n >= 16 && n <= 16384) onChange({ ...current, [key]: n - (n % 2) });
  };
  return (
    <span className="flex items-center gap-2">
      <input
        aria-label={t("composition.width")}
        inputMode="numeric"
        defaultValue={current.width}
        key={`w${current.width}`}
        onBlur={(e) => set("width", e.target.value)}
        className="tabular h-7 w-20 field px-2 text-fg outline-none"
      />
      <span aria-hidden>×</span>
      <input
        aria-label={t("composition.height")}
        inputMode="numeric"
        defaultValue={current.height}
        key={`h${current.height}`}
        onBlur={(e) => set("height", e.target.value)}
        className="tabular h-7 w-20 field px-2 text-fg outline-none"
      />
      <span className="tabular text-2xs">{ratioLabel(current.width, current.height)}</span>
    </span>
  );
}
