import type {
  ExportPreset_Serialize,
  ExportSettings_Serialize,
  Rational,
  VideoSettings_Serialize,
} from "../../bindings";
import { tk } from "../../i18n";

export type Settings = ExportSettings_Serialize;
export type Preset = ExportPreset_Serialize;

export const FOLDER_KEY = "bobine.export.folder";
export const TEMPLATE_KEY = "bobine.export.template";
/** Id du dernier préréglage choisi : l'écran s'ouvre dessus (un créateur de Shorts ne le refait pas). */
export const PRESET_KEY = "bobine.export.preset";
export const DEFAULT_TEMPLATE = "{projet} - {preset}";

export const FPS_CHOICES: { label: string; value: Rational }[] = [
  { label: "23,976", value: { num: 24000, den: 1001 } },
  { label: "24", value: { num: 24, den: 1 } },
  { label: "25", value: { num: 25, den: 1 } },
  { label: "29,97", value: { num: 30000, den: 1001 } },
  { label: "30", value: { num: 30, den: 1 } },
  { label: "50", value: { num: 50, den: 1 } },
  { label: "59,94", value: { num: 60000, den: 1001 } },
  { label: "60", value: { num: 60, den: 1 } },
];

export const SIZES: [number, number][] = [
  [3840, 2160],
  [2560, 1440],
  [1920, 1080],
  [1280, 720],
  [1080, 1920],
  [1080, 1350],
  [1080, 1080],
];

export function readLocal(key: string, fallback: string): string {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

export function writeLocal(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // pas grave : on redemandera la prochaine fois
  }
}
export function defaultVideo(): VideoSettings_Serialize {
  return {
    codec: "h264",
    encoder: null,
    profile: "high",
    width: null,
    height: null,
    scale_mode: "fill",
    fps: null,
    max_fps: null,
    rate_control: "vbr",
    bitrate_kbps: 8000,
    bitrate_kbps_high_fps: null,
    max_bitrate_kbps: null,
    quality: 23,
    keyframe_seconds: 2,
    b_frames: 2,
    ten_bit: false,
  };
}

export function presetLabel(preset: Preset): string {
  return preset.name_key ? tk(preset.name_key) : preset.name;
}
