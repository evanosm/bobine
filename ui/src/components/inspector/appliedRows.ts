import type { Clip, Track } from "../../bindings";
import { keysOf } from "../../project/animation";
import { isRetimed, meanRate } from "../../project/clipTiming";
import { FLICKS_PER_SECOND } from "../../time";

/**
 * Pile « Appliqué » de l'Inspector (prototype Propriétés, audit 2026-11-24) : une ligne par
 * chose qui modifie VRAIMENT le clip, rien pour ce qui ne l'est pas. Module pur (testé) : la
 * dérivation « clips → lignes », sans i18n ni IPC. Le panneau formate et déplie.
 */

/** Ce qu'on peut faire apparaître sans rien appliquer (focus, menu Ajouter) : la ligne attend. */
export type PinKind = "fade" | "speed";

/** Propriétés animables d'une ligne « Animation ». */
export type MotionProp =
  | "position"
  | "scale"
  | "scale_xy"
  | "rotation"
  | "opacity"
  | "text_reveal"
  | "volume_db";

const MOTION_PROPS: MotionProp[] = [
  "position",
  "scale",
  "scale_xy",
  "rotation",
  "opacity",
  "text_reveal",
  "volume_db",
];

/** Propriétés que posent les animations d'entrée et de sortie (`entryExit.ts`). */
const ENTRY_PROPS: MotionProp[] = ["opacity", "scale", "position", "text_reveal"];

type Base = {
  /** Stable d'un rendu à l'autre : clé React, ouverture, focus. */
  id: string;
  /** Clips que la ligne règle (plusieurs en sélection multiple). */
  clips: string[];
  /** Ligne ouverte à la demande (focus, menu Ajouter) : rien n'est encore appliqué. */
  pending: boolean;
};

export type AppliedRow =
  | (Base & { kind: "entry" | "exit"; seconds: number })
  | (Base & { kind: "motion"; prop: MotionProp; points: number })
  | (Base & { kind: "fade"; fadeIn: number; fadeOut: number; audio: boolean })
  | (Base & {
      kind: "speed";
      rate: number;
    });

export type RowKind = AppliedRow["kind"];

/** Un clip de la sélection et ce que le panneau sait de lui (lu dans le projet). */
export type RowSource = {
  clip: Clip;
  track: Track;
};

export type RowOptions = {
  /** Un seul clip (ou une vidéo et son son liés) : sinon, seulement ce qui est commun. */
  single: boolean;
  /** Lignes demandées sans rien appliquer. */
  pinned: PinKind[];
};

/** Les lignes d'UN clip, dans l'ordre d'affichage. */
function rowsOfClip(source: RowSource): AppliedRow[] {
  const { clip, track } = source;
  const id = clip.id;
  const rows: AppliedRow[] = [];
  const base = (key: string) => ({ id: `${key}:${id}`, clips: [id], pending: false });

  // Animation : entrée, propriétés animées, sortie.
  const { entry, exit, free } = splitAnimation(clip);
  if (entry > 0) rows.push({ ...base("entry"), kind: "entry", seconds: entry });
  for (const prop of free)
    rows.push({
      ...base(`motion.${prop}`),
      kind: "motion",
      prop,
      points: keysOf(clip, prop).length,
    });
  if (exit > 0) rows.push({ ...base("exit"), kind: "exit", seconds: exit });

  if (clip.source.type === "media" && isRetimed(clip)) {
    rows.push({
      ...base("speed"),
      kind: "speed",
      rate: meanRate(clip),
    });
  }

  const fadeIn = (clip.props.fade_in?.duration ?? 0) / FLICKS_PER_SECOND;
  const fadeOut = (clip.props.fade_out?.duration ?? 0) / FLICKS_PER_SECOND;
  if (fadeIn > 0 || fadeOut > 0)
    rows.push({ ...base("fade"), kind: "fade", fadeIn, fadeOut, audio: track.kind === "audio" });

  return rows;
}

/**
 * Sépare les keyframes des propriétés d'image : une ENTRÉE est un groupe d'au moins deux points
 * qui part du début du clip et tient dans sa fenêtre (3 s au plus, le tiers du clip), une SORTIE
 * l'inverse à la fin. Une propriété qui a d'autres points (zoom lent du début à la fin) est une
 * animation libre, montrée seule. Renvoie les durées (secondes, 0 = aucune).
 */
export function splitAnimation(clip: Clip): { entry: number; exit: number; free: MotionProp[] } {
  const duration = clip.duration;
  const window = Math.min(3 * FLICKS_PER_SECOND, duration / 3);
  const edge = FLICKS_PER_SECOND / 20;
  let entryEnd = 0;
  let exitStart = duration;
  const free: MotionProp[] = [];
  for (const prop of MOTION_PROPS) {
    const times = keysOf(clip, prop)
      .map((k) => k.time)
      .sort((a, b) => a - b);
    if (times.length === 0) continue;
    if (!ENTRY_PROPS.includes(prop)) {
      free.push(prop);
      continue;
    }
    const head = times.filter((t) => t <= window);
    const tail = times.filter((t) => t >= duration - window && !head.includes(t));
    const isEntry = head.length >= 2 && (head[0] ?? edge) < edge;
    const isExit = tail.length >= 2 && (tail[tail.length - 1] ?? 0) > duration - edge;
    const rest = times.filter(
      (t) => !(isEntry && head.includes(t)) && !(isExit && tail.includes(t)),
    );
    if (rest.length > 0) {
      free.push(prop);
      continue;
    }
    if (isEntry) entryEnd = Math.max(entryEnd, head[head.length - 1] ?? 0);
    if (isExit) exitStart = Math.min(exitStart, tail[0] ?? duration);
  }
  return {
    entry: entryEnd / FLICKS_PER_SECOND,
    exit: (duration - exitStart) / FLICKS_PER_SECOND,
    free,
  };
}

/** Ce qui identifie une ligne d'un clip à l'autre (sélection multiple). */
function signature(row: AppliedRow): string {
  switch (row.kind) {
    case "motion":
      return `motion.${row.prop}`;
    default:
      return row.kind;
  }
}

/** Fusionne la même chose posée sur plusieurs clips en une ligne. */
function merge(rows: AppliedRow[]): AppliedRow {
  const first = rows[0] as AppliedRow;
  const clips = rows.flatMap((r) => r.clips);
  const id = `${signature(first)}:*`;
  return { ...first, id, clips };
}

/** Lignes à afficher pour la sélection, dans l'ordre : animation, vitesse, fondus. */
export function appliedRows(sources: RowSource[], options: RowOptions): AppliedRow[] {
  const perClip = sources.map(rowsOfClip);
  let rows: AppliedRow[];
  if (options.single || sources.length <= 1) {
    rows = perClip.flat();
  } else {
    // Sélection multiple : ce que TOUS les clips ont, une ligne pour tous.
    const first = perClip[0] ?? [];
    rows = first.flatMap((row) => {
      const key = signature(row);
      const matches = perClip.map((list) => list.find((r) => signature(r) === key));
      return matches.every((m) => m !== undefined) ? [merge(matches as AppliedRow[])] : [];
    });
  }
  return [...rows, ...pendingRows(sources, options, rows)];
}

/** Lignes demandées (`pinned`) qui n'existent pas encore, pour les clips qui les acceptent. */
function pendingRows(sources: RowSource[], options: RowOptions, rows: AppliedRow[]): AppliedRow[] {
  const multi = !options.single && sources.length > 1;
  const result: AppliedRow[] = [];
  for (const kind of options.pinned) {
    if (rows.some((r) => r.kind === kind)) continue;
    const accepted = sources.filter((s) => pinAccepted(kind, s));
    if (accepted.length === 0) continue;
    const target = multi ? accepted : accepted.slice(0, 1);
    const clips = target.map((s) => s.clip.id);
    const id = `${kind}:${multi ? "*" : clips[0]}`;
    const base = { id, clips, pending: true };
    if (kind === "fade")
      result.push({
        ...base,
        kind,
        fadeIn: 0,
        fadeOut: 0,
        audio: target.every((s) => s.track.kind === "audio"),
      });
    else if (kind === "speed") result.push({ ...base, kind, rate: 1 });
  }
  return result;
}

/** Une ligne en attente n'a de sens que pour un clip qui accepte ce réglage. */
export function pinAccepted(kind: PinKind, source: RowSource): boolean {
  switch (kind) {
    case "fade":
      // Une caméra (0.6-C) n'a pas d'image à fondre.
      return source.clip.source.type !== "camera";
    case "speed":
      return source.clip.source.type === "media";
  }
}
