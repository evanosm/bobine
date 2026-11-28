import { useTranslation } from "react-i18next";
import type { Rational } from "../../bindings";
import { tk } from "../../i18n";
import { seekTo, usePlayhead } from "../../project/playhead";
import { useSource } from "../../project/source";
import { useSequence } from "../../project/useProject";
import { selectMarker } from "../../state/selection";
import { flicksToSeconds, formatTimecode } from "../../time";
import { ActionItem } from "../ui/ActionItem";
import { IconButton } from "../ui/Button";
import {
  BladeIcon,
  CursorIcon,
  type Icon,
  MagnetIcon,
  MoreIcon,
  RollIcon,
  SlideIcon,
  SlipIcon,
  ZoomInIcon,
  ZoomOutIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger, SubMenu } from "../ui/Menu";
import { Tooltip } from "../ui/Tooltip";
import { ContextBar } from "./ContextBar";
import { ModeSwitch } from "./TimelineModeControls";
import { setTool, type Tool, timelineStore, useTimelineView, zoomAtPlayhead } from "./viewState";

type ToolEntry = {
  tool: Tool;
  icon: Icon;
  labelKey: string;
  actionId: string;
  /** Ce que fait l'outil, dans l'infobulle (ses noms de métier ne parlent pas aux novices). */
  helpKey?: string;
};

/** Outils toujours visibles : sélection et lame. */
export const MAIN_TOOLS: ToolEntry[] = [
  {
    tool: "select",
    icon: CursorIcon,
    labelKey: "timeline.toolSelect",
    actionId: "timeline.toolSelect",
  },
  {
    tool: "blade",
    icon: BladeIcon,
    labelKey: "timeline.toolBlade",
    actionId: "timeline.toolBlade",
  },
];

/** Outils de montage fin, rangés sous un seul bouton (leurs raccourcis restent actifs). */
export const TRIM_TOOLS: ToolEntry[] = [
  {
    tool: "roll",
    icon: RollIcon,
    labelKey: "timeline.toolRoll",
    actionId: "timeline.toolRoll",
    helpKey: "timeline.toolRollHelp",
  },
  {
    tool: "slip",
    icon: SlipIcon,
    labelKey: "timeline.toolSlip",
    actionId: "timeline.toolSlip",
    helpKey: "timeline.toolSlipHelp",
  },
  {
    tool: "slide",
    icon: SlideIcon,
    labelKey: "timeline.toolSlide",
    actionId: "timeline.toolSlide",
    helpKey: "timeline.toolSlideHelp",
  },
];

/** Actions de la timeline rangées dans « … » (registre : libellé et raccourci communs). */
export const TOOLBAR_MORE = [
  "timeline.zoomFit",
  "timeline.addMarker",
  "timeline.markIn",
  "timeline.markOut",
  "timeline.clearInOut",
] as const;

/**
 * Barre de la timeline réduite (refonte, lot 3, puis ambiance aérée du 2026-11-24) : timecode,
 * sélection et lame, magnétisme, barre contextuelle, zoom. Le reste (outils de montage fin,
 * ligne d'opacité, ajuster, points d'entrée et de sortie, marqueurs) est dans « … ». Un outil
 * de montage fin choisi reste visible (pressé) tant qu'il est actif : un clic revient à la
 * sélection.
 */
export function TimelineToolbar({ fps }: { fps: Rational }) {
  const { t } = useTranslation();
  const { tool, snapping, showOpacity } = useTimelineView();
  const trim = TRIM_TOOLS.find((entry) => entry.tool === tool);
  return (
    <div className="flex h-12 shrink-0 items-center gap-1 px-3 pt-1">
      <PlayheadTimecode fps={fps} />
      <div role="toolbar" aria-label={t("timeline.tools")} className="flex items-center gap-0.5">
        {MAIN_TOOLS.map((entry) => (
          <IconButton
            key={entry.tool}
            icon={entry.icon}
            label={tk(entry.labelKey)}
            actionId={entry.actionId}
            pressed={tool === entry.tool}
            onClick={() => setTool(entry.tool)}
          />
        ))}
        {trim && (
          <IconButton
            icon={trim.icon}
            label={tk(trim.labelKey)}
            actionId={trim.actionId}
            pressed
            onClick={() => setTool("select")}
          />
        )}
        <IconButton
          icon={MagnetIcon}
          label={t("timeline.snapping")}
          actionId="timeline.snapping"
          pressed={snapping}
          onClick={() => timelineStore.set((s) => ({ ...s, snapping: !s.snapping }))}
        />
      </div>
      {/* Conteneur de requête : la barre passe en icônes seules quand la place manque. */}
      <div className="@container flex min-w-0 flex-1 justify-start px-2">
        <ContextBar />
      </div>
      <IconButton
        icon={ZoomOutIcon}
        label={t("timeline.zoomOut")}
        actionId="timeline.zoomOut"
        onClick={() => zoomAtPlayhead(1 / 1.5)}
      />
      <IconButton
        icon={ZoomInIcon}
        label={t("timeline.zoomIn")}
        actionId="timeline.zoomIn"
        onClick={() => zoomAtPlayhead(1.5)}
      />
      <Menu>
        <MenuTrigger asChild>
          <IconButton icon={MoreIcon} label={t("timeline.more")} />
        </MenuTrigger>
        <MenuContent>
          {TOOLBAR_MORE.map((id) => (
            <ActionItem key={id} id={id} />
          ))}
          <MarkersMenu fps={fps} />
          <MenuSeparator />
          <SubMenu label={t("timeline.trimTools")}>
            {TRIM_TOOLS.map((entry) => (
              <MenuItem
                key={entry.tool}
                checked={tool === entry.tool}
                onSelect={() => setTool(entry.tool)}
              >
                {entry.helpKey ? (
                  <Tooltip label={tk(entry.helpKey)} side="right">
                    <span>{tk(entry.labelKey)}</span>
                  </Tooltip>
                ) : (
                  tk(entry.labelKey)
                )}
              </MenuItem>
            ))}
          </SubMenu>
          <MenuItem
            checked={showOpacity}
            toggle
            onSelect={() => timelineStore.set((s) => ({ ...s, showOpacity: !s.showOpacity }))}
          >
            {t("timeline.showOpacity")}
          </MenuItem>
        </MenuContent>
      </Menu>
      <div className="ml-2">
        <ModeSwitch />
      </div>
    </div>
  );
}

/**
 * Liste des marqueurs (audit P2-5) : un clic y amène la tête de lecture et sélectionne le
 * marqueur ; Maj+M et Ctrl/Cmd+Maj+M passent de l'un à l'autre.
 */
function MarkersMenu({ fps }: { fps: Rational }) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const markers = [...(sequence?.markers ?? [])].sort((a, b) => a.time - b.time);
  return (
    <SubMenu label={t("timeline.markers", { count: markers.length })}>
      {markers.length === 0 && (
        <MenuItem disabled onSelect={() => undefined}>
          {t("timeline.noMarkers")}
        </MenuItem>
      )}
      {markers.map((marker, index) => (
        <MenuItem
          key={marker.id}
          shortcut={formatTimecode(flicksToSeconds(marker.time), fps)}
          onSelect={() => {
            seekTo(flicksToSeconds(marker.time));
            selectMarker(marker.id);
          }}
        >
          {marker.label || t("timeline.markerNumber", { n: index + 1 })}
        </MenuItem>
      ))}
      <MenuSeparator />
      <ActionItem id="timeline.previousMarker" />
      <ActionItem id="timeline.nextMarker" />
    </SubMenu>
  );
}

/** Timecode de la tête de lecture : seul ce petit composant se re-rend pendant la lecture. */
export function PlayheadTimecode({ fps }: { fps: Rational }) {
  const head = usePlayhead();
  const source = useSource();
  return (
    <span className="tabular w-28 shrink-0 text-md font-medium text-fg">
      {formatTimecode(source.media ? source.sequenceSeconds : head.seconds, fps)}
    </span>
  );
}
