import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { newId, useStore } from "../../lib/store";
import {
  type CaptionLine,
  captionLines,
  mergeCommand,
  nextLine,
  setTextCommand,
  shiftCommand,
  splitCommand,
  wordsBefore,
} from "../../project/captions";
import { run } from "../../project/dispatch";
import { seekTo } from "../../project/playhead";
import { useSequence } from "../../project/useProject";
import { selectClips, selectionStore } from "../../state/selection";
import { IconButton } from "../ui/Button";
import { LinkIcon, ScissorsIcon } from "../ui/icons";

/**
 * Les lignes des sous-titres, éditables (0.6.3) : corriger un mot modifie le sous-titre (les temps
 * des mots restent), scinder au curseur du champ, fusionner avec la suivante, décaler toute la
 * piste en images. Chaque édition est UNE transaction.
 */
export function CaptionLines() {
  const { t } = useTranslation();
  const sequence = useSequence();
  const lines = captionLines(sequence);
  const selected = useStore(selectionStore).clips;
  const track = lines[0]?.track;
  if (!sequence || !track) {
    return <p className="p-4 text-center text-sm text-fg-muted">{t("captions.empty")}</p>;
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 px-2 py-1.5">
        <div className="flex items-center gap-2 text-2xs text-fg-muted">
          {t("captions.shift")}
          <ShiftField
            label={t("captions.shift")}
            onShift={(frames) =>
              void run("history.shiftCaptions", [shiftCommand(track, frames, sequence)])
            }
          />
        </div>
      </div>
      <ol aria-label={t("captions.lines")} className="min-h-0 flex-1 overflow-y-auto p-1">
        {lines.map((line) => (
          <CaptionRow
            key={line.clip.id}
            line={line}
            next={nextLine(lines, line)}
            active={selected.includes(line.clip.id)}
          />
        ))}
      </ol>
    </div>
  );
}

/** Décalage en images : on tape, Entrée l'applique puis le champ revient à 0. */
export function ShiftField({
  label,
  onShift,
}: {
  label: string;
  onShift: (frames: number) => void;
}) {
  const [value, setValue] = useState("0");
  const apply = () => {
    const frames = Math.round(Number(value));
    setValue("0");
    if (Number.isFinite(frames) && frames !== 0) onShift(frames);
  };
  return (
    <input
      type="number"
      aria-label={label}
      inputMode="numeric"
      step={1}
      value={value}
      className="field h-7 w-16 px-1.5 text-right text-sm tabular text-fg"
      onChange={(e) => setValue(e.target.value)}
      onBlur={apply}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") setValue("0");
      }}
    />
  );
}

function CaptionRow({
  line,
  next,
  active,
}: {
  line: CaptionLine;
  next: CaptionLine | null;
  active: boolean;
}) {
  const { t } = useTranslation();
  const field = useRef<HTMLTextAreaElement>(null);
  // Texte en cours de frappe ; le texte du projet reprend la main dès qu'il change ailleurs.
  const [draft, setDraft] = useState<{ source: string; text: string } | null>(null);
  const text = draft && draft.source === line.text ? draft.text : line.text;
  const commit = () => {
    if (draft && draft.source === line.text && draft.text.trim() && draft.text !== line.text) {
      void run("history.editCaption", [setTextCommand(line, draft.text)]);
    }
    setDraft(null);
  };
  const time = formatClock(line.start);
  return (
    <li
      className={`group flex items-start gap-2 rounded-sm px-2 py-1.5 ${active ? "bg-accent-subtle" : "hover:bg-surface-raised"}`}
    >
      <button
        type="button"
        className="tabular mt-1 shrink-0 text-2xs text-fg-muted hover:text-fg"
        aria-label={t("captions.line", { time })}
        onClick={() => {
          selectClips([line.clip.id]);
          seekTo(line.start);
        }}
      >
        {time}
      </button>
      <textarea
        ref={field}
        rows={Math.min(2, text.split("\n").length)}
        aria-label={t("captions.line", { time })}
        value={text}
        spellCheck
        className="min-w-0 flex-1 resize-none bg-transparent text-sm leading-snug text-fg outline-none focus-visible:ring-1 focus-visible:ring-accent rounded-xs"
        onFocus={() => selectClips([line.clip.id])}
        onChange={(e) => setDraft({ source: line.text, text: e.target.value })}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setDraft(null);
            e.currentTarget.blur();
          } else if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            e.currentTarget.blur();
          }
        }}
      />
      <div className="flex shrink-0 opacity-0 transition-opacity duration-(--dur-fast) ease-(--ease-out) focus-within:opacity-100 group-hover:opacity-100">
        <IconButton
          size="sm"
          icon={ScissorsIcon}
          label={t("captions.splitHere")}
          disabled={line.words.length < 2}
          // Le clic ne vole pas le curseur du champ : on le lit avant le blur.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            const caret = field.current?.selectionStart ?? 0;
            // Une frappe en cours est d'abord enregistrée (les mots doivent suivre le texte).
            const before = wordsBefore(text, caret);
            const list = [];
            if (text !== line.text && text.trim()) list.push(setTextCommand(line, text));
            if (before > 0 && before < line.words.length) {
              list.push(splitCommand(line, before, newId()));
            }
            setDraft(null);
            void run("history.splitCaption", list);
          }}
        />
        <IconButton
          size="sm"
          icon={LinkIcon}
          label={t("captions.merge")}
          disabled={!next}
          onClick={() => {
            if (next) void run("history.mergeCaptions", [mergeCommand(line, next)]);
          }}
        />
      </div>
    </li>
  );
}

/** « 1:05 » : minutes et secondes, assez pour se repérer. */
function formatClock(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}
