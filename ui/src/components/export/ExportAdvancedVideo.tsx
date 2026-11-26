import { useTranslation } from "react-i18next";
import type { Container, RateControl, VideoCodec, VideoSettings_Serialize } from "../../bindings";
import { tk } from "../../i18n";
import { NumberField } from "../ui/NumberField";
import { Field } from "../ui/Row";
import {
  type AdvancedColumnProps,
  AUDIO_CODECS_BY_CONTAINER,
  Select,
  SwitchButton,
  VIDEO_CODECS_BY_CONTAINER,
} from "./exportControls";
import { defaultVideo, FPS_CHOICES, SIZES } from "./exportShared";

/** Colonne vidéo de la section Avancé : conteneur, codec, encodeur, taille, cadence, débit. */
export function AdvancedVideo({
  settings,
  encoders,
  encoder,
  set,
  issue,
  unsupported,
}: AdvancedColumnProps) {
  const { t } = useTranslation();
  const video = settings.video;
  const setVideo = (change: (v: VideoSettings_Serialize) => void) =>
    set((s) => {
      if (s.video) change(s.video);
    });
  const label = encoder?.label ?? "—";
  const containerOptions: { value: Container; label: string }[] = [
    { value: "mp4", label: "MP4" },
    { value: "mov", label: "MOV" },
    { value: "wav", label: t("export.containers.wav") },
    { value: "mp3", label: t("export.containers.mp3") },
  ];
  const sizeKey = video?.width && video.height ? `${video.width}x${video.height}` : "sequence";
  const known = SIZES.some(([w, h]) => `${w}x${h}` === sizeKey) || sizeKey === "sequence";
  const fpsKey = video?.fps ? `${video.fps.num}/${video.fps.den}` : "sequence";
  const available = encoders?.filter((e) => e.codec === video?.codec) ?? [];

  return (
    <section className="flex flex-col">
      <h3 className="mb-1 text-2xs font-semibold text-fg-muted">{t("export.video")}</h3>
      <Field label={t("export.fields.container")}>
        <Select
          label={t("export.fields.container")}
          value={settings.container}
          options={containerOptions}
          onChange={(container) =>
            set((s) => {
              s.container = container;
              const codecs = AUDIO_CODECS_BY_CONTAINER[container];
              if (!codecs.includes(s.audio.codec)) s.audio.codec = codecs[0] ?? "aac";
              if (container === "wav" || container === "mp3") s.video = null;
              else if (!s.video) s.video = defaultVideo();
              else if (!VIDEO_CODECS_BY_CONTAINER[container].includes(s.video.codec))
                s.video.codec = "h264";
            })
          }
        />
      </Field>
      {video ? (
        <>
          <Field label={t("export.fields.video.codec")}>
            <Select
              label={t("export.fields.video.codec")}
              value={video.codec}
              // Un codec sans encodeur sur cette machine n'est pas proposé.
              options={(["h264", "hevc", "prores"] as VideoCodec[])
                .filter(
                  (c) => c === video.codec || !encoders || encoders.some((e) => e.codec === c),
                )
                .map((c) => ({
                  value: c,
                  label: tk(`export.codecs.${c}`),
                  disabled: !VIDEO_CODECS_BY_CONTAINER[settings.container].includes(c),
                }))}
              onChange={(codec) =>
                setVideo((v) => {
                  v.codec = codec;
                  v.encoder = null;
                  v.profile = codec === "h264" ? "high" : null;
                  v.ten_bit = codec === "prores";
                })
              }
            />
          </Field>
          <Field label={t("export.fields.video.encoder")} disabledReason={issue("video.encoder")}>
            <Select
              label={t("export.fields.video.encoder")}
              value={video.encoder ?? "auto"}
              options={[
                { value: "auto", label: t("export.auto") },
                ...available.map((e) => ({
                  value: e.name,
                  label: `${e.label}${e.hardware ? ` (${t("export.hardware")})` : ""}`,
                })),
              ]}
              onChange={(name) =>
                setVideo((v) => {
                  v.encoder = name === "auto" ? null : name;
                })
              }
            />
          </Field>
          <Field
            label={t("export.fields.video.profile")}
            disabledReason={
              encoder && encoder.profiles.length === 0
                ? t("export.issues.profile_auto", { encoder: label })
                : issue("video.profile")
            }
          >
            <Select
              label={t("export.fields.video.profile")}
              value={video.profile ?? "default"}
              options={[
                { value: "default", label: t("export.auto") },
                ...(encoder?.profiles ?? []).map((p) => ({ value: p, label: p })),
              ]}
              onChange={(p) =>
                setVideo((v) => {
                  v.profile = p === "default" ? null : p;
                })
              }
            />
          </Field>
          <Field label={t("export.fields.video.size")}>
            <Select
              label={t("export.fields.video.size")}
              value={known ? sizeKey : "custom"}
              options={[
                { value: "sequence", label: t("export.sequenceValue") },
                ...SIZES.map(([w, h]) => ({ value: `${w}x${h}`, label: `${w} × ${h}` })),
                { value: "custom", label: t("export.customValue") },
              ]}
              onChange={(key) =>
                setVideo((v) => {
                  if (key === "sequence") {
                    v.width = null;
                    v.height = null;
                  } else if (key === "custom") {
                    v.width = v.width ?? 1920;
                    v.height = (v.height ?? 1080) + 2; // sort des tailles connues
                  } else {
                    const [w, h] = key.split("x").map(Number);
                    v.width = w ?? null;
                    v.height = h ?? null;
                  }
                })
              }
            />
          </Field>
          {!known && (
            <>
              <NumberField
                label={t("export.fields.video.width")}
                value={video.width}
                unit="px"
                defaultValue={1920}
                min={16}
                max={8192}
                step={2}
                onCommit={(w) =>
                  setVideo((v) => {
                    v.width = Math.round(w / 2) * 2;
                  })
                }
              />
              <NumberField
                label={t("export.fields.video.height")}
                value={video.height}
                unit="px"
                defaultValue={1080}
                min={16}
                max={8192}
                step={2}
                onCommit={(h) =>
                  setVideo((v) => {
                    v.height = Math.round(h / 2) * 2;
                  })
                }
              />
            </>
          )}
          <Field label={t("export.fields.video.fps")}>
            <Select
              label={t("export.fields.video.fps")}
              value={fpsKey}
              options={[
                { value: "sequence", label: t("export.sequenceValue") },
                ...FPS_CHOICES.map((c) => ({
                  value: `${c.value.num}/${c.value.den}`,
                  label: `${c.label} ${t("export.units.fps")}`,
                })),
              ]}
              onChange={(key) =>
                setVideo((v) => {
                  if (key === "sequence") v.fps = null;
                  else {
                    const [num, den] = key.split("/").map(Number);
                    v.fps = { num: num ?? 30, den: den ?? 1 };
                  }
                })
              }
            />
          </Field>
          {/* Sans débit réglable (ProRes : la qualité vient du profil), les champs disparaissent. */}
          {!(encoder && encoder.rate_controls.length === 0) && (
            <>
              <Field
                label={t("export.fields.video.rate_control")}
                disabledReason={issue("video.rate_control")}
              >
                <Select<RateControl>
                  label={t("export.fields.video.rate_control")}
                  value={video.rate_control}
                  options={(["cbr", "vbr", "quality"] as RateControl[]).map((r) => ({
                    value: r,
                    label: `${tk(`export.rateControls.${r}`)}${encoder && !encoder.rate_controls.includes(r) ? ` (${t("export.notSupported")})` : ""}`,
                    disabled: !!encoder && !encoder.rate_controls.includes(r),
                  }))}
                  onChange={(r) =>
                    setVideo((v) => {
                      v.rate_control = r;
                    })
                  }
                />
              </Field>
              {video.rate_control === "quality" ? (
                <NumberField
                  label={t("export.fields.video.quality")}
                  value={video.quality}
                  unit="CRF"
                  defaultValue={23}
                  min={0}
                  max={51}
                  onCommit={(q) =>
                    setVideo((v) => {
                      v.quality = Math.round(q);
                    })
                  }
                />
              ) : (
                <>
                  <NumberField
                    label={t("export.fields.video.bitrate")}
                    value={video.bitrate_kbps / 1000}
                    unit="Mb/s"
                    defaultValue={8}
                    min={0.1}
                    max={400}
                    step={0.5}
                    precision={1}
                    onCommit={(b) =>
                      setVideo((v) => {
                        v.bitrate_kbps = Math.round(b * 1000);
                        v.bitrate_kbps_high_fps = null;
                      })
                    }
                  />
                  <NumberField
                    label={t("export.fields.video.max_bitrate")}
                    value={(video.max_bitrate_kbps ?? video.bitrate_kbps * 1.5) / 1000}
                    unit="Mb/s"
                    defaultValue={(video.bitrate_kbps * 1.5) / 1000}
                    min={0.1}
                    max={600}
                    step={0.5}
                    precision={1}
                    onCommit={(b) =>
                      setVideo((v) => {
                        v.max_bitrate_kbps = Math.round(b * 1000);
                      })
                    }
                    disabled={video.rate_control !== "vbr"}
                  />
                </>
              )}
            </>
          )}
          <NumberField
            label={t("export.fields.video.keyframes")}
            value={video.keyframe_seconds}
            unit="s"
            defaultValue={2}
            min={0.1}
            max={20}
            step={0.5}
            precision={1}
            onCommit={(k) =>
              setVideo((v) => {
                v.keyframe_seconds = k;
              })
            }
          />
          <Field
            label={t("export.fields.video.b_frames")}
            disabledReason={unsupported(encoder?.b_frames ?? true)}
          >
            <NumberField
              label=""
              value={video.b_frames}
              unit=""
              defaultValue={2}
              min={0}
              max={4}
              onCommit={(b) =>
                setVideo((v) => {
                  v.b_frames = Math.round(b);
                })
              }
            />
          </Field>
          <Field
            label={t("export.fields.video.ten_bit")}
            disabledReason={
              video.codec === "prores"
                ? t("export.issues.prores_always_10bit")
                : unsupported(encoder?.ten_bit ?? true)
            }
          >
            <SwitchButton
              label={t("export.fields.video.ten_bit")}
              on={video.ten_bit}
              onChange={(on) =>
                setVideo((v) => {
                  v.ten_bit = on;
                })
              }
            />
          </Field>
        </>
      ) : (
        <p className="mt-2 text-sm text-fg-muted">{t("export.audioOnly")}</p>
      )}
    </section>
  );
}
