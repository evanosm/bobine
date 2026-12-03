import {
  type AgentAsk_Deserialize as AgentAsk,
  type AgentProgress,
  type AgentQuestion,
  type ChatTurn,
  commands,
  events,
} from "../../bindings";
import i18n, { tk } from "../../i18n";
import { warnConfigNotSaved } from "../../lib/ipc";
import { createStore, newId } from "../../lib/store";
import { track } from "../../lib/track";
import { projectStore } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { loadAccount, loadUsage, usageStore } from "../account/account";
import {
  agentDraft,
  agentStore,
  aiSettingsOpen,
  creditsText,
  isFailure,
  readLabel,
  replayCommands,
} from "./agent";
import { agentAccess } from "./agentAccess";
import { applyAgentProposal } from "./bobDone";
import {
  chipsStore,
  clearChips,
  dismissedSelection,
  referencesToSend,
  selectionChip,
} from "./context";
import { cursorRead, cursorThinking, hideCursor } from "./cursor";
import {
  clearEstimate,
  DEFAULT_FACTOR_MILLI,
  estimateAsk,
  estimateStore,
  recordDemand,
} from "./estimate";
import { transcribeForBob } from "./models";
import { currentSkills } from "./skills";

/**
 * Conversation suivie avec l'agent (V2, knowledge/12 « Sidebar agent ») : un fil par projet,
 * gardé dans un journal local (`conversations/<projet>.json`, dossier de données de l'app).
 * Une relance (« et baisse aussi la voix ») envoie les échanges précédents et la proposition en
 * cours : la nouvelle proposition la remplace. « Nouvelle conversation » repart d'un contexte
 * vide. Texte et étapes arrivent au fil de l'eau (événement `AgentProgressEvent`).
 */
export type ChatStep = {
  tool: string;
  input: string;
  result: string;
  ok: boolean;
  /** Rien trouvé faute de transcript : état neutre, pas une erreur (absent des anciennes conversations). */
  waiting?: boolean | undefined;
};

/** Outil en cours d'exécution (`step_started`), effacé par l'étape suivante ou la fin. */
export type RunningStep = {
  tool: string;
  input: string;
  /** `Date.now()` au démarrage (même horloge dans la fenêtre détachée). */
  startedAt: number;
  /** Avancement de 0 à 1, quand l'hôte le connaît. */
  progress?: number | undefined;
};

export type ProposalStatus = "pending" | "applied" | "cancelled" | "replaced";

export type ChatMessage =
  | {
      id: string;
      role: "user";
      text: string;
      chips: string[];
      /** Noms des skills envoyés avec la demande (absent dans les conversations plus anciennes). */
      skills?: string[] | undefined;
    }
  | {
      id: string;
      role: "agent";
      text: string;
      steps: ChatStep[];
      /** L'agent travaille encore sur cette réponse. */
      streaming: boolean;
      error: boolean;
      /** Détail technique d'une erreur, replié sous le message. */
      detail?: string | undefined;
      /** Demande à renvoyer par « Réessayer » (erreur réseau ou du fournisseur). */
      retry?: string | undefined;
      /** Plus de crédits (402 du proxy) : le message propose d'en acheter ; seul Bob s'arrête. */
      exhausted?: boolean | undefined;
      proposal: { label: string; count: number; status: ProposalStatus } | null;
      /** Crédits décomptés par le serveur pour cette demande (absent des anciennes conversations). */
      credits?: number | null | undefined;
      /** Étape en cours pendant que Bob travaille. */
      running?: RunningStep | undefined;
      /** Médias (ids) qu'un outil n'a pas pu lire faute de transcript : boutons « Transcrire ». */
      needsTranscript?: string[] | undefined;
      /** Questions à choix de Bob (`ask_user`) : réponses en boutons sous le message. */
      questions?: AgentQuestion[] | undefined;
      /** Ce que Bob propose de faire ensuite (bouton qui le lui demande). */
      suggestion?: string | undefined;
    };

type AgentMessage = Extract<ChatMessage, { role: "agent" }>;

/**
 * Applique un événement de l'agent au message en cours. Fonction pure : `step_started` pose
 * l'étape en cours, `step_progress` son avancement, `step`, `text` et `retry` l'effacent.
 */
export function withProgress(m: AgentMessage, progress: AgentProgress, now: number): AgentMessage {
  switch (progress.type) {
    case "text":
      return {
        ...m,
        text: m.text ? `${m.text}\n${progress.text}` : progress.text,
        running: undefined,
      };
    case "step_started":
      return {
        ...m,
        running: { tool: progress.tool, input: progress.input, startedAt: now },
      };
    case "step_progress":
      if (!m.running || progress.fraction === null) return m;
      return { ...m, running: { ...m.running, progress: progress.fraction } };
    case "step": {
      const step: ChatStep = {
        tool: progress.tool,
        input: progress.input,
        result: progress.result,
        ok: progress.ok,
        ...(progress.waiting ? { waiting: true } : {}),
      };
      return { ...m, steps: [...m.steps, step], running: undefined };
    }
    case "retry":
      return { ...m, running: undefined };
  }
}

export type Conversation = { id: string; createdAt: number; messages: ChatMessage[] };

export type ConversationsState = {
  /** Fichier du projet (vide : projet jamais enregistré). */
  project: string;
  /** Du plus ancien au plus récent ; la dernière est la conversation courante. */
  list: Conversation[];
};

const FILE_VERSION = 1;
/** Conversations gardées par projet. */
const MAX_CONVERSATIONS = 30;
/** Échanges précédents renvoyés au modèle (taille du contexte bornée). */
const MAX_HISTORY = 8;

function emptyConversation(): Conversation {
  return { id: newId(), createdAt: Date.now(), messages: [] };
}

export const conversationsStore = createStore<ConversationsState>({
  project: "",
  list: [emptyConversation()],
});

/** Texte en cours de saisie dans le champ de l'agent (la dictée y écrit aussi). */
export const inputStore = createStore("");

/** Demande à relancer quand les médias que Bob voulait lire seront transcrits (lancés seuls). */
export const autoResume = createStore<{ message: string; prompt: string } | null>(null);

export function currentConversation(state = conversationsStore.get()): Conversation {
  return state.list.at(-1) ?? emptyConversation();
}

function updateCurrent(change: (c: Conversation) => Conversation): void {
  conversationsStore.set((s) => {
    const current = currentConversation(s);
    return { ...s, list: [...s.list.slice(0, -1), change(current)] };
  });
}

function updateMessage(id: string, change: (m: ChatMessage) => ChatMessage): void {
  conversationsStore.set((s) => ({
    ...s,
    list: s.list.map((c) => ({
      ...c,
      messages: c.messages.map((m) => (m.id === id ? change(m) : m)),
    })),
  }));
}

/** Titre d'une conversation : sa première demande. */
export function conversationTitle(c: Conversation): string {
  const first = c.messages.find((m) => m.role === "user");
  return first?.text.slice(0, 60) || tk("agentSidebar.emptyConversation");
}

/** Ce qu'est devenue une proposition, en texte pour le modèle (historique). */
const STATUS_TEXT: Record<ProposalStatus, string> = {
  pending: "still in preview, not applied",
  applied: "applied",
  cancelled: "undone by the user",
  replaced: "replaced by a later proposal",
};

/** Échanges terminés de la conversation, en texte simple pour le modèle. Fonction pure. */
export function historyOf(messages: ChatMessage[], max = MAX_HISTORY): ChatTurn[] {
  const turns: ChatTurn[] = [];
  for (let i = 0; i < messages.length; i++) {
    const user = messages[i];
    const agent = messages[i + 1];
    if (user?.role !== "user" || agent?.role !== "agent" || agent.streaming) continue;
    const proposal = agent.proposal
      ? ` [Proposed transaction "${agent.proposal.label}" (${agent.proposal.count} commands): ${STATUS_TEXT[agent.proposal.status]}]`
      : "";
    turns.push({ user: user.text, assistant: `${agent.text}${proposal}`.trim() || "(no answer)" });
  }
  return turns.slice(-max);
}

// --- Journal local ----------------------------------------------------------------------------

let saveTimer: ReturnType<typeof setTimeout> | undefined;

function scheduleSave(): void {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    const { project, list } = conversationsStore.get();
    // Les messages encore en cours ne sont pas écrits à moitié : on attend la fin.
    const kept = list.filter((c) => c.messages.length > 0).slice(-MAX_CONVERSATIONS);
    const content = JSON.stringify({ version: FILE_VERSION, conversations: kept });
    void commands.saveConversations(project, content).catch(warnConfigNotSaved);
  }, 500);
}

/** Lit un fichier de conversations ; abîmé ou inconnu : aucune conversation. */
export function parseConversations(text: string | null): Conversation[] {
  if (!text) return [];
  try {
    const raw = JSON.parse(text) as { version?: number; conversations?: Conversation[] };
    if (raw.version !== FILE_VERSION || !Array.isArray(raw.conversations)) return [];
    return raw.conversations.filter((c) => typeof c.id === "string" && Array.isArray(c.messages));
  } catch {
    return [];
  }
}

async function loadFor(project: string): Promise<void> {
  const text = await commands.loadConversations(project).catch(() => null);
  const saved = parseConversations(text);
  // L'historique reprend, mais on repart d'une conversation vide (contexte propre).
  conversationsStore.set({ project, list: [...saved, emptyConversation()] });
}

export function newConversation(): void {
  if (currentConversation().messages.length === 0) return;
  conversationsStore.set((s) => ({ ...s, list: [...s.list, emptyConversation()] }));
  scheduleSave();
}

/** Reprend une conversation de l'historique (elle redevient la courante). */
export function openConversation(id: string): void {
  conversationsStore.set((s) => {
    const found = s.list.find((c) => c.id === id);
    if (!found) return s;
    const others = s.list.filter((c) => c.id !== id && c.messages.length > 0);
    return { ...s, list: [...others, found] };
  });
}

// --- Envoi ------------------------------------------------------------------------------------

/** Message de l'agent en cours (les étapes en streaming s'y ajoutent). */
let streamingId: string | null = null;

function onProgress(progress: AgentProgress): void {
  const id = streamingId;
  if (!id) return;
  const now = Date.now();
  updateMessage(id, (m) => (m.role === "agent" ? withProgress(m, progress, now) : m));
  // Le curseur désigne ce que l'outil regarde dès qu'il démarre.
  if (progress.type === "step_started" && progress.targets.length > 0)
    cursorRead(progress.targets, readLabel(progress.tool));
}

/** La demande telle qu'elle partirait maintenant (puces, sélection, conversation, skills). */
function askFor(text: string): AgentAsk {
  const project = projectStore.get().project;
  const selection = selectionChip(selectionStore.get(), project);
  const shownSelection = selection && dismissedSelection.get() !== selection.key ? selection : null;
  return {
    prompt: text,
    language: i18n.language,
    references: referencesToSend(chipsStore.get(), shownSelection),
    history: historyOf(currentConversation().messages),
    pending: null,
    skills: currentSkills().map((s) => s.id),
  };
}

/** Réestime la demande en cours de saisie (Rust, sans réseau), au plus tard 400 ms après la frappe. */
let estimateTimer: ReturnType<typeof setTimeout> | undefined;
function scheduleEstimate(): void {
  clearTimeout(estimateTimer);
  estimateTimer = setTimeout(() => {
    const text = inputStore.get().trim();
    if (!text || agentStore.get().running || agentAccess() !== "credits") {
      clearEstimate();
      return;
    }
    const usage = usageStore.get();
    const factor = usage.state === "ready" ? usage.usage.credits?.factor_milli : undefined;
    void estimateAsk(askFor(text), factor ?? DEFAULT_FACTOR_MILLI);
  }, 400);
}

/**
 * Envoie une demande à l'agent avec les puces de contexte et la conversation. Renvoie `true`
 * si elle est partie (la palette peut se fermer).
 */
export async function sendToAgent(prompt: string): Promise<boolean> {
  const text = prompt.trim();
  if (!text || agentStore.get().running) return false;
  const project = projectStore.get().project;
  const selection = selectionChip(selectionStore.get(), project);
  const shownSelection = selection && dismissedSelection.get() !== selection.key ? selection : null;
  const chips = chipsStore.get();
  const references = referencesToSend(chips, shownSelection);
  const history = historyOf(currentConversation().messages);
  const skills = currentSkills();

  const userMessage: ChatMessage = {
    id: newId(),
    role: "user",
    text,
    chips: [...chips, ...(shownSelection ? [shownSelection] : [])].map((c) => c.label),
    skills: skills.map((s) => s.name),
  };
  const agentId = newId();
  const agentMessage: ChatMessage = {
    id: agentId,
    role: "agent",
    text: "",
    steps: [],
    streaming: true,
    error: false,
    proposal: null,
    credits: null,
  };
  updateCurrent((c) => ({ ...c, messages: [...c.messages, userMessage, agentMessage] }));
  clearChips();
  inputStore.set("");
  // Estimation faite avant l'envoi : comparée ensuite au coût réel pour recaler les suivantes.
  const estimated = estimateStore.get().raw;
  streamingId = agentId;
  agentStore.set({ running: true, prompt: text, cancelled: false });
  cursorThinking();

  try {
    const outcome = await commands.askAgent({
      prompt: text,
      language: i18n.language,
      references,
      history,
      pending: null,
      skills: skills.map((s) => s.id),
    });
    if (agentStore.get().cancelled) {
      finish(agentId, tk("agent.errors.cancelled"), true);
      return true;
    }
    // Bob a besoin des mots : l'app transcrit elle-même puis relance la demande (`agentView`).
    if (outcome.needs_transcript.length > 0) {
      autoResume.set({ message: agentId, prompt: text });
      for (const media of outcome.needs_transcript) void transcribeForBob(media);
    }
    const cost = creditsText(outcome.credits);
    recordDemand(estimated, outcome.credits ?? null);
    const proposal = outcome.proposal;
    updateMessage(agentId, (m) =>
      m.role === "agent"
        ? {
            ...m,
            text:
              outcome.message ||
              (proposal || outcome.questions.length > 0 ? "" : tk("agent.noProposal")),
            streaming: false,
            credits: outcome.credits ?? null,
            ...(outcome.needs_transcript.length > 0
              ? { needsTranscript: outcome.needs_transcript }
              : {}),
            ...(outcome.questions.length > 0 ? { questions: outcome.questions } : {}),
            ...(outcome.suggestion ? { suggestion: outcome.suggestion } : {}),
            proposal: proposal
              ? {
                  label: proposal.transaction.label || text,
                  count: proposal.transaction.commands.length,
                  status: "pending",
                }
              : null,
          }
        : m,
    );
    if (proposal) {
      // Appliquée d'office (2026-12-01), comme une transaction MCP : « Annuler » la défait.
      const list = proposal.transaction.commands;
      const applied = await applyAgentProposal({
        messageId: agentId,
        label: proposal.transaction.label || text,
        list,
        diff: proposal.diff,
        cost,
        onStatus: (status) => setProposalStatus(agentId, status),
        reformulate: () => agentDraft.set({ open: true, text }),
      });
      if (applied) replayCommands(list);
      else {
        setProposalStatus(agentId, "cancelled");
        hideCursor();
      }
    } else {
      hideCursor();
    }
    return true;
  } catch (error) {
    hideCursor();
    if (agentStore.get().cancelled || (isFailure(error) && error.code === "cancelled")) {
      finish(agentId, tk("agent.errors.cancelled"), true);
      return true;
    }
    const failure = describeFailure(error);
    if (failure.exhausted) {
      track("quota_reached", { source: "agent" });
      track("paywall_shown", { source: "agent" });
      void loadUsage();
    }
    // Session oubliée par Rust (refusée au renouvellement) : la sidebar repasse sur « Se connecter ».
    if (isFailure(error) && error.code === "sign_in_required") void loadAccount();
    updateMessage(agentId, (m) =>
      m.role === "agent"
        ? {
            ...m,
            text: failure.text,
            detail: failure.detail,
            retry: failure.retryable ? text : undefined,
            exhausted: failure.exhausted || undefined,
            streaming: false,
            error: true,
          }
        : m,
    );
    // La demande revient dans le champ, avec ses puces, pour la corriger ou la renvoyer.
    if (!inputStore.get().trim()) inputStore.set(text);
    if (chipsStore.get().length === 0) chipsStore.set(chips);
    if (isFailure(error) && (error.code === "missing_key" || error.code === "missing_model"))
      aiSettingsOpen.set(true);
    return false;
  } finally {
    // Succès, erreur ou arrêt : plus d'étape en cours.
    updateMessage(agentId, (m) =>
      m.role === "agent" && m.running ? { ...m, running: undefined } : m,
    );
    streamingId = null;
    agentStore.set((s) => ({ ...s, running: false }));
    scheduleSave();
  }
}

/**
 * Message lisible d'un échec de l'agent : une phrase simple, le détail technique à part, et
 * « Réessayer » seulement quand renvoyer la même demande peut réussir (réseau, fournisseur).
 */
export function describeFailure(error: unknown): {
  text: string;
  detail: string | undefined;
  retryable: boolean;
  exhausted: boolean;
} {
  if (isFailure(error)) {
    const retryable = error.code === "network" || error.code === "provider";
    return {
      text: tk(`agent.errors.${error.code}`),
      detail: retryable && error.detail ? error.detail : undefined,
      retryable,
      exhausted: error.code === "credits_exhausted",
    };
  }
  return {
    text: tk("agent.errors.unexpected"),
    detail: errorText(error),
    retryable: true,
    exhausted: false,
  };
}

function errorText(error: unknown): string | undefined {
  if (typeof error === "string") return error || undefined;
  if (error instanceof Error) return error.message || undefined;
  try {
    return JSON.stringify(error)?.slice(0, 300);
  } catch {
    return undefined;
  }
}

function finish(id: string, text: string, error: boolean): void {
  updateMessage(id, (m) => (m.role === "agent" ? { ...m, text, streaming: false, error } : m));
}

function setProposalStatus(id: string, status: ProposalStatus): void {
  updateMessage(id, (m) =>
    m.role === "agent" && m.proposal ? { ...m, proposal: { ...m.proposal, status } } : m,
  );
  scheduleSave();
}

let started = false;

/** Étapes en streaming ; conversations rechargées quand le fichier du projet change. */
export function startConversationSync(): void {
  if (started) return;
  started = true;
  void events.agentProgressEvent.listen((e) => onProgress(e.payload.progress));
  // Estimation en crédits de la demande en cours de saisie (affichée au-delà de 10 crédits).
  for (const store of [inputStore, chipsStore, usageStore, conversationsStore] as {
    subscribe: (l: () => void) => () => void;
  }[])
    store.subscribe(scheduleEstimate);
  let project: string | null = null;
  const follow = () => {
    const file = projectStore.get().status?.file ?? "";
    if (file === project) return;
    const wasUntitled = project === "";
    project = file;
    // Un projet jamais enregistré qu'on enregistre garde sa conversation.
    if (wasUntitled && currentConversation().messages.length > 0) {
      conversationsStore.set((s) => ({ ...s, project: file }));
      scheduleSave();
      return;
    }
    void loadFor(file);
  };
  follow();
  projectStore.subscribe(follow);
}
