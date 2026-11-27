import * as ContextMenu from "@radix-ui/react-context-menu";
import {
  Fragment,
  memo,
  type PointerEvent,
  type RefObject,
  useEffect,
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
import { propKey, propLabel } from "../../project/props";
import { selectionStore, selectTrack } from "../../state/selection";
import { askAgentAbout } from "../ai/askAbout";
import { agentRefAttr } from "../ai/pick/picker";
import { IconButton } from "../ui/Button";
import {
  BobIcon,
  CheckIcon,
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
import {
  LANE_HEIGHT,
  MAX_TRACK_HEIGHT,
  MIN_TRACK_HEIGHT,
  type Row,
  RULER_HEIGHT,
  TALL_TRACK_HEIGHT,
} from "./geometry";
import { setTrackRole, TRACK_ROLES, TrackDuckingControls, TrackVolume } from "./TrackVolume";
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
  const { view, target } = useTimelineView();
  return (
    <div className="relative h-full overflow-hidden border-r border-border bg-surface">
      <div className="absolute inset-x-0" style={{ top: RULER_HEIGHT - view.scrollY }}>
        {rows.map((row) => (
          <Fragment key={row.track.id}>
            <TrackHeader row={row} targeted={target === row.track.id} />
            {/* Lignes des propriétés animées (V5) : leur nom, aligné sur la ligne du canvas. */}
            {row.lanes.map((prop) => (
              <div
                key={propKey(prop)}
                className="flex items-center justify-end border-b border-bg bg-surface px-2 text-2xs text-fg-muted"
                style={{ height: LANE_HEIGHT }}
              >
                {propLabel(prop)}
              </div>
            ))}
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

function TrackHeader({ row, targeted }: { row: Row; targeted: boolean }) {
  const { t } = useTranslation();
  const { track } = row;
  const [editing, setEditing] = useState(false);
  // Une piste vidéo se masque (œil) ; une piste audio se coupe (haut-parleur).
  const isVideo = track.kind !== "audio";
  const kindLabel = tk(`timeline.trackKind.${track.kind}`);
  const toggleTarget = () =>
    timelineStore.set((s) => ({ ...s, target: targeted ? null : track.id }));
  /** Un état actif reste visible ; sinon le contrôle n'apparaît qu'au survol (en-tête compact). */
  const onHover = (active: boolean) =>
    active ? "" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100";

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
        <div
          ref={box}
          className={`group relative flex items-start gap-0.5 border-b border-bg pt-0.5 pr-1 pl-3 ${targeted || dropping ? "bg-accent-subtle" : ""}`}
          style={{ height: row.height }}
          title={dropping ? t("effects.dropOnTrack") : undefined}
          // Pointable en mode sélection de l'agent (V2) : la piste entière.
          {...agentRefAttr({ kind: "track", track: track.id })}
        >
          {/* Trait de la couleur du type de piste, comme ses clips ; plus épais si cible. */}
          <span
            role="img"
            aria-label={kindLabel}
            title={targeted ? `${kindLabel} · ${t("timeline.target")}` : kindLabel}
            className={`absolute inset-y-1 left-1 rounded-full ${targeted ? "w-1" : "w-0.5"}`}
            style={{ background: `var(--color-clip-${track.kind})` }}
          />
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
              className="h-6 min-w-0 flex-1 truncate rounded-sm px-1 text-left text-sm text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-surface-raised hover:text-fg"
              onDoubleClick={() => setEditing(true)}
              title={t("timeline.renameHint")}
            >
              {track.name}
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
                  className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100"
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
        <ContextMenu.Content className="float-in z-50 min-w-44 rounded-lg bg-overlay/95 p-1 text-sm shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150">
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
