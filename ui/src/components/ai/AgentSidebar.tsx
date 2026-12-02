import { AnimatePresence, m } from "motion/react";
import { type KeyboardEvent, memo, useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { useSlideMotion } from "../../layout/panelMotion";
import { setAgentCollapsed, useLayout } from "../../layout/store";
import { useStore } from "../../lib/store";
import { projectStore } from "../../project/useProject";
import { openSitePage } from "../account/account";
import { formatCredits } from "../account/credits";
import { renewDate } from "../account/Usage";
import { Button, IconButton } from "../ui/Button";
import {
  AttachIcon,
  BobIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ClockIcon,
  CloseIcon,
  CrosshairIcon,
  MicIcon,
  MoreIcon,
  NewChatIcon,
  StopIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { Tooltip } from "../ui/Tooltip";
import { AgentButton, AgentGlyph, agentButtonState } from "./AgentButton";
import { creditsText } from "./agent";
import { type AgentAction, type AgentView, agentViewStore, runAgentAction } from "./agentView";
import { BobQuestions } from "./BobQuestions";
import { BobText } from "./BobText";
import { type Chip, mentionCandidates } from "./context";
import type { ChatMessage, ChatStep } from "./conversation";
import { hostedNoticeSeen, markHostedNoticeSeen } from "./hostedNotice";
import { ProposalCard } from "./ProposalCard";
import { SkillPicker } from "./SkillPicker";
import { canResume, foldSteps, type StepGroup, type TranscriptOffer } from "./stepGroups";
import { runningDetail, stepVerb } from "./stepLabel";
import { tapAgent } from "./useAgentActions";

/**
 * Agent appelé à la demande (refonte du 2026-11-19, plus de colonne permanente) : une pastille
 * « Bobine » flottante en bas à droite ; un clic, `Ctrl+<` ou « Demander à Bobine » dans ⌘K
 * ouvrent la conversation en panneau flottant à droite (ressort `panel`, sortie plus courte).
 * Le fil est celui du projet : rangé dans la pastille, il garde son historique. La fenêtre
 * détachée (`AgentWindowApp`) reste possible : la pastille la ramène alors au premier plan.
 *
 * De haut en bas, la conversation (`AgentPanel`) : fil, proposition en cours (commandes
 * cochables), puis la saisie avec ses puces de contexte, le micro et le bouton de sélection.
 * Le même composant sert dans la fenêtre principale et dans la fenêtre détachée : il lit une
 * `AgentView` et envoie des `AgentAction` (exécutées dans la fenêtre principale).
 */
export function AgentDock() {
  const { agentCollapsed } = useLayout();
  const view = useStore(agentViewStore);
  const open = !view.detached && !agentCollapsed;
  const panelMotion = useSlideMotion({ x: 24, scale: 0.98 });

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    // Une proposition en attente : Échap la refuse (raccourci global), le panneau reste.
    if (e.key !== "Escape" || e.defaultPrevented || view.proposal !== null) return;
    if (document.querySelector("[role=menu], [role=dialog]")) return;
    e.preventDefault();
    setAgentCollapsed(true);
    requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-agent-pill]")?.focus());
  };

  // Build sans services de compte : pas de Bob, ni pastille ni conversation.
  if (view.access === "none") return null;
  return (
    <>
      <AnimatePresence initial={false}>
        {open && (
          <m.div
            key="agent-panel"
            onKeyDown={onKeyDown}
            {...panelMotion}
            // Il sort de la pastille, en bas à droite.
            style={{ transformOrigin: "bottom right" }}
            className="absolute top-2 right-2 bottom-2 z-40 flex w-sidebar max-w-[calc(100%-1rem)] flex-col overflow-hidden rounded-xl bg-surface shadow-[var(--shadow-float)]"
          >
            <AgentPanel view={view} act={runAgentAction} />
          </m.div>
        )}
      </AnimatePresence>
      {/* Scène : la pilule sous l'image (`BobPill`) est l'entrée ; la pastille ne sert plus qu'à
        ramener la fenêtre détachée. */}
      <AnimatePresence initial={false}>
        {!open && view.detached && <AgentPill view={view} />}
      </AnimatePresence>
    </>
  );
}

/**
 * Pastille « Bobine » : l'état de l'agent (écoute, réflexion, proposition prête) reste visible
 * quand la conversation est rangée. Ancrage `agent-button` de la découverte (V9).
 */
function AgentPill({ view }: { view: AgentView }) {
  const { t } = useTranslation();
  const label = view.detached ? t("agentSidebar.detachedHint") : t("agentSidebar.expand");
  const motion = useSlideMotion({ scale: 0.96 });
  return (
    <m.div
      key="agent-pill"
      {...motion}
      style={{ transformOrigin: "bottom right" }}
      className="absolute right-3 bottom-3 z-40 flex items-center gap-1"
    >
      {view.detached && (
        <IconButton
          icon={AttachIcon}
          label={t("agentSidebar.attach")}
          actionId="ai.detach"
          onClick={() => runAgentAction({ type: "attach" })}
        />
      )}
      <Tooltip label={label} actionId="ai.agent">
        <button
          type="button"
          data-agent-pill
          data-state={buttonStateOf(view)}
          aria-label={label}
          onClick={tapAgent}
          className="ticket agent-pill press flex items-center gap-2"
        >
          {view.running && <span className="ticket-shine" aria-hidden />}
          <AgentGlyph state={buttonStateOf(view)} size="sm" />
          {t("agentSidebar.pill")}
        </button>
      </Tooltip>
    </m.div>
  );
}

export function buttonStateOf(view: AgentView) {
  return agentButtonState({
    listening: view.voice.status === "listening",
    running: view.running || view.voice.status === "transcribing",
    proposalReady: view.proposal !== null,
  });
}

/** Donne le focus au champ de l'agent (`Ctrl+<`, bouton agent). */
export function focusAgentInput(): boolean {
  const input = document.querySelector<HTMLTextAreaElement>("[data-agent-input]");
  input?.focus();
  return input !== null;
}

/**
 * Une ligne d'étapes de Bob (« lit la transcription (5) »), jamais le nom de l'outil ni ses
 * arguments. Un échec se dit en rouge d'alerte ; un média pas encore transcrit reste neutre.
 */
function StepLine({ group }: { group: StepGroup }) {
  const { t } = useTranslation();
  const verb = stepVerb(group.tool);
  const label =
    group.count > 1 ? t("agentSidebar.stepCount", { step: verb, count: group.count }) : verb;
  const Icon = group.state === "waiting" ? ClockIcon : CheckIcon;
  return (
    <p
      className={`flex items-center gap-1.5 text-2xs ${group.state === "failed" ? "text-danger" : "text-fg-muted"}`}
    >
      <Icon size={11} aria-hidden className="shrink-0" />
      <span className="min-w-0 truncate">
        {label}
        {group.state === "waiting" && ` · ${t("agentSidebar.stepWaiting")}`}
      </span>
    </p>
  );
}

/**
 * Les étapes d'une réponse : regroupées par outil, repliées au-delà de trois lignes en un
 * résumé qu'on déplie au clic (`stepGroups.ts`).
 */
function StepList({ steps }: { steps: ChatStep[] }) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const { summary, lines } = foldSteps(steps, expanded);
  return (
    <>
      {summary !== null && (
        <button
          type="button"
          aria-expanded={expanded}
          onClick={() => setExpanded((v) => !v)}
          className="press -ml-0.5 flex w-fit items-center gap-1 rounded-sm text-2xs text-fg-muted hover:text-fg"
        >
          <ChevronRightIcon
            size={11}
            aria-hidden
            data-open={expanded}
            className="shrink-0 transition-transform duration-(--dur-fast) ease-(--ease-out) data-[open=true]:rotate-90"
          />
          {t("agentSidebar.stepsSummary", { count: summary })}
        </button>
      )}
      {lines.map((group, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: les lignes ne font que s'ajouter
        <StepLine key={i} group={group} />
      ))}
    </>
  );
}

/**
 * L'étape en cours, tout de suite (« Bob analyse interview.mp4… »), puis « · 40 % » si
 * l'avancement est connu, sinon le temps écoulé après 3 s.
 */
function RunningLine({ step }: { step: NonNullable<AgentView["currentStep"]> }) {
  const [now, setNow] = useState(() => Date.now());
  // Texte seulement, sans mouvement : une mise à jour par seconde suffit.
  useEffect(() => {
    if (step.progress !== null) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [step.progress]);
  const detail = runningDetail(step.progress, now - step.startedAt);
  return (
    <p className="flex items-center gap-2 text-2xs text-fg-muted">
      <span className="agent-thinking w-6" aria-hidden />
      <span className="tabular min-w-0 truncate">
        {step.label}
        {detail && ` · ${detail}`}
      </span>
    </p>
  );
}

/** Mémoïsé : la vue de l'agent se reconstruit souvent, un message déjà reçu ne change pas. */
const Message = memo(function Message({
  message,
  onRetry,
  onBuy,
  onUndo,
  current,
  offers,
  onTranscribe,
  onResume,
  videoHint,
  asked,
  onAnswer,
}: {
  message: ChatMessage;
  /** La demande à laquelle ce message répond (complétée par une réponse aux questions de Bob). */
  asked?: string | undefined;
  /** Réponse aux questions de Bob : seulement sur le dernier message, Bob libre. */
  onAnswer?: ((text: string) => void) | undefined;
  /** Étape en cours (dernier message seulement, pendant que Bob travaille). */
  current?: AgentView["currentStep"] | undefined;
  /** Médias pas encore transcrits que Bob aurait voulu lire. */
  offers?: TranscriptOffer[] | undefined;
  onTranscribe: (media: string) => void;
  /** Accord vidéo pas donné : Bob serait meilleur avec, rappelé une fois sous ce message. */
  videoHint?: boolean | undefined;
  /** « Reprendre ma demande » : tout est transcrit, dernier message, Bob libre. */
  onResume?: (() => void) | undefined;
  /** « Annuler » sous la dernière proposition appliquée (même geste que Ctrl+Z). */
  onUndo?: (() => void) | undefined;
  /** Plus de crédits : une action, en acheter. */
  onBuy: () => void;
  /** « Réessayer » sous la dernière erreur, quand l'agent est libre. */
  onRetry?: ((prompt: string) => void) | undefined;
}) {
  const { t } = useTranslation();
  if (message.role === "user") {
    return (
      <div className="float-in ml-6 flex flex-col items-end gap-1">
        {message.chips.length > 0 && (
          <div className="flex flex-wrap justify-end gap-1">
            {message.chips.map((label) => (
              <span
                key={label}
                className="max-w-56 truncate rounded-sm bg-surface-raised px-1.5 text-2xs text-fg-muted"
              >
                {label}
              </span>
            ))}
          </div>
        )}
        <p className="selectable rounded-md bg-surface-raised px-2.5 py-1.5 text-sm whitespace-pre-wrap text-fg">
          {message.text}
        </p>
        {message.skills && message.skills.length > 0 && (
          <p className="max-w-full truncate text-2xs text-fg-subtle">
            {t("agentSidebar.skills.used", {
              count: message.skills.length,
              names: message.skills.join(", "),
            })}
          </p>
        )}
      </div>
    );
  }
  return (
    <div className="float-in mr-4 flex flex-col gap-1">
      <StepList steps={message.steps} />
      {message.streaming && current && <RunningLine step={current} />}
      {message.streaming && !message.text && !current && (
        <p className="flex items-center gap-2.5 text-sm text-fg-subtle">
          <span className="agent-thinking" aria-hidden />
          {t("agentCursor.thinking")}
        </p>
      )}
      {message.text &&
        (message.error ? (
          <p className="selectable text-sm whitespace-pre-wrap text-danger">{message.text}</p>
        ) : (
          <BobText text={message.text} className="text-fg" />
        ))}
      {message.detail && (
        <details className="text-2xs text-fg-subtle">
          <summary className="cursor-default">{t("agentSidebar.errorDetail")}</summary>
          <p className="selectable mt-1 break-words">{message.detail}</p>
        </details>
      )}
      {message.questions && message.questions.length > 0 && asked !== undefined && (
        <BobQuestions
          questions={message.questions}
          prompt={asked}
          disabled={!onAnswer}
          onSend={(text) => onAnswer?.(text)}
        />
      )}
      {message.exhausted && (
        <div>
          <Button variant="secondary" onClick={onBuy}>
            {t("account.credits.buy")}
          </Button>
        </div>
      )}
      {message.retry && onRetry && (
        <div>
          <Button variant="secondary" onClick={() => onRetry(message.retry ?? "")}>
            {t("agentSidebar.retry")}
          </Button>
        </div>
      )}
      {offers?.some((o) => o.state !== "done") && (
        <div className="flex flex-wrap gap-1.5">
          {offers
            .filter((o) => o.state !== "done")
            .map((o) => (
              <Button
                key={o.media}
                variant="secondary"
                disabled={o.state === "running"}
                onClick={() => onTranscribe(o.media)}
              >
                <span className="max-w-56 truncate">
                  {o.state === "running"
                    ? t("agentSidebar.transcribing", { name: o.name })
                    : t("agentSidebar.transcribe", { name: o.name })}
                </span>
              </Button>
            ))}
        </div>
      )}
      {videoHint && (
        <p className="flex flex-wrap items-center gap-x-1 text-2xs text-fg-muted">
          <span>{t("agentSidebar.videoHint")}</span>
          <Button variant="ghost" onClick={() => void openSitePage("bob_video")}>
            {t("agentSidebar.videoHintAction")}
          </Button>
        </p>
      )}
      {onResume && (
        <div>
          <Button variant="secondary" onClick={onResume}>
            {t("agentSidebar.resume")}
          </Button>
        </div>
      )}
      {message.proposal && (
        <p className="flex items-center gap-1 text-2xs text-fg-muted">
          <BobIcon size={11} aria-hidden />
          <span className="truncate">{message.proposal.label}</span>
          <span>· {t(`agentSidebar.proposalStatus.${message.proposal.status}`)}</span>
          {onUndo && message.proposal.status === "applied" && (
            <Button variant="ghost" onClick={onUndo}>
              {t("proposal.undo")}
            </Button>
          )}
        </p>
      )}
      {message.credits != null && (
        <p className="tabular text-2xs text-fg-subtle">{creditsText(message.credits)}</p>
      )}
    </div>
  );
});

function ChipView({
  chip,
  suggested,
  act,
}: {
  chip: Chip;
  suggested: boolean;
  act: (a: AgentAction) => void;
}) {
  const { t } = useTranslation();
  return (
    <span
      className={`flex max-w-full items-center gap-1 rounded-sm px-1.5 py-0.5 text-2xs ${
        suggested
          ? "border border-dashed border-border-strong text-fg-muted"
          : "bg-accent-subtle text-fg"
      }`}
      onPointerEnter={() => act({ type: "hoverChip", key: chip.key })}
      onPointerLeave={() => act({ type: "hoverChip", key: null })}
    >
      <span className="truncate">{chip.label}</span>
      <button
        type="button"
        aria-label={t("agentSidebar.removeChip", { chip: chip.label })}
        className="text-fg-subtle hover:text-fg"
        onClick={() =>
          act(suggested ? { type: "dismissSelection" } : { type: "removeChip", key: chip.key })
        }
      >
        <CloseIcon size={12} aria-hidden />
      </button>
    </span>
  );
}

/**
 * La ligne de solde sous le champ : demande qui ne tiendrait pas, solde vide (et quand il
 * revient), ou solde bas. Une ligne, une action (acheter des crédits) à côté.
 */
function creditsLine(view: AgentView, language: string): string {
  const left = view.credits ?? 0;
  if (view.credits === 0) {
    const date = renewDate(view.resetsAt, language);
    return date ? tk("agentSidebar.creditsOutOn", { date }) : tk("agentSidebar.creditsOut");
  }
  if (view.blocked && view.estimate !== null) {
    return tk("agentSidebar.creditsTooFew", {
      estimate: formatCredits(view.estimate),
      count: left,
      n: formatCredits(left),
    });
  }
  return tk("agentSidebar.creditsLow", { count: left, n: formatCredits(left) });
}

/** La mention `@` en cours de saisie (texte après le dernier `@` du mot courant), ou `null`. */
export function mentionQuery(textBeforeCaret: string): string | null {
  const match = /(?:^|\s)@([^\s@]*)$/.exec(textBeforeCaret);
  return match ? (match[1] ?? "") : null;
}

export function AgentPanel({
  view,
  act,
  detached = false,
}: {
  view: AgentView;
  act: (a: AgentAction) => void;
  detached?: boolean;
}) {
  const { t, i18n } = useTranslation();
  // Pas de compte dans ce build : rien ne part. Pas connecté : la demande est gardée, la connexion s'ouvre.
  // À zéro, ou quand l'estimation dépasse le solde : seul Bob s'arrête, une action pour repartir.
  const outOfCredits = view.access === "credits" && view.credits === 0;
  const canAsk = view.access !== "none" && !outOfCredits;
  const canSend = canAsk && !view.blocked;
  const signedOut = view.access === "signIn";
  const noticeSeen = useStore(hostedNoticeSeen);
  const buy = useCallback(() => act({ type: "buyCredits" }), [act]);
  const showButtons = detached || !view.barShown;
  const [text, setText] = useState(view.input);
  const [mention, setMention] = useState<string | null>(null);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const threadRef = useRef<HTMLDivElement>(null);

  // La dictée (ou l'autre fenêtre) remplit le champ : on reprend sa valeur.
  useEffect(() => setText(view.input), [view.input]);
  // Le fil suit le dernier message, seulement si l'utilisateur était déjà en bas : remonter
  // relire une réponse n'est pas interrompu, une pastille signale la suite.
  const count = view.conversation.messages.length;
  const last = view.conversation.messages.at(-1);
  // L'étape en cours (une ligne de plus) fait aussi défiler.
  const lastSize =
    (last ? last.text.length + (last.role === "agent" ? last.steps.length : 0) : 0) +
    (view.currentStep ? 1 : 0);
  const atBottom = useRef(true);
  // Défilement doux en cours : ses événements de scroll ne veulent pas dire « l'utilisateur remonte ».
  const autoScrolling = useRef(false);
  const [unread, setUnread] = useState(false);
  const toBottom = (smooth: boolean) => {
    const thread = threadRef.current;
    if (!thread) return;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    autoScrolling.current = smooth && !reduced;
    thread.scrollTo({
      top: thread.scrollHeight,
      behavior: autoScrolling.current ? "smooth" : "auto",
    });
    atBottom.current = true;
    setUnread(false);
  };
  const lastCount = useRef(count);
  // biome-ignore lint/correctness/useExhaustiveDependencies: on défile quand le fil grandit
  useEffect(() => {
    const newMessage = count !== lastCount.current;
    lastCount.current = count;
    if (atBottom.current) toBottom(newMessage);
    else setUnread(true);
  }, [count, lastSize]);
  const onThreadScroll = () => {
    const thread = threadRef.current;
    if (!thread) return;
    const near = thread.scrollHeight - thread.scrollTop - thread.clientHeight < 40;
    if (autoScrolling.current) {
      if (near) autoScrolling.current = false;
      return;
    }
    atBottom.current = near;
    if (near) setUnread(false);
  };
  const undoLast = useCallback(() => act({ type: "undo" }), [act]);
  const retry = useCallback((prompt: string) => act({ type: "send", text: prompt }), [act]);
  const transcribeMedia = useCallback((media: string) => act({ type: "transcribe", media }), [act]);

  const [mentionIndex, setMentionIndex] = useState(0);
  const change = (value: string) => {
    setText(value);
    if (!detached) act({ type: "input", text: value });
    const caret = inputRef.current?.selectionStart ?? value.length;
    setMention(detached ? null : mentionQuery(value.slice(0, caret)));
    setMentionIndex(0);
  };
  const send = (value = text) => {
    // Agent absent de ce build : rien ne part, la note du bas explique.
    if (!value.trim() || view.running || !canSend) return;
    act({ type: "send", text: value });
    markHostedNoticeSeen();
    if (!signedOut) setText("");
    setSuggestions([]);
  };
  const candidates = mention === null ? [] : mentionCandidates(mention, projectStore.get().project);
  const activeMention = Math.min(mentionIndex, Math.max(0, candidates.length - 1));
  const mentionListId = useId();
  const pickMention = (chip: Chip) => {
    act({ type: "addChip", chip });
    // Retire « @texte » du champ : la puce le remplace.
    const caret = inputRef.current?.selectionStart ?? text.length;
    const before = text.slice(0, caret).replace(/@([^\s@]*)$/, "");
    change(before + text.slice(caret));
    setMention(null);
    inputRef.current?.focus();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (mention !== null && candidates.length > 0) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const step = e.key === "ArrowDown" ? 1 : -1;
        setMentionIndex((i) => (i + step + candidates.length) % candidates.length);
        return;
      }
      const chosen = candidates[activeMention];
      if (chosen && (e.key === "Enter" || e.key === "Tab")) {
        e.preventDefault();
        pickMention(chosen);
        return;
      }
    }
    if (e.key === "Escape") {
      if (view.voice.status !== "idle") {
        e.preventDefault();
        act({ type: "voiceCancel" });
      } else if (mention !== null) {
        // Échap a fermé la liste des mentions : pas aussi le panneau flottant.
        e.preventDefault();
        setMention(null);
      }
      return;
    }
    // Entrée envoie, Maj+Entrée va à la ligne (comme une messagerie).
    // ⌘↵ est le raccourci d'Appliquer (registre) : il ne doit pas envoyer le message.
    if (e.key === "Enter" && !e.shiftKey && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      send();
    }
  };
  const allChips = [...view.chips];
  const hasContext = allChips.length > 0 || view.selection !== null;
  const quick = (key: "explain" | "edit" | "animate") => {
    const prompt = t(`agentSidebar.quick.${key}Text`);
    if (key === "explain") {
      send(prompt);
      return;
    }
    change(prompt);
    setSuggestions(
      key === "animate"
        ? [
            t("agentSidebar.animate.fadeIn"),
            t("agentSidebar.animate.zoom"),
            t("agentSidebar.animate.slide"),
            t("agentSidebar.animate.cascade"),
          ]
        : [],
    );
    inputRef.current?.focus();
  };
  const listening = view.voice.status === "listening";

  return (
    <aside aria-label={t("agentSidebar.title")} className="flex h-full w-full flex-col bg-surface">
      <header className="ticket ticket-scope agent-head flex shrink-0 items-center gap-1">
        {/* Le reflet traverse la bande seulement pendant que l'agent travaille. */}
        {view.running && <span className="ticket-shine" aria-hidden />}
        <AgentButton
          state={buttonStateOf(view)}
          label={t("agentSidebar.focus")}
          onClick={() => inputRef.current?.focus()}
          // Conversation ouverte, la pastille est cachée : la découverte s'ancre ici.
        />
        <div className="ml-1.5 flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="ticket-edge flex items-center gap-1.5 truncate">
            {view.running && <span className="live-dot shrink-0" aria-hidden />}
            <span className="tabular truncate">
              {view.running
                ? t("agentCursor.thinking")
                : view.access === "credits" && view.credits !== null
                  ? t("agentSidebar.creditsLeft", {
                      count: view.credits,
                      n: formatCredits(view.credits),
                    })
                  : t("app.name")}
            </span>
          </span>
          <h2 className="truncate text-md leading-tight font-semibold">
            {t("agentSidebar.title")}
          </h2>
        </div>
        <IconButton
          icon={NewChatIcon}
          label={t("actions.ai.newConversation")}
          actionId="ai.newConversation"
          disabled={view.conversation.messages.length === 0 || view.running}
          onClick={() => act({ type: "newConversation" })}
        />
        <Menu>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("agentSidebar.more")}
              title={t("agentSidebar.more")}
              className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-fg-muted hover:bg-surface-raised hover:text-fg"
            >
              <MoreIcon size={16} aria-hidden />
            </button>
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem onSelect={() => act({ type: detached ? "attach" : "detach" })}>
              {detached ? t("agentSidebar.attach") : t("actions.ai.detach")}
            </MenuItem>
            <MenuItem onSelect={() => act({ type: "settings" })}>
              {t("actions.ai.settings")}
            </MenuItem>
            {view.history.length > 0 && (
              <>
                <MenuSeparator />
                <MenuLabel>{t("agentSidebar.history")}</MenuLabel>
                {view.history.map((c) => (
                  <MenuItem key={c.id} onSelect={() => act({ type: "openConversation", id: c.id })}>
                    <span className="max-w-64 truncate">{c.title}</span>
                  </MenuItem>
                ))}
              </>
            )}
          </MenuContent>
        </Menu>
        {!detached && (
          <IconButton
            icon={CloseIcon}
            label={t("agentSidebar.collapse")}
            actionId="ai.toggleSidebar"
            onClick={() => act({ type: "collapse" })}
          />
        )}
      </header>

      <div className="relative flex min-h-0 flex-1 flex-col">
        <div
          ref={threadRef}
          role="log"
          aria-live="polite"
          aria-label={t("agentSidebar.thread")}
          onScroll={onThreadScroll}
          className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4"
        >
          {view.conversation.messages.length === 0 ? (
            <>
              <div className="flex flex-col gap-1.5 pt-1">
                <h3 className="text-xl font-semibold tracking-tight text-fg">
                  {t("agentSidebar.greeting")}
                </h3>
              </div>
              {canAsk && (
                <span className="edge-label mt-2">
                  {signedOut ? t("agentSidebar.examplesSignIn") : t("agentSidebar.examplesTitle")}
                </span>
              )}
              <ol className="-mt-1 flex flex-col">
                {(canAsk ? (["silences", "cut", "question"] as const) : []).map((key, i) => (
                  <li key={key} className="border-t border-border first:border-t-0">
                    <button
                      type="button"
                      disabled={view.running}
                      onClick={() => {
                        change(t(`agentSidebar.examples.${key}`));
                        inputRef.current?.focus();
                      }}
                      className="press group -mx-2 flex w-[calc(100%+1rem)] items-center gap-3 rounded-md px-2 py-2.5 text-left text-sm text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover disabled:opacity-40"
                    >
                      <span className="edge-label tabular group-hover:text-accent">
                        {String(i + 1).padStart(2, "0")}
                      </span>
                      <span className="flex-1">{t(`agentSidebar.examples.${key}`)}</span>
                      <ChevronRightIcon
                        size={14}
                        className="text-fg-subtle transition-transform duration-(--dur-fast) ease-(--ease-out) group-hover:translate-x-0.5 group-hover:text-fg-muted"
                        aria-hidden
                      />
                    </button>
                  </li>
                ))}
              </ol>
            </>
          ) : (
            view.conversation.messages.map((m, i, all) => {
              const offers = view.transcripts[m.id];
              const asked = all[i - 1];
              const resume =
                offers &&
                asked?.role === "user" &&
                canAsk &&
                !signedOut &&
                canResume(offers, m === last, view.running)
                  ? () => retry(asked.text)
                  : undefined;
              return (
                <Message
                  key={m.id}
                  message={m}
                  onRetry={m === last && !view.running && !signedOut && canAsk ? retry : undefined}
                  onBuy={buy}
                  onUndo={view.undoable === m.id ? undoLast : undefined}
                  current={m === last ? view.currentStep : undefined}
                  offers={offers}
                  onTranscribe={transcribeMedia}
                  onResume={resume}
                  videoHint={view.videoHint === m.id}
                  asked={asked?.role === "user" ? asked.text : undefined}
                  onAnswer={m === last && !view.running && !signedOut && canAsk ? retry : undefined}
                />
              );
            })
          )}
          {view.mcpClient && (
            <p className="text-2xs text-fg-subtle">
              {t("aiSettings.mcpConnected", { client: view.mcpClient })}
            </p>
          )}
        </div>
        {unread && (
          <button
            type="button"
            onClick={() => toBottom(true)}
            className="float-in press absolute bottom-3 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-full bg-overlay px-3 py-1 text-2xs text-fg shadow-[var(--shadow-float)]"
          >
            {t("agentSidebar.newMessage")}
            <ChevronDownIcon size={12} aria-hidden />
          </button>
        )}
      </div>

      {view.proposal && (
        <ProposalCard
          proposal={view.proposal}
          cursorStep={view.cursorStep}
          replaying={view.replaying}
          showButtons={showButtons}
          act={act}
        />
      )}

      <div className="relative flex shrink-0 flex-col gap-2 border-t border-border p-3">
        {view.access === "none" && (
          <p className="rounded-md bg-surface-raised p-2 text-2xs text-fg-muted">
            {t("agentSidebar.unavailable")}
          </p>
        )}
        {view.access === "signIn" && (
          <div className="flex items-center gap-2 rounded-md bg-surface-raised p-2">
            <p className="min-w-0 flex-1 text-2xs text-fg-muted">{t("agentSidebar.signIn")}</p>
            <Button variant="primary" onClick={() => act({ type: "signIn" })}>
              {t("agentSidebar.signInAction")}
            </Button>
          </div>
        )}
        {view.access === "credits" &&
          view.credits !== null &&
          (view.stage !== null || view.blocked) && (
            <div className="flex items-center gap-2 rounded-md bg-surface-raised p-2">
              <Tooltip label={t("account.credits.unit")} side="top">
                <p role="status" className="tabular min-w-0 flex-1 text-2xs text-fg-muted">
                  {creditsLine(view, i18n.language)}
                </p>
              </Tooltip>
              <Button variant="secondary" onClick={buy}>
                {t("account.credits.buy")}
              </Button>
            </div>
          )}
        {hasContext && (
          <div className="flex items-center gap-1">
            {(["explain", "edit", "animate"] as const).map((key) => (
              <button
                key={key}
                type="button"
                disabled={view.running}
                onClick={() => quick(key)}
                className="press rounded-sm px-1.5 py-0.5 text-2xs text-fg-muted hover:bg-surface-raised hover:text-fg disabled:opacity-40"
              >
                {t(`agentSidebar.quick.${key}`)}
              </button>
            ))}
          </div>
        )}
        {suggestions.length > 0 && (
          <div className="flex flex-wrap gap-1">
            {suggestions.map((s) => (
              <button
                key={s}
                type="button"
                onClick={() => change(`${text.trim()} ${s}`.trim())}
                className="press rounded-sm border border-border-strong px-1.5 py-0.5 text-2xs text-fg-muted hover:text-fg"
              >
                {s}
              </button>
            ))}
          </div>
        )}
        {hasContext && (
          <div className="flex flex-wrap gap-1">
            {view.selection && <ChipView chip={view.selection} suggested act={act} />}
            {allChips.map((chip) => (
              <ChipView key={chip.key} chip={chip} suggested={false} act={act} />
            ))}
          </div>
        )}
        {candidates.length > 0 && (
          <div
            id={mentionListId}
            role="listbox"
            aria-label={t("agentSidebar.mentions")}
            className="float-in absolute right-3 bottom-full left-3 mb-1 max-h-56 overflow-y-auto rounded-lg glass p-1 shadow-[var(--shadow-float)]"
          >
            {candidates.map((chip, i) => (
              // Le champ garde le focus (combobox) : ↑ ↓ choisissent, Entrée ou Tab valident.
              // biome-ignore lint/a11y/useKeyWithClickEvents: le clavier passe par le champ
              <div
                key={chip.key}
                id={`${mentionListId}-${i}`}
                role="option"
                aria-selected={i === activeMention}
                tabIndex={-1}
                ref={
                  i === activeMention ? (el) => el?.scrollIntoView({ block: "nearest" }) : undefined
                }
                onPointerDown={(e) => e.preventDefault()}
                onClick={() => pickMention(chip)}
                className={`w-full cursor-default truncate rounded-md px-2 py-1 text-left text-sm text-fg hover:bg-pressed ${
                  i === activeMention ? "bg-pressed" : ""
                }`}
              >
                {chip.label}
              </div>
            ))}
          </div>
        )}
        {canAsk && !signedOut && !noticeSeen && (
          <div className="flex flex-col gap-1.5 rounded-md bg-hover p-2.5 text-2xs text-fg-muted">
            <p>{t("agentSidebar.privacyNotice")}</p>
            <div className="flex items-center justify-between gap-2">
              <button
                type="button"
                className="underline-offset-2 hover:text-fg hover:underline"
                onClick={() => void openSitePage("privacy")}
              >
                {t("agentSidebar.privacyLink")}
              </button>
              <Button onClick={markHostedNoticeSeen}>{t("agentSidebar.privacyOk")}</Button>
            </div>
          </div>
        )}
        <div className="field flex flex-col gap-1 p-1">
          <textarea
            ref={inputRef}
            data-agent-input
            data-agent-anchor
            aria-label={t("palette.aiPlaceholder")}
            role="combobox"
            aria-autocomplete="list"
            aria-expanded={candidates.length > 0}
            aria-controls={candidates.length > 0 ? mentionListId : undefined}
            aria-activedescendant={
              candidates.length > 0 ? `${mentionListId}-${activeMention}` : undefined
            }
            placeholder={
              listening
                ? t("voice.listening")
                : view.voice.status === "transcribing"
                  ? t("voice.transcribing")
                  : t("agentSidebar.placeholder")
            }
            readOnly={view.running}
            rows={3}
            value={text}
            onChange={(e) => change(e.target.value)}
            onKeyDown={onKeyDown}
            className="min-h-16 w-full resize-none bg-transparent px-2.5 pt-2 text-sm text-fg outline-none placeholder:text-fg-subtle"
          />
          <div className="flex items-center gap-1">
            <IconButton
              icon={listening ? StopIcon : MicIcon}
              label={listening ? t("voice.stop") : t("voice.start")}
              pressed={listening}
              disabled={view.voice.status === "transcribing" || view.running}
              onClick={() =>
                act(listening ? { type: "voiceStop" } : { type: "voiceStart", handsFree: true })
              }
            />
            <IconButton
              icon={CrosshairIcon}
              label={t("actions.ai.pick")}
              actionId="ai.pick"
              pressed={view.picking}
              onClick={() => act({ type: "picker" })}
            />
            <SkillPicker skills={view.skills} act={act} disabled={view.running} />
            {/* Le solde est sur la bande du haut ; l'aide du clavier, sur « Envoyer » (la place va
                au sélecteur de skills). Une demande lourde montre son coût estimé avant l'envoi. */}
            <span className="tabular min-w-0 flex-1 truncate text-right text-2xs text-fg-subtle">
              {listening
                ? t("voice.micOpen")
                : view.estimate !== null && !view.running && canSend
                  ? t("agentSidebar.estimate", { n: formatCredits(view.estimate) })
                  : null}
            </span>
            {view.running ? (
              <Button variant="ghost" onClick={() => act({ type: "cancel" })}>
                {t("dialogs.cancel")}
              </Button>
            ) : (
              <Tooltip label={t("agentSidebar.hint")}>
                {/* Un bouton désactivé ne reçoit pas le survol : l'enveloppe le reçoit. */}
                <span className="inline-flex">
                  <Button
                    variant={text.trim() && canSend ? "primary" : "secondary"}
                    icon={BobIcon}
                    disabled={!text.trim() || !canSend}
                    onClick={() => send()}
                  >
                    {t("agentSidebar.send")}
                  </Button>
                </span>
              </Tooltip>
            )}
          </div>
        </div>
      </div>
    </aside>
  );
}
