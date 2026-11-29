import * as ContextMenu from "@radix-ui/react-context-menu";
import {
  Fragment,
  memo,
  type PointerEvent,
  type RefObject,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { Track } from "../../bindings";
import { tk } from "../../i18n";
import { useStoreSelector } from "../../lib/store";
import { run } from "../../project/dispatch";
import { trackEffectsOf, trackTileCommands } from "../../project/effectLayers";
import { effectDragStore } from "../../project/effects";
import { isMaskProp, propKey, propLabel } from "../../project/props";
import { useSequence } from "../../project/useProject";
import { selectionStore, selectTrack } from "../../state/selection";
import { askAgentAbout } from "../ai/askAbout";
import { agentRefAttr } from "../ai/pick/picker";
import { IconButton } from "../ui/Button";
import {
  BobIcon,
  ChatIcon,
  CheckIcon,
  ChevronRightIcon,
  EyeIcon,
  EyeOffIcon,
  HeadphonesIcon,
  LockIcon,
  LockOpenIcon,
  MoreIcon,
  TrashIcon,
  VolumeIcon,
  VolumeOffIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { Tooltip } from "../ui/Tooltip";
import { setFolderOpen } from "./folders";
import {
  LANE_HEIGHT,
  MAX_TRACK_HEIGHT,
  MIN_TRACK_HEIGHT,
  type Row,
  RULER_HEIGHT,
  TALL_TRACK_HEIGHT,
} from "./geometry";
import { laneClip, toggleLaneCurve } from "./laneCurve";
import { setTrackRole, TRACK_ROLES, TrackDuckingControls, TrackVolume } from "./TrackVolume";
import { trackCodes } from "./timelineModel";
import { timelineStore, useTimelineView } from "./viewState";

/**
 * En-têtes de pistes compacts (DOM : il y en a peu ; refonte, lot 3) : trait de la couleur du
 * type et nom, toujours visibles. Solo, muet, verrou et « … » (renommer, piste cible, hauteur,
 * supprimer) au survol ; un état actif (muet, verrouillé, solo) reste affiché. Poignée de
 * hauteur en bas de chaque piste ; plus la piste est haute, plus ses clips montrent de détail.
 */
// `memo` : le panneau se re-rend à chaque geste (zoom, sélection) ; les en-têtes, eux,
// ne changent que si les pistes changent.
export const TrackHeaders = memo(function TrackHeaders({ rows }: { rows: Row[] }) {
  const { t } = useTranslation();
  const { view, target } = useTimelineView();
  const tracks = useSequence()?.tracks;
  const codes = useMemo(() => trackCodes(tracks ?? []), [tracks]);
  return (
    <div className="relative h-full overflow-hidden border-r border-border bg-surface">
      <div className="absolute inset-x-0" style={{ top: RULER_HEIGHT - view.scrollY }}>
        {rows.map((row) => (
          <Fragment key={row.track.id}>
            <TrackHeader
              row={row}
              targeted={target === row.track.id}
              code={codes.get(row.track.id) ?? row.track.name}
            />
            {/* Lignes des propriétés animées (V5) : leur nom, aligné sur la ligne du canvas. */}
            {/* Un clic ouvre la courbe de la propriété contre la ligne (UX-4, `laneCurve.ts`). */}
            {row.lanes.map((prop) => {
              const owner = laneClip(row.track.clips, prop, selectionStore.get().clips);
              const label = propLabel(prop, owner ?? undefined);
              // Tracé d'un masque : des instants sans valeur, donc pas de courbe à ouvrir.
              const curve = !(isMaskProp(prop) && prop.mask.param === "path");
              return (
                <div
                  key={propKey(prop)}
                  className="flex items-center justify-end border-b border-bg bg-surface px-1"
                  style={{ height: LANE_HEIGHT }}
                >
                  {curve ? (
                    <Tooltip label={t("keyframes.graph.openLane", { prop: label })}>
                      <button
                        type="button"
                        className="press h-5 truncate rounded-sm px-1 text-2xs text-fg-muted hover:bg-hover hover:text-fg"
                        onClick={() => {
                          const clip = laneClip(row.track.clips, prop, selectionStore.get().clips);
                          if (clip) toggleLaneCurve(clip.id, prop);
                        }}
                      >
                        {label}
                      </button>
                    </Tooltip>
                  ) : (
                    <span className="truncate px-1 text-2xs text-fg-muted">{label}</span>
                  )}
                </div>
              );
            })}
          </Fragment>
        ))}
      </div>
      {/* La règle reste visible par-dessus les en-têtes qui défilent. */}
      <div
        className="absolute inset-x-0 top-0 border-b border-border bg-surface"
        style={{ height: RULER_HEIGHT }}
      />
    </div>
  );
});

function setTrack(
  track: Track,
  change: { muted?: boolean; solo?: boolean; locked?: boolean; name?: string },
  labelKey: string,
) {
  void run(labelKey, [
    {
      type: "SetTrackState",
      track: track.id,
      muted: change.muted ?? null,
      solo: change.solo ?? null,
      locked: change.locked ?? null,
      name: change.name ?? null,
    },
  ]);
}

function TrackHeader({ row, targeted, code }: { row: Row; targeted: boolean; code: string }) {
  const { t } = useTranslation();
  const { track } = row;
  const [editing, setEditing] = useState(false);
  // Une piste vidéo se masque (œil) ; une piste audio se coupe (haut-parleur).
  const isVideo = track.kind !== "audio";
  // Sous-titres (0.6.3) : une piste vidéo de rôle `captions`, jaune et marquée d'une bulle.
  const isCaptions = track.role === "captions";
  const kindLabel = isCaptions ? t("captions.track") : tk(`timeline.trackKind.${track.kind}`);
  const toggleTarget = () =>
    timelineStore.set((s) => ({ ...s, target: targeted ? null : track.id }));
  /**
   * Un état actif reste visible ; sinon le contrôle n'apparaît qu'au survol ou au clavier. Masqué,
   * il ne prend AUCUNE place : le nom garde la largeur de l'en-tête (« V… » tronqué avant 0.6.1).
   */
  const onHover = (active: boolean) =>
    active ? "" : "hidden! group-hover:inline-flex! group-focus-within:inline-flex!";

  const startResize = (e: PointerEvent<HTMLDivElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    const startY = e.clientY;
    const startHeight = row.height;
    const element = e.currentTarget;
    const move = (ev: globalThis.PointerEvent) => {
      const height = Math.round(
        Math.min(MAX_TRACK_HEIGHT, Math.max(MIN_TRACK_HEIGHT, startHeight + ev.clientY - startY)),
      );
      timelineStore.set((s) => ({ ...s, heights: { ...s.heights, [track.id]: height } }));
    };
    const up = () => {
      element.removeEventListener("pointermove", move);
      element.removeEventListener("pointerup", up);
      element.removeEventListener("pointercancel", up);
      element.removeEventListener("lostpointercapture", up);
    };
    element.addEventListener("pointermove", move);
    element.addEventListener("pointerup", up);
    element.addEventListener("pointercancel", up);
    element.addEventListener("lostpointercapture", up);
  };
  /** `null` : hauteur par défaut du genre de piste. */
  const setHeight = (height: number | null) =>
    timelineStore.set((s) => {
      const { [track.id]: _previous, ...others } = s.heights;
      return { ...s, heights: height == null ? others : { ...others, [track.id]: height } };
    });
  const removeTrack = () =>
    void run("history.removeTrack", [{ type: "RemoveTrack", track: track.id }]);
  // Effets de piste (0.6-F) : vidéo seulement ; l'Inspector les montre, un effet glissé du panneau
  // Effets se pose sur l'en-tête.
  const box = useRef<HTMLDivElement>(null);
  const effectCount = isVideo ? trackEffectsOf(track).length : 0;
  const effectsOpen = useStoreSelector(selectionStore, (s) => s.track === track.id);
  const dropping = useTrackEffectDrop(box, isVideo ? track : null);
  const openEffects = () => selectTrack(effectsOpen ? null : track.id);

  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger asChild>
        {/* biome-ignore lint/a11y/noStaticElementInteractions lint/a11y/useKeyWithClickEvents: viser une piste à la souris ; au clavier, « Piste cible » du menu de la piste */}
        <div
          ref={box}
          // Pastille arrondie (Scène, 0.6.1) : fond de la piste, rayon 10, posée sous le contenu.
          className={`group relative isolate flex items-start gap-0.5 pt-1 pr-2 before:absolute before:inset-x-1 before:inset-y-0.5 before:-z-10 before:rounded-row ${targeted || dropping ? "before:bg-accent-subtle" : "before:bg-timeline-lane"}`}
          // Dossiers de groupes (0.6.1) : une piste dans un dossier est décalée d'un cran par niveau.
          style={{
            height: row.height,
            paddingLeft: `calc(var(--spacing) * ${3 + 2 * Math.min(4, row.depth ?? 0)})`,
          }}
          title={dropping ? t("effects.dropOnTrack") : undefined}
          // Pointable en mode sélection de l'agent (V2) : la piste entière.
          {...agentRefAttr({ kind: "track", track: track.id })}
          // Un clic sur l'en-tête (hors boutons et champs) vise la piste, comme dans Premiere : le
          // collage et `,` y vont (hotfix 2026-11-29). Au clavier : « Piste cible » du menu.
          onClick={(e) => {
            if (e.target instanceof Element && e.target.closest("button, input, [role='menuitem']"))
              return;
            toggleTarget();
          }}
        >
          {/* Trait de la couleur du type de piste, comme ses clips ; plus épais si cible. */}
          <span
            role="img"
            aria-label={kindLabel}
            title={targeted ? `${kindLabel} · ${t("timeline.target")}` : kindLabel}
            className={`absolute inset-y-2 left-2 rounded-full ${targeted ? "w-1" : "w-0.5"}`}
            style={{ background: `var(--color-clip-${isCaptions ? "caption" : track.kind})` }}
          />
          {row.folder && (
            <button
              type="button"
              aria-expanded={row.folder === "open"}
              aria-label={
                row.folder === "open" ? t("timeline.folderClose") : t("timeline.folderOpen")
              }
              title={row.folder === "open" ? t("timeline.folderClose") : t("timeline.folderOpen")}
              onClick={() => setFolderOpen(track.id, row.folder !== "open")}
              className="-ml-1.5 flex h-6 w-4 shrink-0 items-center justify-center rounded-xs text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-surface-raised hover:text-fg"
            >
              <ChevronRightIcon
                size={12}
                aria-hidden
                className={`transition-transform duration-(--dur-fast) ease-(--ease-out) motion-reduce:transition-none ${row.folder === "open" ? "rotate-90" : ""}`}
              />
            </button>
          )}
          {editing ? (
            <input
              // biome-ignore lint/a11y/noAutofocus: le champ apparaît suite au double-clic de l'utilisateur
              autoFocus
              aria-label={t("timeline.trackName")}
              defaultValue={track.name}
              className="h-6 min-w-0 flex-1 rounded-sm border border-accent bg-bg px-1.5 text-sm text-fg outline-none"
              onBlur={(e) => {
                setEditing(false);
                const name = e.target.value.trim();
                if (name && name !== track.name) setTrack(track, { name }, "history.renameTrack");
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") e.currentTarget.blur();
                if (e.key === "Escape") setEditing(false);
              }}
            />
          ) : (
            // Nom toujours visible (audit visuel du 2026-11-19) : renommable au double-clic.
            <button
              type="button"
              className="h-6 min-w-0 flex-1 truncate rounded-sm px-1 text-left text-sm font-medium text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-surface-raised"
              onDoubleClick={() => setEditing(true)}
              title={t("timeline.renameHint")}
            >
              {isCaptions && (
                <ChatIcon size={12} aria-hidden className="mr-1.5 inline-block text-clip-caption" />
              )}
              {/* « V1 Plateau » : le code, puis le nom s'il en a un autre. */}
              {track.name === code ? (
                code
              ) : (
                <>
                  <span className="tabular mr-1.5 text-2xs font-normal text-fg-subtle">{code}</span>
                  {track.name}
                </>
              )}
            </button>
          )}
          <div className="flex shrink-0 items-center">
            {isVideo && (
              <IconButton
                size="sm"
                icon={BobIcon}
                label={
                  effectCount > 0
                    ? `${t("effects.trackEffects")} (${effectCount})`
                    : t("effects.trackEffects")
                }
                pressed={effectsOpen}
                className={onHover(effectCount > 0 || effectsOpen)}
                onClick={openEffects}
              />
            )}
            {!isVideo && (
              <IconButton
                size="sm"
                icon={HeadphonesIcon}
                label={t("timeline.solo")}
                pressed={track.solo}
                className={onHover(track.solo ?? false)}
                onClick={() => setTrack(track, { solo: !track.solo }, "history.trackState")}
              />
            )}
            {isVideo ? (
              <IconButton
                size="sm"
                icon={track.muted ? EyeOffIcon : EyeIcon}
                label={track.muted ? t("timeline.showTrack") : t("timeline.hideTrack")}
                pressed={track.muted}
                className={onHover(track.muted)}
                onClick={() => setTrack(track, { muted: !track.muted }, "history.trackState")}
              />
            ) : (
              <IconButton
                size="sm"
                icon={track.muted ? VolumeOffIcon : VolumeIcon}
                label={track.muted ? t("timeline.unmute") : t("timeline.mute")}
                pressed={track.muted}
                className={onHover(track.muted)}
                onClick={() => setTrack(track, { muted: !track.muted }, "history.trackState")}
              />
            )}
            <IconButton
              size="sm"
              icon={track.locked ? LockIcon : LockOpenIcon}
              label={track.locked ? t("timeline.unlock") : t("timeline.lock")}
              pressed={track.locked}
              className={onHover(track.locked)}
              onClick={() => setTrack(track, { locked: !track.locked }, "history.trackState")}
            />
            <Menu>
              <MenuTrigger asChild>
                <IconButton
                  size="sm"
                  icon={MoreIcon}
                  label={t("timeline.trackMore")}
                  className="hidden! group-hover:inline-flex! group-focus-within:inline-flex! data-[state=open]:inline-flex!"
                />
              </MenuTrigger>
              <MenuContent align="start">
                <MenuItem onSelect={() => setEditing(true)}>{t("timeline.rename")}</MenuItem>
                <MenuItem checked={targeted} toggle onSelect={toggleTarget}>
                  {t("timeline.target")}
                </MenuItem>
                {isVideo && (
                  <MenuItem onSelect={() => selectTrack(track.id)}>
                    {t("effects.trackEffects")}
                  </MenuItem>
                )}
                {!isVideo && (
                  <>
                    <MenuSeparator />
                    <TrackVolume track={track} />
                    {TRACK_ROLES.map((role) => (
                      <MenuItem
                        key={role}
                        checked={(track.role ?? "unset") === role}
                        onSelect={() => setTrackRole(track, role)}
                      >
                        {tk(`mixer.roles.${role}`)}
                      </MenuItem>
                    ))}
                    <MenuSeparator />
                    <TrackDuckingControls track={track} />
                  </>
                )}
                <MenuSeparator />
                <MenuItem onSelect={() => setHeight(MIN_TRACK_HEIGHT)}>
                  {t("timeline.compact")}
                </MenuItem>
                <MenuItem onSelect={() => setHeight(null)}>{t("timeline.normalHeight")}</MenuItem>
                <MenuItem onSelect={() => setHeight(TALL_TRACK_HEIGHT)}>
                  {t("timeline.tallHeight")}
                </MenuItem>
                <MenuSeparator />
                <MenuItem disabled={track.locked} onSelect={removeTrack}>
                  <RemoveTrackLabel locked={track.locked} />
                </MenuItem>
              </MenuContent>
            </Menu>
          </div>
          {/* Poignée de hauteur (souris) : zone de prise de 12 px, trait visible au survol ;
              double-clic = hauteur normale. La hauteur n'est qu'un confort d'affichage. */}
          <div
            aria-hidden
            title={t("timeline.resizeTrack")}
            className="group/resize absolute inset-x-0 -bottom-1.5 z-10 h-3 cursor-row-resize"
            onPointerDown={startResize}
            onDoubleClick={() => setHeight(null)}
          >
            <span className="absolute inset-x-2 top-1/2 h-0.5 -translate-y-1/2 rounded-full bg-accent opacity-0 transition-opacity duration-(--dur-fast) ease-(--ease-out) group-hover/resize:opacity-100" />
          </div>
        </div>
      </ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Content className="float-in z-50 min-w-44 rounded-lg glass p-1 text-sm shadow-[var(--shadow-float)]">
          <ContextMenu.Item
            className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            onSelect={() => setEditing(true)}
          >
            {t("timeline.rename")}
          </ContextMenu.Item>
          <ContextMenu.Item
            className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            onSelect={() => askAgentAbout({ kind: "track", track: track.id })}
          >
            {t("agentContext.askAgent")}
          </ContextMenu.Item>
          <ContextMenu.CheckboxItem
            className="flex h-7 items-center gap-2 rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            checked={targeted}
            onCheckedChange={toggleTarget}
          >
            <span className="flex w-4 justify-center">
              <ContextMenu.ItemIndicator>
                <CheckIcon size={14} aria-hidden />
              </ContextMenu.ItemIndicator>
            </span>
            {t("timeline.target")}
          </ContextMenu.CheckboxItem>
          {isVideo && (
            <ContextMenu.Item
              className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
              onSelect={() => selectTrack(track.id)}
            >
              {t("effects.trackEffects")}
            </ContextMenu.Item>
          )}
          {!isVideo && (
            <>
              <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
              <TrackVolume track={track} />
              {TRACK_ROLES.map((role) => (
                <ContextMenu.CheckboxItem
                  key={role}
                  className="flex h-7 items-center gap-2 rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
                  checked={(track.role ?? "unset") === role}
                  onCheckedChange={() => setTrackRole(track, role)}
                >
                  <span className="flex w-4 justify-center">
                    <ContextMenu.ItemIndicator>
                      <CheckIcon size={14} aria-hidden />
                    </ContextMenu.ItemIndicator>
                  </span>
                  {tk(`mixer.roles.${role}`)}
                </ContextMenu.CheckboxItem>
              ))}
              <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
              <TrackDuckingControls track={track} />
            </>
          )}
          <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
          <ContextMenu.Item
            className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            onSelect={() => setHeight(MIN_TRACK_HEIGHT)}
          >
            {t("timeline.compact")}
          </ContextMenu.Item>
          <ContextMenu.Item
            className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            onSelect={() => setHeight(null)}
          >
            {t("timeline.normalHeight")}
          </ContextMenu.Item>
          <ContextMenu.Item
            className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            onSelect={() => setHeight(TALL_TRACK_HEIGHT)}
          >
            {t("timeline.tallHeight")}
          </ContextMenu.Item>
          <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
          <ContextMenu.Item
            className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
            disabled={track.locked}
            onSelect={removeTrack}
          >
            <RemoveTrackLabel locked={track.locked} />
          </ContextMenu.Item>
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}

/**
 * Vignette du panneau Effets glissée sur l'en-tête d'une piste vidéo (0.6-F) : l'en-tête s'allume
 * sous le pointeur, l'effet est posé sur la piste au relâchement, puis l'Inspector montre la pile.
 * Rien sur une piste verrouillée (sa pile est figée) ni pour le zoom d'impact (des keyframes).
 */
function useTrackEffectDrop(box: RefObject<HTMLDivElement | null>, track: Track | null): boolean {
  const [over, setOver] = useState(false);
  const latest = useRef(track);
  latest.current = track;
  // biome-ignore lint/correctness/useExhaustiveDependencies: un seul abonnement, la piste courante est lue via `latest`
  useEffect(() => {
    return effectDragStore.subscribe(() => {
      const drag = effectDragStore.get();
      const current = latest.current;
      const rect = box.current?.getBoundingClientRect();
      const inside =
        !!drag &&
        !!rect &&
        drag.x >= rect.left &&
        drag.x <= rect.right &&
        drag.y >= rect.top &&
        drag.y <= rect.bottom;
      const commands = drag && current && inside ? trackTileCommands(drag.tile, current) : [];
      setOver(commands.length > 0 && !drag?.dropped);
      if (drag?.dropped && current && commands.length > 0) {
        void run("effects.history.addTrack", commands).then((ok) => {
          if (ok) selectTrack(current.id);
        });
      }
    });
  }, []);
  return over;
}

/**
 * « Supprimer la piste », même rendu dans les deux menus : icône et couleur de danger
 * (knowledge/11) ; sur une piste verrouillée, la raison de l'entrée grisée.
 */
function RemoveTrackLabel({ locked }: { locked: boolean }) {
  const { t } = useTranslation();
  return (
    <span className={`flex items-center gap-2 ${locked ? "" : "text-danger"}`}>
      <TrashIcon size={14} aria-hidden />
      {locked ? t("timeline.removeTrackLocked") : t("timeline.removeTrack")}
    </span>
  );
}
