import { useTranslation } from "react-i18next";
import type { AudioCodec } from "../../bindings";
import { tk } from "../../i18n";
import { NumberField } from "../ui/NumberField";
import { Field } from "../ui/Row";
import {
  type AdvancedColumnProps,
  AUDIO_CODECS_BY_CONTAINER,
  Select,
  SwitchButton,
} from "./exportControls";

/** Colonne audio de la section Avancé : codec, fréquence, canaux, débit, loudness. */
export function AdvancedAudio({ settings, set, issue }: AdvancedColumnProps) {
  const { t } = useTranslation();
  const audio = settings.audio;
  return (
    <section className="flex flex-col">
      <h3 className="mb-1 text-2xs font-semibold text-fg-muted">{t("export.audio")}</h3>
      <Field label={t("export.fields.audio.codec")} disabledReason={issue("audio.codec")}>
        <Select<AudioCodec>
          label={t("export.fields.audio.codec")}
          value={audio.codec}
          options={(["aac", "pcm", "mp3"] as AudioCodec[]).map((c) => ({
            value: c,
            label: tk(`export.audioCodecs.${c}`),
            disabled: !AUDIO_CODECS_BY_CONTAINER[settings.container].includes(c),
          }))}
          onChange={(c) =>
            set((s) => {
              s.audio.codec = c;
            })
          }
        />
      </Field>
      <Field label={t("export.fields.audio.sample_rate")}>
        <Select
          label={t("export.fields.audio.sample_rate")}
          value={String(audio.sample_rate)}
          options={["44100", "48000", "96000"].map((r) => ({
            value: r,
            label: `${Number(r) / 1000} kHz`,
          }))}
          onChange={(r) =>
            set((s) => {
              s.audio.sample_rate = Number(r);
            })
          }
        />
      </Field>
      <Field label={t("export.fields.audio.channels")}>
        <Select
          label={t("export.fields.audio.channels")}
          value={String(audio.channels)}
          options={[
            { value: "1", label: t("export.mono") },
            { value: "2", label: t("export.stereo") },
          ]}
          onChange={(c) =>
            set((s) => {
              s.audio.channels = Number(c);
            })
          }
        />
      </Field>
      {/* Le PCM n'a pas de débit à régler : le champ disparaît. */}
      {audio.codec !== "pcm" && (
        <Field label={t("export.fields.audio.bitrate")}>
          <NumberField
            label=""
            value={audio.bitrate_kbps}
            unit="kb/s"
            defaultValue={320}
            min={64}
            max={512}
            step={32}
            onCommit={(b) =>
              set((s) => {
                s.audio.bitrate_kbps = Math.round(b);
              })
            }
          />
        </Field>
      )}
      <Field label={t("export.fields.audio.loudness")}>
        <SwitchButton
          label={t("export.fields.audio.loudness")}
          on={audio.loudness != null}
          onChange={(on) =>
            set((s) => {
              s.audio.loudness = on ? { target_lufs: -14, true_peak_dbtp: -1 } : null;
            })
          }
        />
      </Field>
      {audio.loudness && (
        <>
          <NumberField
            label={t("export.fields.audio.target_lufs")}
            value={audio.loudness.target_lufs}
            unit="LUFS"
            defaultValue={-14}
            min={-40}
            max={-5}
            step={0.5}
            precision={1}
            onCommit={(l) =>
              set((s) => {
                if (s.audio.loudness) s.audio.loudness.target_lufs = l;
              })
            }
          />
          <NumberField
            label={t("export.fields.audio.true_peak")}
            value={audio.loudness.true_peak_dbtp}
            unit="dBTP"
            defaultValue={-1}
            min={-10}
            max={0}
            step={0.1}
            precision={1}
            onCommit={(p) =>
              set((s) => {
                if (s.audio.loudness) s.audio.loudness.true_peak_dbtp = p;
              })
            }
          />
        </>
      )}
    </section>
  );
}
