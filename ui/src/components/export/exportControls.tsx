import type { AudioCodec, Container, EncoderInfo, VideoCodec } from "../../bindings";
import { Switch } from "../ui/Toggle";
import type { Settings } from "./exportShared";

/** Interrupteur seul (le libellé est celui du `Field` qui l'entoure). */
export function SwitchButton({
  label,
  on,
  onChange,
}: {
  label: string;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      onClick={() => onChange(!on)}
      className="no-press flex h-7 items-center"
    >
      <Switch on={on} />
    </button>
  );
}

export function Select<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: { value: T; label: string; disabled?: boolean }[];
  onChange: (value: T) => void;
}) {
  return (
    <select
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value as T)}
      className="h-7 w-full field px-1.5 text-sm text-fg outline-none"
    >
      {options.map((o) => (
        <option key={o.value} value={o.value} disabled={o.disabled}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export const VIDEO_CODECS_BY_CONTAINER: Record<Container, VideoCodec[]> = {
  mp4: ["h264", "hevc"],
  mov: ["h264", "hevc", "prores"],
  wav: [],
  mp3: [],
};
export const AUDIO_CODECS_BY_CONTAINER: Record<Container, AudioCodec[]> = {
  mp4: ["aac", "mp3"],
  mov: ["aac", "pcm"],
  wav: ["pcm"],
  mp3: ["mp3"],
};

/** Ce que reçoivent les deux colonnes de la section Avancé (vidéo et audio). */
export type AdvancedColumnProps = {
  settings: Settings;
  encoders: EncoderInfo[] | null;
  encoder: EncoderInfo | null;
  /** Modifie une copie des réglages (le préréglage devient « personnalisé »). */
  set: (change: (s: Settings) => void) => void;
  /** Raison d'un problème sur ce champ, ou null. */
  issue: (field: string) => string | null;
  /** Raison d'un réglage que l'encodeur ne gère pas, ou null s'il le gère. */
  unsupported: (supported: boolean) => string | null;
};
