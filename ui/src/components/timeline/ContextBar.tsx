import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import {
  actionLabel,
  actionsVersion,
  getAction,
  isEnabled,
  runAction,
} from "../../actions/registry";
import type { Clip, SpeedPreset } from "../../bindings";
import { tk } from "../../i18n";
import { focusInspectorSection, openInspectorAt } from "../../layout/inspectorFocus";
import { isPanelOpen, showPanel } from "../../layout/store";
import { createStore, useStore } from "../../lib/store";
import { rateLabel } from "../../project/clipTiming";
import { playheadStore, usePausedPlayhead } from "../../project/playhead";
import {
  freezeFrame,
  previewSpeedCurve,
  reverseClips,
  setSpeed,
  setSpeedPreset,
} from "../../project/retouch";
import { presetKeys, presetOf, SPEED_PRESETS, speedPath } from "../../project/speedCurves";
import { useProject, useSequence } from "../../project/useProject";
import { useSelection } from "../../state/selection";
import { secondsToFlicks } from "../../time";
import { ActionItem } from "../ui/ActionItem";
import {
  BladeIcon,
  BobIcon,
  EyeOffIcon,
  type Icon,
  MarkInIcon,
  MarkOutIcon,
  MoreIcon,
  SkipForwardIcon,
  TextIcon,
  TransitionIcon,
  TrashIcon,
  VolumeIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { Tooltip } from "../ui/Tooltip";
import { isStill, type MiniItem, miniBarClip, miniBarItems } from "../viewer/barPlacement";
import { speedPill } from "./draw";

/**
 * Barre contextuelle flottante au-dessus de la timeline (V0, façon Clipchamp) : 5 à 7 boutons
 * au plus, puis « … ». Sans sélection : ce qui s'applique à toute la vidéo ; avec un clip : ses
 * actions. Uniquement des actions qui EXISTENT (registre). V4 : Vitesse et Fondu ouvrent leur
 * onglet de l'Inspector ; Effets arrivera avec V6.
 */
type Entry =
  | {
      kind: "action";
      id: string;
      icon: Icon;
      /** Libellé court de la barre (le libellé complet reste dans l'infobulle). */
      short: string;
      ai?: boolean;
    }
  | { kind: "volume" }
  /** V3 : ouvre l'onglet Texte (ou Forme) de l'Inspector. */
  | { kind: "text" }
  /** V4 : ouvre l'onglet Vitesse de l'Inspector (clips de fichiers). */
  | { kind: "speed" }
  /** V4 : ouvre l'onglet qui porte les fondus (Vidéo, sinon Audio). */
  | { kind: "fade" };

/** Boutons fixes : ils gardent leur place, avec ou sans sélection. */
const COMMON: Entry[] = [
  { kind: "action", id: "timeline.cut", icon: BladeIcon, short: "contextBar.cut" },
  { kind: "action", id: "text.add", icon: TextIcon, short: "contextBar.text" },
  {
    kind: "action",
    id: "ai.removeSilences",
    icon: BobIcon,
    short: "contextBar.silences",
    ai: true,
  },
];

/**
 * Boutons de la barre : `common` ne bouge jamais ; `selection` s'ajoute à DROITE quand un clip
 * est sélectionné (rien d'autre ne se déplace) ; `more` = contenu de « … » (testé).
 */
export function contextEntries(
  hasClip: boolean,
  hasAudio: boolean,
  /** Un texte ou une forme fait partie de la sélection (V3). */
  hasGraphic = false,
  /** Un clip de fichier (vidéo, son) fait partie de la sélection : sa vitesse se règle (V4). */
  hasMedia = !hasGraphic,
  /**
   * La tête de lecture est DANS un clip sélectionné (audit P1-5) : « Garder jusqu'ici » et
   * « Garder à partir d'ici » passent au premier plan (W et Q).
   */
  playheadInside = false,
): {
  common: Entry[];
  selection: Entry[];
  more: string[];
} {
  if (!hasClip) {
    return {
      common: COMMON,
      selection: [],
      more: [
        "timeline.addMarker",
        "timeline.defaultTransition",
        "timeline.selectAtPlayhead",
        "timeline.zoomFit",
      ],
    };
  }
  const keep: Entry[] = playheadInside
    ? [
        {
          kind: "action",
          id: "timeline.rippleTrimEnd",
          icon: MarkOutIcon,
          short: "contextBar.keepBefore",
        },
        {
          kind: "action",
          id: "timeline.rippleTrimStart",
          icon: MarkInIcon,
          short: "contextBar.keepAfter",
        },
      ]
    : [];
  const disable: Entry = {
    kind: "action",
    id: "timeline.toggleEnabled",
    icon: EyeOffIcon,
    short: "contextBar.disable",
  };
  let selection: Entry[] = [
    ...(hasGraphic ? [{ kind: "text" } as const] : []),
    ...(hasAudio ? [{ kind: "volume" } as const] : []),
    ...(hasMedia ? [{ kind: "speed" } as const] : []),
    { kind: "fade" } as const,
    ...(playheadInside ? keep : [disable]),
    // Même geste que la touche Suppr (audit P0-1) : le libellé dit ce qui va se passer.
    { kind: "action", id: "edit.delete", icon: TrashIcon, short: "contextBar.delete" },
  ];
  // Six boutons de sélection au plus : le fondu reste dans « … » (Fondu d'entrée, de sortie).
  if (selection.length > 6) selection = selection.filter((e) => e.kind !== "fade");
  return {
    common: COMMON,
    selection,
    more: [
      "edit.copy",
      "edit.rippleDelete",
      ...(playheadInside ? ["timeline.toggleEnabled"] : []),
      "timeline.toggleLink",
      "timeline.fadeIn",
      "timeline.fadeOut",
      ...(playheadInside ? [] : ["timeline.rippleTrimStart", "timeline.rippleTrimEnd"]),
    ],
  };
}

/**
 * Boutons de sélection qui restent quand la mini-barre du viewer porte déjà les siens (Scène,
 * 0.6.1) : Style, Vitesse et Fondu n'y sont qu'une fois. Testé.
 */
export function withoutMiniBar(entries: Entry[], items: MiniItem[]): Entry[] {
  const inBar: Partial<Record<Entry["kind"], boolean>> = {
    text: items.includes("style"),
    speed: items.includes("speed"),
    fade: items.includes("fade"),
  };
  return entries.filter((entry) => !inBar[entry.kind]);
}

export function ContextBar() {
  const { t } = useTranslation();
  // Relu quand la sélection, le projet ou les actions changent (état « activé » des boutons).
  useStore(actionsVersion);
  const project = useProject();
  const sequence = useSequence();
  const selection = useSelection();
  const selectedTracks =
    sequence?.tracks.filter((tr) => tr.clips.some((c) => selection.clips.includes(c.id))) ?? [];
  const hasClip = selection.clips.length > 0;
  const hasAudio = selectedTracks.some((tr) => tr.kind === "audio");
  const selectedClips = selectedTracks
    .flatMap((tr) => tr.clips)
    .filter((c) => selection.clips.includes(c.id));
  // Un clip texte.
  const graphic = selectedClips.find((c) => c.source.type === "text");
  const hasMedia = selectedClips.some((c) => c.source.type === "media");
  // Position à l'arrêt seulement : pas de rendu par image pendant la lecture.
  // Pendant la lecture, on garde la dernière position à l'arrêt : la barre ne change pas.
  const paused = usePausedPlayhead();
  const lastPaused = useRef(0);
  if (!paused.playing) lastPaused.current = paused.seconds;
  const at = secondsToFlicks(lastPaused.current);
  const playheadInside = selectedClips.some(
    (c) => at > c.timeline_start && at < c.timeline_start + c.duration,
  );
  const {
    common,
    selection: selectionEntries,
    more,
  } = contextEntries(hasClip, hasAudio, graphic !== undefined, hasMedia, playheadInside);
  // Scène (0.6.1) : ce que la mini-barre du viewer montre déjà pour le calque choisi (Style,
  // Vitesse, Fondu) quitte cette barre. Même règle que le viewer, à la dernière position à l'arrêt.
  const barClip = sequence ? miniBarClip(sequence, selection.clips, at) : null;
  const shown = withoutMiniBar(
    selectionEntries,
    barClip ? miniBarItems(barClip, isStill(barClip, project?.media ?? []), false) : [],
  );
  const mediaClips = selectedClips.filter((c) => c.source.type === "media");

  const renderEntry = (entry: Entry) =>
    entry.kind === "text" ? (
      <BarButton
        key="text"
        icon={TextIcon}
        label={t("contextBar.textStyle")}
        enabled
        onClick={() => openInspectorAt("style")}
      />
    ) : entry.kind === "speed" ? (
      <SpeedMenu key="speed" clips={mediaClips} />
    ) : entry.kind === "fade" ? (
      <BarButton
        key="fade"
        icon={TransitionIcon}
        label={t("contextBar.fade")}
        enabled
        onClick={() => openInspectorAt("fade")}
      />
    ) : entry.kind === "volume" ? (
      <BarButton
        key="volume"
        icon={VolumeIcon}
        label={t("contextBar.volume")}
        enabled
        onClick={() => openInspectorAt("volume")}
      />
    ) : (
      <ActionButton
        key={entry.id}
        id={entry.id}
        icon={entry.icon}
        short={tk(entry.short)}
        ai={entry.ai ?? false}
      />
    );

  return (
    <div
      role="toolbar"
      aria-label={t("contextBar.title")}
      // Jamais plus large que sa place : elle ne recouvre pas les boutons de zoom voisins.
      className="flex h-9 min-w-0 max-w-full items-center gap-0.5 overflow-hidden"
    >
      {common.map(renderEntry)}
      <span className="mx-0.5 h-4 w-px bg-border-strong" />
      <Menu>
        <Tooltip label={t("contextBar.more")}>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("contextBar.more")}
              className="press flex h-8 w-8 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg data-[state=open]:bg-pressed"
            >
              <MoreIcon size={20} aria-hidden />
            </button>
          </MenuTrigger>
        </Tooltip>
        <MenuContent>
          {/* Depuis le registre : raccourci affiché à côté de chaque entrée (audit timeline-11). */}
          {more.map((id) => (
            <ActionItem key={id} id={id} />
          ))}
        </MenuContent>
      </Menu>
      {/* Actions du clip : à droite des fixes, elles entrent sans déplacer les autres boutons. */}
      {shown.length > 0 && (
        <div className="bar-in flex items-center gap-0.5">
          <span className="mx-0.5 h-4 w-px bg-border-strong" />
          {shown.map(renderEntry)}
        </div>
      )}
    </div>
  );
}

/** Menu Vitesse ouvert (Ctrl/Cmd+R ou clic sur « Vitesse »). */
const speedMenuOpen = createStore(false);
/** Menus Vitesse affichés : sans barre contextuelle, Ctrl/Cmd+R ouvre l'Inspector. */
let speedMenus = 0;

const SPEED_STEPS = [0.25, 0.5, 1, 1.5, 2, 4];

/** Ctrl/Cmd+R (audit P1-3) : le menu Vitesse de la barre, sinon l'onglet de l'Inspector. */
export function openSpeedMenu(): void {
  if (speedMenus > 0) {
    speedMenuOpen.set(true);
    return;
  }
  focusInspectorSection("speed");
  if (!isPanelOpen("inspector")) showPanel("inspector");
}

/**
 * Vitesse en un clic (audit P1-3, comme CapCut) : valeurs rapides ;
 * « Réglages fins » ouvre la vitesse dans l'Inspector.
 * La suite de la timeline suit le changement de durée (comme le défaut de l'Inspector).
 */
export function SpeedMenu({ clips }: { clips: Clip[] }) {
  const { t, i18n } = useTranslation();
  const open = useStore(speedMenuOpen);
  useEffect(() => {
    speedMenus += 1;
    return () => {
      speedMenus -= 1;
    };
  }, []);
  const first = clips[0];
  const ids = clips.map((c) => c.id);
  const speed = first?.props.speed ?? { type: "constant" as const, rate: 1 };
  const previewPreset = (preset: SpeedPreset | null) =>
    previewSpeedCurve(ids, preset ? { preset } : null, true);
  return (
    <Menu open={open} onOpenChange={speedMenuOpen.set}>
      <Tooltip label={t("contextBar.speedTip")} actionId="timeline.speed">
        <MenuTrigger asChild>
          <button
            type="button"
            aria-label={t("contextBar.speedTip")}
            className="press flex h-8 max-w-56 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-sm text-fg hover:bg-hover data-[state=open]:bg-pressed @max-[40rem]:px-2"
          >
            <SkipForwardIcon size={16} className="text-fg-muted" aria-hidden />
            <span className="truncate @max-[40rem]:hidden">
              {(first && speedPill(first, i18n.language)) ?? t("contextBar.speed")}
            </span>
          </button>
        </MenuTrigger>
      </Tooltip>
      <MenuContent>
        <MenuLabel>{t("contextBar.speed")}</MenuLabel>
        {SPEED_STEPS.map((rate) => (
          <MenuItem
            key={rate}
            checked={speed.type === "constant" && (speed.rate ?? 1) === rate}
            onSelect={() => setSpeed(ids, rate, true)}
          >
            {rateLabel(rate, i18n.language)}
          </MenuItem>
        ))}
        <MenuSeparator />
        <MenuLabel>{t("speed.presets")}</MenuLabel>
        {SPEED_PRESETS.map((p) => (
          <MenuItem
            key={p.id}
            checked={first ? presetOf(first) === p.id : false}
            onSelect={() => setSpeedPreset(ids, p.id, true)}
            onHighlight={(on) => previewPreset(on ? p.id : null)}
          >
            <span className="flex items-center gap-2">
              <svg viewBox="0 0 30 16" className="h-4 w-7.5 shrink-0 text-fg-muted" aria-hidden>
                <path
                  d={speedPath(presetKeys(p.id), 30, 16, 2)}
                  className="fill-none stroke-current"
                  strokeWidth={1.25}
                />
              </svg>
              {tk(`speed.tiles.${p.id}`)}
            </span>
          </MenuItem>
        ))}
        <MenuItem
          onSelect={() => first && freezeFrame(first, secondsToFlicks(playheadStore.get().seconds))}
        >
          {t("speed.tiles.freeze")}
        </MenuItem>
        <MenuItem
          checked={!!first?.props.reversed}
          toggle
          onSelect={() => reverseClips(ids, !first?.props.reversed)}
        >
          {t("speed.reverse")}
        </MenuItem>
        <MenuSeparator />
        <MenuItem onSelect={() => runAction("timeline.speedCurve")}>
          {t("actions.timeline.speedCurve")}
        </MenuItem>
        <MenuItem onSelect={() => openInspectorAt("speed")}>{t("contextBar.speedMore")}</MenuItem>
      </MenuContent>
    </Menu>
  );
}

export function ActionButton({
  id,
  icon,
  short,
  ai,
}: {
  id: string;
  icon: Icon;
  short: string;
  ai: boolean;
}) {
  const action = getAction(id);
  if (!action) return null;
  return (
    <BarButton
      icon={icon}
      label={short}
      tooltip={actionLabel(action)}
      actionId={id}
      enabled={isEnabled(action)}
      ai={ai}
      onClick={() => action.run()}
    />
  );
}

function BarButton({
  icon: Glyph,
  label,
  tooltip,
  actionId,
  enabled,
  ai = false,
  onClick,
}: {
  icon: Icon;
  label: string;
  /** Libellé complet (infobulle), si le bouton montre un libellé court. */
  tooltip?: string;
  actionId?: string;
  enabled: boolean;
  ai?: boolean;
  onClick: () => void;
}) {
  return (
    <Tooltip label={tooltip ?? label} actionId={actionId}>
      <button
        type="button"
        aria-label={tooltip ?? label}
        disabled={!enabled}
        onClick={onClick}
        className="press flex h-8 max-w-56 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-sm text-fg hover:bg-hover disabled:pointer-events-none disabled:opacity-40 @max-[40rem]:px-2"
      >
        {ai ? (
          // Action de Bob : icône en rouge Bobine, sans dégradé ni étincelle (Scène, 2026-11-27).
          <span className="flex text-accent">
            <Glyph size={16} aria-hidden />
          </span>
        ) : (
          <Glyph size={16} className="text-fg-muted" aria-hidden />
        )}
        {/* Timeline étroite : icône seule, le libellé reste dans l'infobulle. */}
        <span className="truncate @max-[40rem]:hidden">{label}</span>
      </button>
    </Tooltip>
  );
}
