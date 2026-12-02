import { emit, listen } from "@tauri-apps/api/event";
import { commands, events } from "../../bindings";
import { extensionsStore, openExtensions } from "../../extensions/extensions";
import { setAgentCollapsed } from "../../layout/store";
import { reportIpcError } from "../../lib/ipc";
import { createStore } from "../../lib/store";
import { seekTo } from "../../project/playhead";
import {
  activeCommands,
  applyProposal,
  cancelProposal,
  proposalBarStore,
  proposalStore,
  toggleCommand,
} from "../../project/proposal";
import { projectStore } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { flicksToSeconds } from "../../time";
import {
  accountStore,
  openAccount,
  openBuyCredits,
  usageStore,
  videoAllowed,
} from "../account/account";
import { creditsStage, exceedsBalance, shownEstimate } from "../account/credits";
import { baseName } from "../search/searchIndex";
import { agentStore, aiSettingsOpen, aiSettingsStore, cancelAgent, mcpStatusStore } from "./agent";
import { type AgentAccess, agentAccess, creditsLeft } from "./agentAccess";
import { bobLastStepStore, undoBobDone } from "./bobDone";
import { commandTarget } from "./commandTargets";
import {
  addChip,
  type Chip,
  chipsStore,
  dismissedSelection,
  removeChip,
  selectionChip,
} from "./context";
import {
  autoResume,
  type Conversation,
  conversationsStore,
  conversationTitle,
  currentConversation,
  inputStore,
  newConversation,
  openConversation,
  sendToAgent,
} from "./conversation";
import { cursorStore, pointAt, skipReplay } from "./cursor";
import { estimateStore } from "./estimate";
import { aiStatusesStore, transcribe } from "./models";
import { chipHighlightStore, pickerStore, rectOf, startPicker } from "./pick/picker";
import { availableSkills, currentSkills, type SkillOption, toggleChosenSkill } from "./skills";
import { canResume, type TranscriptOffer, transcriptOffers, videoHintFor } from "./stepGroups";
import { runningLabel } from "./stepLabel";
import { summarizeCommands } from "./summary";
import { cancelVoice, startVoice, stopVoice, type VoiceState, voiceStore } from "./voice";

/**
 * Ce que montre la sidebar de l'agent, en une seule valeur sérialisable (V2). La fenêtre
 * principale garde TOUT l'état (conversation, puces, proposition) ; la fenêtre détachée n'en
 * reçoit qu'une copie (événement `agent-view`) et renvoie les gestes de l'utilisateur
 * (`agent-action`). Détacher puis rattacher ne perd donc ni la conversation ni la proposition.
 */
export type AgentView = {
  conversation: Conversation;
  /** Conversations précédentes du projet (la plus récente d'abord). */
  history: { id: string; title: string; createdAt: number }[];
  chips: Chip[];
  /** La sélection courante proposée d'office en puce (retirable d'un clic). */
  selection: Chip | null;
  running: boolean;
  /**
   * Étape en cours du message de Bob (libellé calculé ici, la fenêtre détachée n'a pas le
   * projet) ; `null` entre deux outils (« réflexion… »).
   */
  currentStep: { label: string; startedAt: number; progress: number | null } | null;
  /** Boutons « Transcrire » par message (id), d'après les tâches de transcription. */
  transcripts: Record<string, TranscriptOffer[]>;
  /** Message (id) sous lequel rappeler l'accord vidéo, une fois par conversation (`videoHintFor`). */
  videoHint: string | null;
  /** Sans le niveau du micro, publié à part (`voiceLevelStore`). */
  voice: Omit<VoiceState, "level">;
  /** Texte du champ (la dictée y écrit). */
  input: string;
  proposal: {
    label: string;
    /** Bilan en une phrase (`summary.ts`). */
    headline: string;
    lines: string[];
    unchecked: number[];
    error: string | null;
    cost: string | null;
    canApply: boolean;
  } | null;
  /** Commande que le curseur de l'agent désigne (rejeu). */
  cursorStep: number | null;
  replaying: boolean;
  picking: boolean;
  /** Comment l'agent peut répondre (`agentAccess.ts`) ; `null` : pas encore connu. */
  access: AgentAccess | null;
  /** Solde de crédits (mois et packs), quand l'agent passe par les crédits et que le serveur le dit. */
  credits: number | null;
  /** Même seuil que la notice du compte (`creditsStage`) : 20 % du mois sans pack, ou plus rien. */
  stage: "creditsLow" | "creditsZero" | null;
  /** Date où les crédits du mois reviennent (ISO), quand elle est connue. */
  resetsAt: string | null;
  /** Crédits estimés de la demande en cours de saisie, seulement au-delà de 10. */
  estimate: number | null;
  /** L'estimation dépasse le solde plus le découvert : l'envoi est retenu. */
  blocked: boolean;
  /** La barre Appliquer de la timeline est affichée : le panneau ne la répète pas (sauf détaché). */
  barShown: boolean;
  /** Message de Bob dont la modification est encore la dernière du projet (« Annuler » dessous). */
  undoable: string | null;
  mcpClient: string | null;
  detached: boolean;
  /** Skills qu'on peut cocher (installés, activés, compatibles) et ceux qui sont cochés (ids). */
  skills: { available: SkillOption[]; chosen: string[] };
};

export type AgentAction =
  | { type: "send"; text: string }
  | { type: "input"; text: string }
  | { type: "cancel" }
  | { type: "apply" }
  | { type: "cancelProposal" }
  | { type: "toggle"; index: number }
  | { type: "focusCommand"; index: number }
  | { type: "removeChip"; key: string }
  | { type: "dismissSelection" }
  | { type: "addChip"; chip: Chip }
  | { type: "hoverChip"; key: string | null }
  | { type: "picker" }
  | { type: "newConversation" }
  | { type: "openConversation"; id: string }
  | { type: "voiceStart"; handsFree: boolean }
  | { type: "voiceStop" }
  | { type: "voiceCancel" }
  | { type: "skipReplay" }
  | { type: "detach" }
  | { type: "attach" }
  | { type: "collapse" }
  | { type: "settings" }
  | { type: "signIn" }
  | { type: "undo" }
  | { type: "buyCredits" }
  | { type: "toggleSkill"; id: string }
  | { type: "findSkills" }
  | { type: "transcribe"; media: string };

/** Demande tapée sans compte : renvoyée d'elle-même dès que la connexion aboutit (audit P1-4). */
export const pendingAsk = createStore<string | null>(null);

/** La sidebar est dans sa propre fenêtre. */
export const agentDetachedStore = createStore(false);

/** Construit la vue à partir des stores de la fenêtre principale. */
export function buildView(): AgentView {
  const state = conversationsStore.get();
  const usage = usageStore.get();
  const credits = creditsLeft();
  // Une demande vide n'a pas d'estimation (le champ a pu être vidé avant la fin du délai).
  const estimate = inputStore.get().trim() ? estimateStore.get().value : null;
  const project = projectStore.get().project;
  const selection = selectionChip(selectionStore.get(), project);
  const proposal = proposalStore.get();
  const voice = voiceStore.get();
  const cursor = cursorStore.get();
  const conversation = currentConversation(state);
  const nameOf = (id: string): string | null => {
    const path = project?.media.find((m) => m.id === id)?.path;
    return path ? baseName(path) : null;
  };
  const streaming = conversation.messages.at(-1);
  const running =
    streaming?.role === "agent" && streaming.streaming ? streaming.running : undefined;
  const statuses = aiStatusesStore.get();
  const transcripts: Record<string, TranscriptOffer[]> = {};
  for (const m of conversation.messages) {
    if (m.role === "agent" && m.needsTranscript?.length)
      transcripts[m.id] = transcriptOffers(m.needsTranscript, statuses, (id) => nameOf(id) ?? id);
  }
  return {
    conversation,
    currentStep: running
      ? {
          label: runningLabel(running, nameOf),
          startedAt: running.startedAt,
          progress: running.progress ?? null,
        }
      : null,
    transcripts,
    videoHint: videoAllowed(accountStore.get()) ? null : videoHintFor(conversation),
    history: state.list
      .slice(0, -1)
      .filter((c) => c.messages.length > 0)
      .map((c) => ({ id: c.id, title: conversationTitle(c), createdAt: c.createdAt }))
      .reverse(),
    chips: chipsStore.get(),
    selection: selection && dismissedSelection.get() !== selection.key ? selection : null,
    running: agentStore.get().running,
    voice: { status: voice.status, handsFree: voice.handsFree },
    input: inputStore.get(),
    proposal: proposal
      ? {
          label: proposal.label,
          headline: summarizeCommands(activeCommands(proposal)),
          lines: proposal.summary,
          unchecked: proposal.unchecked ?? [],
          error: proposal.error ?? null,
          cost: proposal.cost ?? null,
          canApply: activeCommands(proposal).length > 0 && !proposal.error,
        }
      : null,
    cursorStep: cursor.step,
    replaying: cursor.status === "replaying",
    picking: pickerStore.get().active,
    access: agentAccess(),
    credits,
    stage: usage.state === "ready" ? creditsStage(usage.usage) : null,
    resetsAt: usage.state === "ready" ? (usage.usage.period_end ?? null) : null,
    estimate: shownEstimate(estimate),
    blocked: exceedsBalance(estimate, credits, usage.state === "ready" ? usage.usage.plan : null),
    barShown: proposalBarStore.get() > 0,
    undoable: bobLastStepStore.get(),
    mcpClient: mcpStatusStore.get().client ?? null,
    detached: agentDetachedStore.get(),
    skills: {
      available: availableSkills(extensionsStore.get()),
      chosen: currentSkills().map((s) => s.id),
    },
  };
}

export const agentViewStore = createStore<AgentView>(buildView());

/**
 * Niveau du micro pendant la dictée (20 mesures par seconde) : gardé hors de la vue pour ne
 * pas reconstruire ni renvoyer toute la conversation à chaque mesure.
 */
export const voiceLevelStore = createStore(0);

/** Champs de la vue reconstruits à chaque fois : comparés par valeur, les autres par identité. */
const BY_VALUE: (keyof AgentView)[] = [
  "history",
  "selection",
  "voice",
  "proposal",
  "skills",
  "currentStep",
  "transcripts",
];

/** Deux vues identiques : inutile de re-rendre la sidebar ni de la renvoyer. */
export function sameView(a: AgentView, b: AgentView): boolean {
  return (Object.keys(a) as (keyof AgentView)[]).every((key) =>
    BY_VALUE.includes(key)
      ? JSON.stringify(a[key]) === JSON.stringify(b[key])
      : Object.is(a[key], b[key]),
  );
}

/** Clic sur une commande de la liste : le curseur et la tête de lecture vont sur sa cible. */
function focusCommand(index: number): void {
  const proposal = proposalStore.get();
  const command = proposal?.commands[index];
  if (!proposal || !command) return;
  const target = commandTarget(command, projectStore.get().project);
  if (target.time !== null) seekTo(flicksToSeconds(target.time));
  pointAt(target.refs, proposal.summary[index] ?? "", index);
}

/** Exécute un geste de la sidebar (fenêtre principale, ou relayé depuis la fenêtre détachée). */
export function runAgentAction(action: AgentAction): void {
  switch (action.type) {
    case "send":
      // Pas connecté : on garde la demande, la connexion s'ouvre et la demande part à la fin.
      if (agentAccess() === "signIn") {
        pendingAsk.set(action.text);
        inputStore.set(action.text);
        openAccount();
        return;
      }
      void sendToAgent(action.text);
      return;
    case "input":
      inputStore.set(action.text);
      return;
    case "cancel":
      cancelAgent();
      return;
    case "apply":
      void applyProposal();
      return;
    case "cancelProposal":
      cancelProposal();
      return;
    case "toggle":
      void toggleCommand(action.index);
      return;
    case "focusCommand":
      focusCommand(action.index);
      return;
    case "removeChip":
      removeChip(action.key);
      chipHighlightStore.set(null);
      return;
    case "dismissSelection": {
      const chip = selectionChip(selectionStore.get(), projectStore.get().project);
      if (chip) dismissedSelection.set(chip.key);
      chipHighlightStore.set(null);
      return;
    }
    case "addChip":
      addChip(action.chip);
      return;
    case "hoverChip": {
      const shown = agentViewStore.get().selection;
      const all = [...chipsStore.get(), ...(shown ? [shown] : [])];
      const chip = action.key ? all.find((c) => c.key === action.key) : null;
      const ref = chip?.refs[0];
      const rect = ref ? rectOf(ref) : null;
      chipHighlightStore.set(ref && rect ? { ref, rect } : null);
      return;
    }
    case "picker":
      startPicker();
      return;
    case "newConversation":
      newConversation();
      return;
    case "openConversation":
      openConversation(action.id);
      return;
    case "voiceStart":
      void startVoice(action.handsFree);
      return;
    case "voiceStop":
      void stopVoice().then((text) => {
        if (text) receiveDictation(text);
      });
      return;
    case "voiceCancel":
      cancelVoice();
      return;
    case "skipReplay":
      skipReplay();
      return;
    case "detach":
      void commands
        .detachAgent()
        .then(() => agentDetachedStore.set(true))
        .catch(reportIpcError);
      return;
    case "attach":
      void commands.attachAgent().catch(reportIpcError);
      return;
    case "collapse":
      setAgentCollapsed(true);
      return;
    case "settings":
      aiSettingsOpen.set(true);
      return;
    case "signIn":
      openAccount();
      return;
    case "undo":
      void undoBobDone();
      return;
    case "buyCredits":
      openBuyCredits("agent");
      return;
    case "toggleSkill":
      void toggleChosenSkill(action.id);
      return;
    case "findSkills":
      openExtensions("browse", "skill");
      return;
    case "transcribe":
      void transcribe(action.media);
      return;
  }
}

/** Texte dicté : ajouté au champ (éditable), ou envoyé tout de suite si l'option est active. */
export function receiveDictation(text: string): void {
  if (aiSettingsStore.get()?.voice_auto_send) {
    void sendToAgent(text);
    return;
  }
  const current = inputStore.get().trim();
  inputStore.set(current ? `${current} ${text}` : text);
}

const VIEW_EVENT = "agent-view";
const ACTION_EVENT = "agent-action";
const HELLO_EVENT = "agent-hello";
const LEVEL_EVENT = "agent-voice-level";

let started = false;

/**
 * Fenêtre principale : tient `agentViewStore` à jour et, quand la sidebar est détachée,
 * l'envoie à l'autre fenêtre et exécute les gestes qu'elle renvoie.
 */
/**
 * Les médias que Bob voulait lire sont transcrits : sa demande repart seule, une fois. Un
 * autre message entre-temps (l'utilisateur est passé à autre chose) l'annule.
 */
function resumeWhenTranscribed(view: AgentView): void {
  const pending = autoResume.get();
  if (!pending || view.running) return;
  if (view.conversation.messages.at(-1)?.id !== pending.message) {
    autoResume.set(null);
    return;
  }
  const offers = view.transcripts[pending.message];
  if (!offers || !canResume(offers, true, false)) return;
  autoResume.set(null);
  void sendToAgent(pending.prompt);
}

export function startAgentViewSync(): void {
  if (started) return;
  started = true;
  let scheduled = false;
  const refresh = () => {
    // Plusieurs stores changent souvent ensemble : une seule vue par tâche.
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      const view = buildView();
      resumeWhenTranscribed(view);
      if (sameView(agentViewStore.get(), view)) return;
      agentViewStore.set(view);
      if (view.detached) void emit(VIEW_EVENT, view);
    });
  };
  voiceStore.subscribe(() => {
    const level = voiceStore.get().level;
    if (level === voiceLevelStore.get()) return;
    voiceLevelStore.set(level);
    if (agentDetachedStore.get()) void emit(LEVEL_EVENT, level);
  });
  for (const store of [
    conversationsStore,
    projectStore,
    selectionStore,
    proposalStore,
    voiceStore,
    cursorStore,
    pickerStore,
    aiSettingsStore,
    accountStore,
    usageStore,
    estimateStore,
    mcpStatusStore,
    agentDetachedStore,
    proposalBarStore,
    chipsStore,
    dismissedSelection,
    agentStore,
    inputStore,
    extensionsStore,
    aiStatusesStore,
    bobLastStepStore,
  ] as { subscribe: (l: () => void) => () => void }[]) {
    store.subscribe(refresh);
  }
  accountStore.subscribe(() => {
    const prompt = pendingAsk.get();
    if (prompt === null || agentAccess() !== "credits") return;
    pendingAsk.set(null);
    void sendToAgent(prompt);
  });
  void listen<AgentAction>(ACTION_EVENT, (e) => runAgentAction(e.payload));
  void listen(HELLO_EVENT, () => void emit(VIEW_EVENT, buildView()));
  void events.agentWindowClosed.listen(() => agentDetachedStore.set(false));
  refresh();
}

/** Fenêtre détachée : reçoit la vue, renvoie les gestes. */
export function startDetachedSync(): void {
  void listen<AgentView>(VIEW_EVENT, (e) => agentViewStore.set(e.payload));
  void listen<number>(LEVEL_EVENT, (e) => voiceLevelStore.set(e.payload));
  void emit(HELLO_EVENT);
}

export function sendFromDetached(action: AgentAction): void {
  void emit(ACTION_EVENT, action);
}
