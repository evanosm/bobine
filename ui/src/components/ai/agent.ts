import {
  type AgentFailure,
  type AiSettings_Serialize as AiSettings,
  type Command_Deserialize,
  commands,
  events,
  type Flicks,
  type McpStatus,
  type McpUndoError,
  type Origin,
  type PreviewDiff,
} from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { highlightClips, propose } from "../../project/proposal";
import { projectStore } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { flicksToSeconds } from "../../time";
import { formatCredits } from "../account/credits";
import { commandTarget } from "./commandTargets";
import { AGENT_NAME, mcpCursorRead, replay } from "./cursor";
import { clientLabel, cursorPhrase } from "./cursorPhrases";
import { describeCommands } from "./describe";
import { markMcpActivity } from "./mcpPresence";
import { summarizeCommands } from "./summary";

/**
 * Agent intégré et client MCP côté UI (knowledge/06, brique 3 ; V2). Une demande en langage
 * naturel part vers Rust (`conversation.ts`), qui renvoie une réponse ou UNE transaction validée
 * en dry-run ; elle est montrée en prévisualisation et n'est appliquée qu'après « Appliquer »
 * (sauf si l'utilisateur a désactivé « demander avant chaque transaction »).
 */

export type AgentState = {
  running: boolean;
  /** Dernière demande (pour « Reformuler »). */
  prompt: string;
  /** Annulée par l'utilisateur : sa réponse, si elle arrive quand même, est ignorée. */
  cancelled: boolean;
};

export const agentStore = createStore<AgentState>({ running: false, prompt: "", cancelled: false });

/** Ouvre la palette en mode IA, avec un texte prérempli (« Reformuler »). */
export const agentDraft = createStore<{ open: boolean; text: string }>({ open: false, text: "" });
export const aiSettingsOpen = createStore(false);
/** Réglages de l'IA (validation, dictée, contexte, MCP). */
export const aiSettingsStore = createStore<AiSettings | null>(null);
export const mcpStatusStore = createStore<McpStatus>({
  running: false,
  url: null,
  token: null,
  client: null,
  error: null,
  locked: false,
  bridge: null,
});

/** Zones retirées par la transaction (hachurées sur la timeline). */
function cutsOf(list: Command_Deserialize[]): { start: Flicks; end: Flicks }[] {
  return list.flatMap((c) =>
    c.type === "RippleDeleteRange" || c.type === "LiftRange"
      ? [{ start: c.start, end: c.end }]
      : [],
  );
}

/**
 * Coût d'une demande tel que le serveur l'a décompté : « 5 crédits ». Jamais de tokens ni
 * d'euros ; rien si le proxy n'a rien dit.
 */
export function creditsText(credits: number | null | undefined): string | undefined {
  if (credits == null) return undefined;
  return tk("agent.credits.charged", { count: credits, n: formatCredits(credits) });
}

/** Montre une transaction proposée (agent ou client MCP) en prévisualisation. */
export function showProposal(options: {
  label: string;
  list: Command_Deserialize[];
  diff: PreviewDiff;
  cost?: string;
  reformulate?: () => void;
  onResolved?: (applied: boolean) => void;
  messageId?: string;
  /** Qui propose : l'agent (défaut) ou un plugin (historique, icône). */
  origin?: Origin;
}): void {
  const before = flicksToSeconds(options.diff.duration_before);
  const after = flicksToSeconds(options.diff.duration_after);
  propose({
    label: options.label,
    origin: options.origin ?? "ai",
    commands: options.list,
    cuts: cutsOf(options.list),
    changed: [...options.diff.added, ...options.diff.modified],
    removedSeconds: after < before ? before - after : null,
    totalSeconds: after < before ? before : null,
    summary: describeCommands(options.list, projectStore.get().project),
    adjust: null,
    unchecked: [],
    error: null,
    ...(options.reformulate ? { reformulate: options.reformulate } : {}),
    ...(options.cost ? { cost: options.cost } : {}),
    ...(options.onResolved ? { onResolved: options.onResolved } : {}),
    ...(options.messageId ? { messageId: options.messageId } : {}),
  });
}

/** Le curseur de l'agent rejoue une liste de commandes (proposition ou transaction MCP). */
export function replayCommands(list: Command_Deserialize[], name = AGENT_NAME): void {
  const project = projectStore.get().project;
  replay(
    list.map((command) => ({
      refs: commandTarget(command, project).refs,
      // Une phrase simple par outil (« déplace un clip ») : le détail reste dans la liste.
      label: cursorPhrase(command),
    })),
    name,
  );
}

export function isFailure(error: unknown): error is AgentFailure {
  return typeof error === "object" && error !== null && "code" in error && "detail" in error;
}

export function cancelAgent(): void {
  if (!agentStore.get().running) return;
  agentStore.set((s) => ({ ...s, cancelled: true }));
  void commands.cancelAgent().catch(reportIpcError);
}

/** Ce qu'un client MCP vient de faire (notification avec « Annuler »). */
export type McpActivity = {
  id: string;
  label: string;
  client: string;
  /** Bilan en une phrase (« 3 éléments ajoutés, 2 clips supprimés »). */
  headline: string;
  /** Une phrase claire par commande, montrée à la demande. */
  summary: string[];
  added: number;
  modified: number;
  removed: number;
  /** Variation de la durée de la séquence, en secondes (négative : raccourcie). */
  deltaSeconds: number;
  state: "applied" | "undone";
  /** Sortie en cours : la carte s'efface avant d'être retirée. */
  leaving?: boolean;
};

export const mcpActivityStore = createStore<McpActivity[]>([]);

/** Durée de la sortie d'une carte (`--dur-fast`) avant son retrait du magasin. */
const LEAVE_MS = 120;

/** Ferme une carte : elle s'efface en ease-out, puis le magasin la retire. */
export function dismissMcpActivity(id: string): void {
  mcpActivityStore.set((items) => items.map((i) => (i.id === id ? { ...i, leaving: true } : i)));
  setTimeout(() => mcpActivityStore.set((items) => items.filter((i) => i.id !== id)), LEAVE_MS);
}

function isUndoError(error: unknown): error is McpUndoError {
  return error === "not_last" || error === "unknown";
}

/** « Annuler » : un Ctrl+Z, seulement si c'est encore la dernière action. */
export async function undoMcpActivity(id: string): Promise<void> {
  try {
    await commands.undoMcpTransaction(id);
    mcpActivityStore.set((items) =>
      items.map((i) => (i.id === id ? { ...i, state: "undone" } : i)),
    );
    setTimeout(() => dismissMcpActivity(id), 2500);
  } catch (error) {
    notify(
      "error",
      isUndoError(error) && error === "not_last"
        ? tk("mcpActivity.notLast")
        : tk("mcpActivity.undoFailed"),
    );
  }
}

/** Libellé d'une lecture (« lit le transcript »), d'après le nom de l'outil. */
export function readLabel(tool: string): string {
  return i18n.exists(`agentSteps.${tool}`) ? tk(`agentSteps.${tool}`) : tk("agentSteps.other");
}

let started = false;

/**
 * Synchronisation avec Rust : la sélection et la langue (contexte envoyé à l'agent et au
 * client MCP), les réglages de l'IA, l'état du serveur MCP et ce que fait son client.
 */
export function startAgentSync(): void {
  if (started) return;
  started = true;
  const sendContext = () => {
    const selection = selectionStore.get();
    void commands
      .setUiContext({
        selected_clips: selection.clips,
        selected_media: selection.media,
        // Lue dans le lecteur côté Rust.
        playhead: 0,
        language: i18n.language,
      })
      .catch(reportIpcError);
  };
  sendContext();
  selectionStore.subscribe(sendContext);
  i18n.on("languageChanged", sendContext);

  void commands
    .getAiSettings()
    .then((settings) => aiSettingsStore.set(settings))
    .catch(reportIpcError);
  void commands
    .getMcpStatus()
    .then((s) => mcpStatusStore.set(s))
    .catch(reportIpcError);
  void events.mcpStatus.listen((e) => mcpStatusStore.set(e.payload));
  // Le curseur de l'agent, avec le nom du client, désigne ce que le client MCP lit.
  void events.mcpRead.listen((e) => {
    const name = clientLabel(e.payload.client);
    markMcpActivity(name);
    if (e.payload.targets.length > 0)
      mcpCursorRead(e.payload.targets, readLabel(e.payload.tool), name);
  });
  void events.mcpApplied.listen((e) => {
    const { id, label, client, commands: list, diff } = e.payload;
    const before = flicksToSeconds(diff.duration_before);
    const after = flicksToSeconds(diff.duration_after);
    mcpActivityStore.set((items) => [
      ...items.slice(-2),
      {
        id,
        label: label || tk("agent.mcpProposal"),
        client: clientLabel(client),
        headline: summarizeCommands(list),
        summary: describeCommands(list, projectStore.get().project),
        added: diff.added.length,
        modified: diff.modified.length,
        removed: diff.removed.length,
        deltaSeconds: after - before,
        state: "applied",
      },
    ]);
    highlightClips([...diff.added, ...diff.modified]);
    markMcpActivity(clientLabel(client));
    // Le même curseur rejoue la transaction, avec le nom du client (« Claude Desktop »).
    replayCommands(list, clientLabel(client));
  });
}
