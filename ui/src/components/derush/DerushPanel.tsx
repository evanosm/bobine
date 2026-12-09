import { type KeyboardEvent, type PointerEvent, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type MediaAsset } from "../../bindings";
import { tk } from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { assetsVersion, thumbnail } from "../../project/mediaAssets";
import { seekTo } from "../../project/playhead";
import { playSpan } from "../../project/rangePlay";
import { openSource, sourceStore } from "../../project/source";
import { useProjectSelector } from "../../project/useProject";
import { useSelection } from "../../state/selection";
import { flicksToSeconds } from "../../time";
import { accountStore, openAccount, openSitePage, videoAllowed } from "../account/account";
import { formatCredits } from "../account/credits";
import { agentAccessOf } from "../ai/agentAccess";
import { creditsFactor } from "../ai/aiTasks";
import { formatDuration } from "../export/exportStore";
import { mediaOfProject } from "../media/mediaList";
import { baseName } from "../search/searchIndex";
import { Button } from "../ui/Button";
import {
  ChevronRightIcon,
  EyeIcon,
  FilterIcon,
  MusicIcon,
  RejectIcon,
  StarIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../ui/Menu";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import {
  applyDerush,
  cancelDerush,
  createSelection,
  derushStages,
  derushStore,
  dismissDerush,
  previewCommands,
  startDerush,
} from "./derush";
import {
  byAi,
  chooseVariantCommands,
  countStates,
  filterRushes,
  MOMENT_STATES,
  type MomentFilter,
  type MomentGroup,
  type MomentRange,
  type MomentState,
  momentKey,
  NO_MOMENT_FILTER,
  type RushMoments,
  rushMoments,
  stateCommands,
  withRangeCommands,
} from "./moments";

/** Filtres du panneau, gardés pendant la session (état d'affichage). */
const filterStore = createStore<MomentFilter>(NO_MOMENT_FILTER);

const nameOf = (asset: MediaAsset) => baseName(asset.path);

/** Médias qu'on peut dérusher : vidéo et son (une image fixe n'a pas de moments). */
function derushable(asset: MediaAsset): boolean {
  return asset.info?.kind === "video" || asset.info?.kind === "audio";
}

const span = (r: MomentRange) => flicksToSeconds(r.end) - flicksToSeconds(r.start);

/**
 * Panneau Dérush (lot D3, docs/ia/derush-et-effets-v1.md partie A) : lancer le dérush (médias,
 * intention, modèle vidéo sur accord, coût avant), suivre ses étapes, voir la proposition en
 * aperçu et l'appliquer en une transaction, puis trier les MOMENTS (les plages des médias) :
 * gardé, à voir, écarté, en un clic ou au clavier. Rien n'est supprimé : l'écarté reste là,
 * atténué. « Créer la sélection » monte les moments gardés dans une séquence.
 */
export function DerushPanel() {
  const { t } = useTranslation();
  const all = useProjectSelector(mediaOfProject);
  const state = useStore(derushStore);
  const filter = useStore(filterStore);
  const preview = state.phase === "preview";
  // En aperçu : les plages telles qu'elles seraient une fois la proposition appliquée.
  const media = useMemo(
    () => (preview ? withRangeCommands(all, previewCommands(state)) : all),
    [all, preview, state],
  );
  const rushes = useMemo(() => rushMoments(media), [media]);
  const shown = useMemo(() => filterRushes(rushes, filter, nameOf), [rushes, filter]);
  const counts = countStates(rushes);
  const total = rushes.reduce((n, r) => n + r.groups.length, 0);
  const [formOpen, setFormOpen] = useState(false);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {state.phase === "running" ? (
        <Progress />
      ) : preview ? (
        <PreviewBar />
      ) : total === 0 || formOpen ? (
        <Launch all={all} onDone={() => setFormOpen(false)} canClose={total > 0} />
      ) : (
        <div className="flex shrink-0 items-center gap-2 px-panel pt-3 pb-1">
          <Button variant="secondary" onClick={() => setFormOpen(true)}>
            {t("derush.again")}
          </Button>
        </div>
      )}
      {state.phase === "idle" && state.error && (
        <p role="alert" className="mx-panel mb-2 text-2xs text-danger">
          {state.error}
        </p>
      )}
      {total > 0 && (
        <>
          <Filters filter={filter} />
          <MomentList rushes={shown} readOnly={preview} empty={shown.length === 0} />
          {!preview && <Footer rushes={rushes} kept={counts.favorite} />}
        </>
      )}
    </div>
  );
}

// --- Lancement ---------------------------------------------------------------------------------

function Launch({
  all,
  onDone,
  canClose,
}: {
  all: readonly MediaAsset[];
  onDone: () => void;
  canClose: boolean;
}) {
  const { t } = useTranslation();
  const account = useStore(accountStore);
  const access = agentAccessOf(account);
  const selection = useSelection();
  const usable = all.filter(derushable);
  const chosen = usable.filter((m) => selection.media.includes(m.id));
  const [scope, setScope] = useState<"selection" | "all">(chosen.length > 0 ? "selection" : "all");
  const [intent, setIntent] = useState("");
  const [watch, setWatch] = useState(false);
  const allowed = videoAllowed(account);
  const ids = (scope === "selection" && chosen.length > 0 ? chosen : usable).map((m) => m.id);
  const key = ids.join("|");
  const estimate = useDerushEstimate(key, watch && allowed);

  if (usable.length === 0) {
    return <p className="px-panel pt-4 text-sm text-fg-muted">{t("derush.noMedia")}</p>;
  }
  if (access === "none") return null;
  if (access === "signIn") {
    return (
      <div className="m-panel flex items-center gap-2 rounded-md bg-surface-raised p-2">
        <p className="min-w-0 flex-1 text-2xs text-fg-muted">{t("derush.signIn")}</p>
        <Button variant="primary" onClick={openAccount}>
          {t("agentSidebar.signInAction")}
        </Button>
      </div>
    );
  }
  const launch = () => {
    onDone();
    void startDerush({ media: ids, intent, watch: watch && allowed });
  };

  return (
    <form
      className="flex shrink-0 flex-col gap-3 border-b border-border px-panel pt-3 pb-4"
      onSubmit={(e) => {
        e.preventDefault();
        launch();
      }}
    >
      <Segmented
        size="sm"
        label={t("derush.scope")}
        value={chosen.length > 0 ? scope : "all"}
        onChange={setScope}
        options={[
          {
            value: "selection",
            label: t("derush.scopeSelection", { count: chosen.length }),
            disabled: chosen.length === 0,
            reason: t("derush.scopeSelectionHint"),
          },
          { value: "all", label: t("derush.scopeAll", { count: usable.length }) },
        ]}
      />
      <input
        type="text"
        value={intent}
        onChange={(e) => setIntent(e.target.value)}
        aria-label={t("derush.intent")}
        placeholder={t("derush.intentPlaceholder")}
        className="h-field w-full rounded-md bg-field px-2.5 text-sm text-fg outline-none placeholder:text-fg-subtle focus-visible:ring-2 focus-visible:ring-accent"
      />
      {allowed ? (
        <button
          type="button"
          role="switch"
          aria-checked={watch}
          onClick={() => setWatch((v) => !v)}
          className="no-press flex h-row w-full items-center justify-between gap-2 text-left text-sm text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg"
        >
          <span className="min-w-0 truncate">{t("derush.watch")}</span>
          <Switch on={watch} />
        </button>
      ) : (
        <p className="flex flex-wrap items-center gap-x-1 text-2xs text-fg-muted">
          <span>{t("derush.watchOff")}</span>
          <Button variant="ghost" onClick={() => void openSitePage("bob_video")}>
            {t("agentSidebar.videoHintAction")}
          </Button>
        </p>
      )}
      <div className="flex items-center gap-2">
        <span className="tabular min-w-0 flex-1 truncate text-2xs text-fg-muted">
          {estimate !== null &&
            t("derush.estimate", { count: estimate, n: formatCredits(estimate) })}
        </span>
        {canClose && (
          <Button variant="ghost" onClick={onDone}>
            {t("derush.close")}
          </Button>
        )}
        <Button variant="primary" type="submit" disabled={ids.length === 0}>
          {t("derush.run")}
        </Button>
      </div>
    </form>
  );
}

/** Crédits estimés avant de lancer (Rust, sans réseau). */
function useDerushEstimate(key: string, watch: boolean): number | null {
  const [estimate, setEstimate] = useState<number | null>(null);
  useEffect(() => {
    const media = key ? key.split("|") : [];
    if (media.length === 0) {
      setEstimate(null);
      return;
    }
    let alive = true;
    void commands
      .estimateDerush(media, watch, creditsFactor())
      .then((n) => alive && setEstimate(n))
      .catch(() => alive && setEstimate(null));
    return () => {
      alive = false;
    };
  }, [key, watch]);
  return estimate;
}

function Progress() {
  const { t } = useTranslation();
  const state = useStore(derushStore);
  if (state.phase !== "running") return null;
  const stages = derushStages(state.watch, state.transcribe);
  const at = state.stage ? stages.indexOf(state.stage) : -1;
  return (
    <section
      aria-label={t("derush.running")}
      className="flex shrink-0 flex-col gap-3 border-b border-border px-panel pt-3 pb-4"
    >
      <ol className="flex flex-col gap-1.5">
        {stages.map((stage, i) => (
          <li
            key={stage}
            aria-current={i === at ? "step" : undefined}
            className={`flex items-center gap-2 text-sm transition-colors duration-(--dur-base) ease-(--ease-out) ${
              i === at ? "font-medium text-fg" : i < at ? "text-fg-muted" : "text-fg-subtle"
            }`}
          >
            <span
              aria-hidden
              className={`size-1.5 shrink-0 rounded-full ${i <= at ? "bg-accent" : "bg-field-hover"}`}
            />
            {tk(`derush.stages.${stage}`)}
          </li>
        ))}
      </ol>
      <div className="flex justify-end">
        <Button variant="secondary" disabled={state.cancelling} onClick={cancelDerush}>
          {state.cancelling ? t("derush.cancelling") : t("derush.cancel")}
        </Button>
      </div>
    </section>
  );
}

/** La proposition du dérush, en aperçu dans la liste : Appliquer ou Annuler. */
function PreviewBar() {
  const { t } = useTranslation();
  const state = useStore(derushStore);
  if (state.phase !== "preview") return null;
  const { result } = state;
  return (
    <section
      aria-label={t("derush.proposal")}
      className="float-in mx-3 mt-3 mb-2 flex shrink-0 flex-col gap-2 rounded-lg bg-overlay p-3 shadow-[var(--shadow-float)]"
    >
      <p className="text-sm leading-snug text-fg">{result.summary}</p>
      <p className="tabular text-2xs text-fg-muted">
        {t("derush.split", { kept: result.kept, maybe: result.maybe, rejected: result.rejected })}
        {result.credits != null &&
          ` · ${t("agent.credits.charged", { count: result.credits, n: formatCredits(result.credits) })}`}
      </p>
      <div className="flex items-center justify-end gap-2">
        <Button variant="secondary" onClick={dismissDerush}>
          {t("proposal.cancel")}
        </Button>
        <Button variant="primary" onClick={() => void applyDerush()}>
          {t("proposal.apply")}
        </Button>
      </div>
    </section>
  );
}

// --- Filtres -------------------------------------------------------------------------------------

function Filters({ filter }: { filter: MomentFilter }) {
  const { t } = useTranslation();
  const set = (change: Partial<MomentFilter>) => filterStore.set((f) => ({ ...f, ...change }));
  return (
    <div className="flex shrink-0 flex-col gap-2 px-panel pt-2 pb-2">
      <div className="flex items-center gap-1">
        <Segmented
          size="sm"
          label={t("derush.filters.state")}
          value={filter.state}
          onChange={(state) => set({ state })}
          options={[
            { value: "all", label: t("derush.filters.all") },
            ...MOMENT_STATES.map((s) => ({ value: s, label: tk(`derush.filters.${s}`) })),
          ]}
        />
        <Menu>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("derush.filters.origin")}
              className={`ml-auto inline-flex h-6 shrink-0 items-center gap-1 rounded-md px-2 text-2xs transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg data-[state=open]:bg-pressed data-[state=open]:text-fg ${
                filter.origin !== "all" ? "bg-secondary-hover text-fg" : "text-fg-muted"
              }`}
            >
              <FilterIcon size={12} aria-hidden />
              {filter.origin === "all"
                ? t("derush.filters.origin")
                : tk(`derush.filters.origins.${filter.origin}`)}
            </button>
          </MenuTrigger>
          <MenuContent align="end">
            {(["all", "ai", "manual"] as const).map((origin) => (
              <MenuItem
                key={origin}
                checked={filter.origin === origin}
                onSelect={() => set({ origin })}
              >
                {tk(`derush.filters.origins.${origin}`)}
              </MenuItem>
            ))}
          </MenuContent>
        </Menu>
      </div>
      <SearchField
        className="w-full"
        label={t("derush.search")}
        value={filter.query}
        onChange={(query) => set({ query })}
      />
    </div>
  );
}

// --- Liste des moments ---------------------------------------------------------------------------

function MomentList({
  rushes,
  readOnly,
  empty,
}: {
  rushes: RushMoments[];
  readOnly: boolean;
  empty: boolean;
}) {
  const { t } = useTranslation();
  const [active, setActive] = useState<string | null>(null);
  // Ordre de lecture des moments (variantes en avant seulement) : flèches haut et bas.
  const order = rushes.flatMap((r) => r.groups);
  const activeGroup = order.find((g) => g.chosen.id === active) ?? null;

  const focusMoment = (group: MomentGroup) => {
    setActive(group.chosen.id);
    document.getElementById(`moment-${group.chosen.id}`)?.focus();
    void showMoment(group.media, flicksToSeconds(group.chosen.start));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const action = momentKey(e);
    const group = activeGroup ?? order[0];
    if (!action || !group) return;
    // Les raccourcis de l'app (X, V…) ne voient pas une touche déjà traitée ici.
    e.preventDefault();
    e.stopPropagation();
    if (action === "next" || action === "previous") {
      const at = order.indexOf(group);
      const next =
        order[Math.min(order.length - 1, Math.max(0, at + (action === "next" ? 1 : -1)))];
      if (next) focusMoment(next);
    } else if (action === "play") {
      playMoment(group.media, group.chosen);
    } else if (!readOnly) {
      void run(`derush.history.${action}`, stateCommands(group, action));
    }
  };

  return (
    <div
      role="listbox"
      aria-label={t("derush.moments")}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      className="min-h-0 flex-1 overflow-y-auto px-2 pb-3"
    >
      {empty && <p className="p-4 text-center text-sm text-fg-muted">{t("derush.noResult")}</p>}
      {rushes.map((rush) => (
        // biome-ignore lint/a11y/useSemanticElements: groupe d'options d'une listbox
        <div key={rush.asset.id} role="group" aria-label={nameOf(rush.asset)} className="pt-3">
          <RushHeader rush={rush} active={active} />
          {rush.groups.map((group) => (
            <MomentRow
              key={group.key}
              asset={rush.asset}
              group={group}
              active={group.chosen.id === (active ?? order[0]?.chosen.id)}
              readOnly={readOnly}
              onSelect={() => focusMoment(group)}
            />
          ))}
        </div>
      ))}
    </div>
  );
}

/** Nom du rush et sa bande de temps : chaque moment à sa place, coloré par état. */
function RushHeader({ rush, active }: { rush: RushMoments; active: string | null }) {
  const duration = rush.asset.info ? flicksToSeconds(rush.asset.info.duration) : 0;
  const at = (seconds: number) =>
    `${(Math.min(1, seconds / Math.max(duration, 1e-6)) * 100).toFixed(3)}%`;
  return (
    <div className="flex flex-col gap-1.5 px-1.5 pb-1.5">
      <div className="flex items-baseline gap-2">
        <span
          className="min-w-0 flex-1 truncate text-2xs font-medium text-fg-muted"
          title={rush.asset.path}
        >
          {nameOf(rush.asset)}
        </span>
        <span className="tabular shrink-0 text-2xs text-fg-subtle">{formatDuration(duration)}</span>
      </div>
      <div aria-hidden className="relative h-1.5 rounded-full bg-field">
        {rush.groups.map((g) => (
          <span
            key={g.key}
            className={`absolute inset-y-0 rounded-full ${STATE_BAR[g.chosen.kind]} ${
              g.chosen.id === active ? "ring-1 ring-fg" : ""
            }`}
            style={{
              left: at(flicksToSeconds(g.chosen.start)),
              width: `calc(${at(flicksToSeconds(g.chosen.end))} - ${at(flicksToSeconds(g.chosen.start))})`,
            }}
          />
        ))}
      </div>
    </div>
  );
}

const STATE_BAR: Record<MomentState, string> = {
  favorite: "bg-ok",
  maybe: "bg-info",
  rejected: "bg-fg-subtle/40",
};

const STATE_ICON = { favorite: StarIcon, maybe: EyeIcon, rejected: RejectIcon } as const;
const STATE_ON: Record<MomentState, string> = {
  favorite: "text-ok",
  maybe: "text-info",
  rejected: "text-fg",
};

function MomentRow({
  asset,
  group,
  active,
  readOnly,
  onSelect,
}: {
  asset: MediaAsset;
  group: MomentGroup;
  active: boolean;
  readOnly: boolean;
  onSelect: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { chosen, variants } = group;
  const rejected = chosen.kind === "rejected";
  return (
    <div className={`rounded-md ${active ? "bg-surface-raised" : ""}`}>
      <div className="flex items-center gap-2 px-1.5 py-1.5">
        {/* biome-ignore lint/a11y/useKeyWithClickEvents: le clavier est géré par la liste (flèches, G, V, X, Entrée) */}
        <div
          id={`moment-${chosen.id}`}
          role="option"
          aria-selected={active}
          tabIndex={active ? 0 : -1}
          onClick={onSelect}
          onDoubleClick={() => playMoment(group.media, chosen)}
          className={`flex min-w-0 flex-1 cursor-default items-center gap-2 rounded-sm outline-offset-2 transition-opacity duration-(--dur-fast) ease-(--ease-out) ${rejected ? "opacity-50" : ""}`}
        >
          <MomentThumb asset={asset} range={chosen} />
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="line-clamp-2 text-sm leading-snug text-fg">
              {chosen.label || t("derush.noReason")}
            </span>
            <span className="tabular flex items-center gap-1.5 text-2xs text-fg-muted">
              <span>{formatTime(flicksToSeconds(chosen.start))}</span>
              <span aria-hidden>·</span>
              <span>{formatDuration(span(chosen))}</span>
              {!byAi(chosen) && <span className="text-fg-subtle">· {t("derush.manual")}</span>}
            </span>
          </div>
        </div>
        <StateButtons group={group} disabled={readOnly} />
      </div>
      {variants.length > 0 && (
        <div className="pb-1.5 pl-[5.25rem]">
          <button
            type="button"
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
            className="press -ml-1 flex h-6 items-center gap-0.5 rounded-md px-1 text-2xs text-fg-muted hover:text-fg"
          >
            <ChevronRightIcon
              size={12}
              aria-hidden
              className={`transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "rotate-90" : ""}`}
            />
            {t("derush.variants", { count: variants.length })}
          </button>
          {open && (
            <ul className="flex flex-col gap-1 pt-1">
              {variants.map((v) => (
                <li key={v.id} className="flex items-center gap-2 pr-1.5">
                  <button
                    type="button"
                    onClick={() => void showMoment(group.media, flicksToSeconds(v.start))}
                    onDoubleClick={() => playMoment(group.media, v)}
                    className="tabular flex min-w-0 flex-1 items-center gap-2 rounded-sm text-left text-2xs text-fg-muted hover:text-fg"
                  >
                    <MomentThumb asset={asset} range={v} small />
                    {formatTime(flicksToSeconds(v.start))} · {formatDuration(span(v))}
                  </button>
                  <Button
                    variant="ghost"
                    disabled={readOnly}
                    onClick={() =>
                      void run("derush.history.variant", chooseVariantCommands(group, v.id))
                    }
                  >
                    {t("derush.choose")}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}

/** Gardé, à voir, écarté : un clic (ou G, V, X dans la liste) change l'état du moment. */
function StateButtons({ group, disabled }: { group: MomentGroup; disabled: boolean }) {
  const { t } = useTranslation();
  return (
    // biome-ignore lint/a11y/useSemanticElements: groupe de boutons bascules, pas un formulaire
    <div role="group" aria-label={t("derush.state")} className="flex shrink-0 items-center">
      {MOMENT_STATES.map((state) => {
        const Icon = STATE_ICON[state];
        const on = group.chosen.kind === state;
        return (
          <Tooltip key={state} label={tk(`derush.states.${state}`)} side="top">
            <button
              type="button"
              aria-label={tk(`derush.states.${state}`)}
              aria-pressed={on}
              disabled={disabled}
              tabIndex={-1}
              onClick={() => void run(`derush.history.${state}`, stateCommands(group, state))}
              className={`inline-flex size-8 items-center justify-center rounded-md transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover disabled:pointer-events-none ${
                on ? STATE_ON[state] : "text-fg-subtle hover:text-fg-muted"
              }`}
            >
              <Icon size={15} aria-hidden />
            </button>
          </Tooltip>
        );
      })}
    </div>
  );
}

/** Vignette du moment ; au survol, elle suit la souris DANS le moment (comme le panneau Médias). */
function MomentThumb({
  asset,
  range,
  small = false,
}: {
  asset: MediaAsset;
  range: MomentRange;
  small?: boolean;
}) {
  useStore(assetsVersion);
  const ref = useRef<HTMLCanvasElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  const start = flicksToSeconds(range.start);
  const length = Math.max(0.1, span(range));
  const isVideo = asset.info?.kind === "video";
  const at = start + (hover ?? 0.5) * length;
  const image = isVideo
    ? (thumbnail(asset.id, at, Math.max(0.1, length / 12)) ?? thumbnail(asset.id, start, 1))
    : null;
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    if (!image) return;
    const scale = Math.max(canvas.width / image.width, canvas.height / image.height);
    const w = image.width * scale;
    const h = image.height * scale;
    ctx.drawImage(image, (canvas.width - w) / 2, (canvas.height - h) / 2, w, h);
  }, [image]);
  const size = small ? "h-6 w-[2.625rem]" : "h-10 w-[4.375rem]";
  if (!isVideo) {
    return (
      <span
        className={`flex ${size} shrink-0 items-center justify-center rounded-sm bg-field text-fg-muted`}
      >
        <MusicIcon size={small ? 12 : 16} aria-hidden />
      </span>
    );
  }
  const onMove = (e: PointerEvent<HTMLCanvasElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    setHover(Math.min(1, Math.max(0, (e.clientX - box.left) / Math.max(1, box.width))));
  };
  return (
    <canvas
      ref={ref}
      aria-hidden
      width={small ? 84 : 140}
      height={small ? 48 : 80}
      className={`${size} shrink-0 rounded-sm`}
      onPointerMove={small ? undefined : onMove}
      onPointerLeave={small ? undefined : () => setHover(null)}
    />
  );
}

function Footer({ rushes, kept }: { rushes: RushMoments[]; kept: number }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const keptSeconds = rushes
    .flatMap((r) => r.groups)
    .filter((g) => g.chosen.kind === "favorite")
    .reduce((s, g) => s + span(g.chosen), 0);
  return (
    <footer className="flex shrink-0 items-center gap-2 border-t border-border px-panel py-3">
      <span className="tabular min-w-0 flex-1 truncate text-2xs text-fg-muted">
        {t("derush.kept", { count: kept, duration: formatDuration(keptSeconds) })}
      </span>
      <Button
        variant="primary"
        disabled={kept === 0 || busy}
        onClick={() => {
          setBusy(true);
          void createSelection(rushes.map((r) => r.asset.id)).finally(() => setBusy(false));
        }}
      >
        {t("derush.createSelection")}
      </Button>
    </footer>
  );
}

// --- Lecture -----------------------------------------------------------------------------------

/** Montre le moment dans le moniteur source (sans relancer le média s'il y est déjà). */
function showMoment(media: string, seconds: number): Promise<void> {
  if (sourceStore.get().media === media) {
    seekTo(seconds);
    return Promise.resolve();
  }
  return openSource(media, seconds);
}

/** Lit le moment dans le moniteur source, du début à la fin. */
function playMoment(media: string, range: MomentRange): void {
  const start = flicksToSeconds(range.start);
  void showMoment(media, start).then(() => playSpan({ start, end: flicksToSeconds(range.end) }));
}

/** « 1:05 » ou « 1:02:05 » : position d'un moment dans son rush. */
function formatTime(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rest = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${rest}` : `${m}:${rest}`;
}
