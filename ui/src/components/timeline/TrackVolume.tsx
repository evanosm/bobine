import { type PointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Command_Deserialize,
  commands,
  type DuckingChange_Deserialize,
  type Track,
  type TrackRole,
} from "../../bindings";
import { formatNumber } from "../../lib/format";
import { reportIpcError } from "../../lib/ipc";
import { run } from "../../project/dispatch";
import { useSequence } from "../../project/useProject";
import { flicksToSeconds, secondsToFlicks } from "../../time";
import { duckingOf, isDucked, setTrackDucking, trackStateCommand } from "../sound/ducking";
import { isSliderKey } from "../ui/slider";
import { Toggle } from "../ui/Toggle";

/** Rôles proposés dans le menu d'une piste audio : les pistes Voix pilotent le ducking. */
export const TRACK_ROLES: TrackRole[] = ["unset", "voice", "music", "ambience"];

/**
 * Rôle d'une piste. Passer une piste en Musique la fait aussi baisser sous la voix, si son
 * ducking n'a jamais été réglé (même étape d'annulation, l'interrupteur du menu le montre).
 */
export function setTrackRole(track: Track, role: TrackRole) {
  const duckMusic = role === "music" && track.ducking == null;
  void run("mixer.history.trackRole", [
    trackStateCommand(track.id, { role, ducking: duckMusic ? { enabled: true } : undefined }),
  ]);
}

/**
 * Curseur d'un réglage de piste dans le menu. Pendant le glissement, le lecteur fait ENTENDRE la
 * valeur (`showInViewer`, sans étape d'historique) ; elle n'est envoyée qu'au relâchement (une
 * étape d'annulation par réglage). Double-clic : valeur par défaut. Annuler ou Bob change la
 * valeur : le curseur la suit, sauf pendant un glissement.
 */
function MenuSlider({
  label,
  value,
  min,
  max,
  step,
  reset,
  format,
  command,
  history,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  reset: number;
  format: (value: number) => string;
  /** La commande qui pose cette valeur. */
  command: (value: number) => Command_Deserialize;
  /** Libellé de l'étape d'annulation. */
  history: string;
}) {
  const [shown, setShown] = useState(value);
  const editing = useRef(false);
  useEffect(() => {
    if (!editing.current) setShown(value);
  }, [value]);

  const commit = (next: number) => {
    editing.current = false;
    if (next !== value) void run(history, [command(next)]);
    // Un clic sans glisser ne crée pas d'étape vide ; le lecteur revient au projet.
    else void commands.showInViewer(null).catch(reportIpcError);
  };
  const listen = (next: number) => {
    setShown(next);
    void commands
      .showInViewer({ label: "", origin: "user", commands: [command(next)] })
      .catch(reportIpcError);
  };
  // Capture : le relâchement hors du curseur valide quand même.
  const startEdit = (e: PointerEvent<HTMLInputElement>) => {
    editing.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const text = format(shown);

  return (
    <label className="flex flex-col gap-1">
      <span className="flex items-center justify-between text-xs text-fg-muted">
        {label}
        <span className="tabular text-fg">{text}</span>
      </span>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={shown}
        aria-valuetext={text}
        className="w-full accent-fg-muted"
        onPointerDown={startEdit}
        onChange={(e) => listen(Number(e.target.value))}
        onPointerUp={() => commit(shown)}
        onKeyUp={(e) => isSliderKey(e.key) && commit(shown)}
        onDoubleClick={() => {
          setShown(reset);
          commit(reset);
        }}
      />
    </label>
  );
}

const decibels = (value: number) => `${value > 0 ? "+" : ""}${formatNumber(value, 1)} dB`;
const milliseconds = (value: number) => `${formatNumber(value, 0)} ms`;
const toMs = (flicks: number) => Math.round(flicksToSeconds(flicks) * 1000);

/** Volume d'une piste audio, de -60 à +12 dB, dans le menu de la piste. */
export function TrackVolume({ track }: { track: Track }) {
  const { t } = useTranslation();
  return (
    // Les flèches règlent le curseur, pas la navigation du menu.
    // biome-ignore lint/a11y/noStaticElementInteractions: le conteneur ne fait que retenir les touches du curseur
    <div className="px-2.5 py-1.5" onKeyDown={(e) => e.stopPropagation()}>
      <MenuSlider
        label={t("mixer.volume")}
        value={track.volume_db ?? 0}
        min={-60}
        max={12}
        step={0.5}
        reset={0}
        format={decibels}
        history="mixer.history.trackMix"
        command={(volume_db) => ({ ...trackStateCommand(track.id, {}), volume_db })}
      />
    </div>
  );
}

/**
 * « Baisser sous la voix » dans le menu d'une piste audio : interrupteur, puis intensité,
 * descente et remontée. Calculé en direct par le mixeur (lecture et export), sans keyframes.
 */
export function TrackDuckingControls({ track }: { track: Track }) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const ducking = duckingOf(track);
  const isVoice = track.role === "voice";
  const hasVoice = sequence?.tracks.some((other) => other.role === "voice") ?? false;
  const duck = (change: DuckingChange_Deserialize) =>
    trackStateCommand(track.id, { ducking: change });
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: le conteneur ne fait que retenir les touches des réglages
    <div className="flex flex-col gap-2 px-2.5 py-1.5" onKeyDown={(e) => e.stopPropagation()}>
      <Toggle
        label={t("ducking.title")}
        checked={isDucked(track)}
        disabled={isVoice}
        onChange={(enabled) => setTrackDucking(track, { enabled })}
      />
      {isVoice && <p className="text-2xs text-fg-subtle">{t("ducking.isVoice")}</p>}
      {isDucked(track) && (
        <>
          {!hasVoice && <p className="text-2xs text-fg-subtle">{t("ducking.noVoice")}</p>}
          <MenuSlider
            label={t("ducking.amount")}
            value={ducking.amount_db ?? -12}
            min={-40}
            max={0}
            step={1}
            reset={-12}
            format={(value) => `${formatNumber(value, 0)} dB`}
            history="mixer.history.duckingSetting"
            command={(amount_db) => duck({ amount_db })}
          />
          <MenuSlider
            label={t("ducking.attack")}
            value={toMs(ducking.attack)}
            min={0}
            max={1000}
            step={10}
            reset={50}
            format={milliseconds}
            history="mixer.history.duckingSetting"
            command={(ms) => duck({ attack: secondsToFlicks(ms / 1000) })}
          />
          <MenuSlider
            label={t("ducking.release")}
            value={toMs(ducking.release)}
            min={0}
            max={2000}
            step={50}
            reset={500}
            format={milliseconds}
            history="mixer.history.duckingSetting"
            command={(ms) => duck({ release: secondsToFlicks(ms / 1000) })}
          />
        </>
      )}
    </div>
  );
}
