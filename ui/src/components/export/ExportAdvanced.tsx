import { useTranslation } from "react-i18next";
import type { EncoderInfo } from "../../bindings";
import { AdvancedAudio } from "./ExportAdvancedAudio";
import { AdvancedVideo } from "./ExportAdvancedVideo";
import type { Settings } from "./exportShared";

/**
 * Réglages experts de l'export, en deux colonnes (vidéo, audio). Un réglage que l'encodeur ou le
 * conteneur ne gère pas est grisé avec la raison, jamais ignoré.
 */
export function Advanced({
  settings,
  encoders,
  encoder,
  update,
  issueFor,
  reason,
}: {
  settings: Settings;
  encoders: EncoderInfo[] | null;
  encoder: EncoderInfo | null;
  update: (change: (s: Settings) => Settings) => void;
  issueFor: (field: string) => { code: string } | undefined;
  reason: (code: string) => string;
}) {
  const { t } = useTranslation();
  const label = encoder?.label ?? "—";
  const column = {
    settings,
    encoders,
    encoder,
    set: (change: (s: Settings) => void) =>
      update((s) => {
        change(s);
        return s;
      }),
    unsupported: (supported: boolean) =>
      supported ? null : t("export.issues.unsupported_by_encoder", { encoder: label }),
    issue: (field: string) => {
      const found = issueFor(field);
      return found ? reason(found.code) : null;
    },
  };
  return (
    <div className="grid grid-cols-1 gap-x-8 gap-y-0.5 @2xl:grid-cols-2">
      <AdvancedVideo {...column} />
      <AdvancedAudio {...column} />
    </div>
  );
}
