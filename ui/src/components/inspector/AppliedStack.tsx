import { useTranslation } from "react-i18next";
import type { Sequence } from "../../bindings";
import { tk } from "../../i18n";
import { formatNumber } from "../../lib/format";
import { isCamera } from "../../project/camera";
import { rateLabel } from "../../project/clipTiming";
import { run } from "../../project/dispatch";
import { ChevronDownIcon } from "../ui/icons";
import { SectionBody } from "../ui/Section";
import { AddMenu } from "./AddMenu";
import { EntryExitDetail, MotionDetail, RowTools } from "./AnimationDetail";
import type { AppliedRow, PinKind } from "./appliedRows";
import { FadeCurveFields, FadeFields } from "./FadeFields";
import { BlockTitle } from "./FrameBlock";
import type { SelectionGroups } from "./inspectorSections";
import type { PropContext, Selected } from "./PropField";
import { SpeedFields } from "./SpeedFields";

/**
 * Pile « Appliqué » (prototype Propriétés) : une ligne par chose qui modifie le clip
 * (animation, vitesse, fondus), un résumé court, et un chevron qui déplie le réglage détaillé
 * EXISTANT. « Ajouter… » en bas. Les lignes viennent de `appliedRows` (pur, testé).
 */
export function AppliedStack({
  rows,
  selected,
  groups,
  sequence,
  open,
  onToggle,
  addOpen,
  onAddOpen,
  onPin,
}: {
  rows: AppliedRow[];
  selected: Selected[];
  groups: SelectionGroups;
  sequence: Sequence;
  context: PropContext;
  open: ReadonlySet<string>;
  onToggle: (id: string) => void;
  addOpen: boolean;
  onAddOpen: (open: boolean) => void;
  onPin: (kind: PinKind) => void;
}) {
  const { t } = useTranslation();
  return (
    <section data-section="inspector.applied" className="flex flex-col pb-2">
      {/* Rien d'appliqué : pas de titre ni de « aucun », seulement « Ajouter » (Scène). */}
      {rows.length > 0 && <BlockTitle>{t("inspector.stack.title")}</BlockTitle>}
      <ul className="flex flex-col">
        {rows.map((row) => (
          <StackRow
            key={row.id}
            row={row}
            open={open.has(row.id)}
            onToggle={() => onToggle(row.id)}
            selected={selected}
            sequence={sequence}
          />
        ))}
      </ul>
      <AddMenu
        selected={selected}
        groups={groups}
        sequence={sequence}
        open={addOpen}
        onOpenChange={onAddOpen}
        onPin={onPin}
      />
    </section>
  );
}

function StackRow({
  row,
  open,
  onToggle,
  selected,
  sequence,
}: {
  row: AppliedRow;
  open: boolean;
  onToggle: () => void;
  selected: Selected[];
  sequence: Sequence;
}) {
  const { t, i18n } = useTranslation();
  // Le `scale` d'une caméra est son zoom : la ligne le dit (comme le Cadre de la caméra).
  const camera = selected.some((s) => row.clips.includes(s.clip.id) && isCamera(s.clip));
  const { title, summary } = describeRow(
    row,
    (key, values) => tk(key, values),
    i18n.language,
    camera,
  );
  const detail = rowDetail(row, { selected, sequence });
  const name = summary ? `${title} · ${summary}` : title;
  return (
    <li data-row={row.id} className="flex flex-col">
      <div className="group flex h-row items-center gap-1.5">
        <button
          type="button"
          aria-expanded={detail ? open : undefined}
          disabled={!detail}
          onClick={onToggle}
          title={name}
          className="no-press flex h-full min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span className="truncate text-sm font-medium text-fg">{title}</span>
          {summary && <span className="truncate text-2xs text-fg-muted">{summary}</span>}
        </button>
        {detail && (
          <button
            type="button"
            aria-label={open ? t("inspector.stack.collapse") : t("inspector.stack.expand")}
            aria-expanded={open}
            onClick={onToggle}
            className="flex size-7 shrink-0 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg"
          >
            <ChevronDownIcon
              size={14}
              aria-hidden
              className={`transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "" : "-rotate-90"}`}
            />
          </button>
        )}
      </div>
      {detail && (
        <SectionBody open={open}>
          <div className="pt-1 pb-4">{detail}</div>
        </SectionBody>
      )}
    </li>
  );
}

type Translate = (key: string, values?: Record<string, string | number>) => string;

/** Nom et résumé court d'une ligne (« Vitesse · 2× », « Taille · 2 points »). */
export function describeRow(
  row: AppliedRow,
  t: Translate,
  locale: string,
  camera = false,
): { title: string; summary: string } {
  const seconds = (s: number) =>
    t("inspector.stack.seconds", { value: formatNumber(s, 1, locale) });
  if (row.pending)
    return { title: t(`inspector.stack.kinds.${row.kind}`), summary: t("inspector.stack.pending") };
  switch (row.kind) {
    case "entry":
    case "exit":
      return { title: t(`inspector.stack.kinds.${row.kind}`), summary: seconds(row.seconds) };
    case "motion":
      return {
        title:
          camera && row.prop === "scale"
            ? t("inspector.camera.zoom")
            : t(`inspector.stack.props.${row.prop}`),
        summary: t("inspector.stack.points", { count: row.points }),
      };
    case "fade": {
      const parts = [
        row.fadeIn > 0 ? t("inspector.stack.fadeIn", { value: seconds(row.fadeIn) }) : "",
        row.fadeOut > 0 ? t("inspector.stack.fadeOut", { value: seconds(row.fadeOut) }) : "",
      ].filter(Boolean);
      return { title: t("inspector.stack.kinds.fade"), summary: parts.join(", ") };
    }
    case "speed":
      return { title: t("inspector.stack.kinds.speed"), summary: rateLabel(row.rate, locale) };
  }
}

/** Le réglage détaillé EXISTANT d'une ligne, ou `null` quand il n'y a rien à déplier. */
function rowDetail(row: AppliedRow, env: { selected: Selected[]; sequence: Sequence }) {
  const { selected, sequence } = env;
  const targets = selected.filter((s) => row.clips.includes(s.clip.id));
  const clips = targets.map((s) => s.clip);
  if (targets.length === 0) return null;
  switch (row.kind) {
    case "entry":
    case "exit":
      return (
        <EntryExitDetail
          clips={clips}
          side={row.kind === "entry" ? "in" : "out"}
          seconds={row.seconds}
          sequence={sequence}
        />
      );
    case "motion":
      return <MotionDetail clips={clips} prop={row.prop} />;
    case "fade":
      return (
        <>
          <FadeFields clips={clips} />
          <FadeCurveFields clips={clips} kind={row.audio ? "audio" : "video"} />
          {!row.pending && <RowToolsRemove onRemove={() => void removeFades(row.clips)} />}
        </>
      );
    case "speed":
      return <SpeedFields clips={clips} />;
  }
}

function RowToolsRemove({ onRemove }: { onRemove: () => void }) {
  const { t } = useTranslation();
  return <RowTools removeLabel={t("inspector.stack.remove")} onRemove={onRemove} />;
}

/** Retire les deux fondus des clips : une seule étape d'annulation. */
function removeFades(clips: string[]): Promise<boolean> {
  const none = { duration: 0, curve: null };
  return run(
    "history.removeFades",
    clips.map((id) => ({
      type: "SetClipFade" as const,
      clips: [id],
      fade_in: none,
      fade_out: none,
    })),
  );
}
