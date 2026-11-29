import { type Action, registerActions } from "../actions/registry";
import { IS_WINDOWS } from "../actions/shortcuts";
import { commands, type ExtensionView, events } from "../bindings";
import { showProposal } from "../components/ai/agent";
import i18n from "../i18n";
import { layoutStore, setLibraryOpen, showLibraryTab } from "../layout/store";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { redo, run, undo } from "../project/dispatch";
import { createNullCommands } from "../project/parenting";
import { playheadStore } from "../project/playhead";
import { projectStore } from "../project/useProject";
import { selectionStore } from "../state/selection";
import { resolvedThemeStore, themeVersionStore } from "../styles/theme";
import { FLICKS_PER_SECOND } from "../time";
import { extensionsStore, localizedName } from "./extensions";
import { beginPluginTask, pluginTasksStore, setPluginTaskProgress } from "./pluginTasks";
import {
  actionId,
  asCall,
  asCallError,
  CallError,
  checkCloudJob,
  checkCloudRender,
  checkEncodeAppend,
  checkEncodeBegin,
  checkEncodeSession,
  checkFrames,
  checkNativeCall,
  checkNotify,
  checkNullCreate,
  checkPermission,
  checkPost,
  checkThumbnail,
  checkTransaction,
  cloudEvent,
  cloudOverall,
  event,
  failure,
  type PluginEvent,
  type PluginReply,
  rateLimiter,
  reply,
} from "./protocol";
import { askConsent, checkResourceIds, fetchResources } from "./resources";
import { effectiveSettings, settingsVersion } from "./settings";
import {
  closeStage,
  openPanels,
  openStage,
  ownPanel,
  type PanelKey,
  panelChanges,
  sameKey,
  stagePanel,
  stageStore,
} from "./stage";

/**
 * Hôte des plugins (lot P2). Un plugin activé a :
 * - une iframe CACHÉE de logique (`sandbox="allow-scripts"`, origine opaque, servie par
 *   `bobine-ext://` avec une CSP stricte) qui charge son script `main`, s'il en a un ;
 * - une iframe VISIBLE par panneau ouvert dans la bibliothèque ou sur la scène (`PluginPanelView`,
 *   `PluginStage`), même isolation.
 * Le pont reçoit leurs appels, vérifie la permission de chacun (`protocol.ts`), répond à l'iframe
 * qui a appelé et envoie les événements à toutes. Les commandes deviennent des actions (palette,
 * menu Plugins). Tout ce qu'un plugin change passe par `run` ou `showProposal` : annulable, nommé.
 */
type Plugin = {
  view: ExtensionView;
  /** Iframe de logique, si le plugin a un `main`. */
  logic: HTMLIFrameElement | null;
  /** Iframes de panneau ouvertes. */
  panels: Set<HTMLIFrameElement>;
  allow: () => boolean;
  unregister: () => void;
};

const plugins = new Map<string, Plugin>();
let started = false;

/** URL d'un fichier d'extension, selon la plateforme (Tauri sert `http://<schéma>.localhost` sous Windows). */
export function extensionUrl(id: string, path: string): string {
  return IS_WINDOWS ? `http://bobine-ext.localhost/${id}/${path}` : `bobine-ext://${id}/${path}`;
}

export function startPluginHost(): void {
  if (started) return;
  started = true;
  window.addEventListener("message", onMessage);
  extensionsStore.subscribe(sync);
  stageStore.subscribe(onPanelsChanged);
  layoutStore.subscribe(onPanelsChanged);
  projectStore.subscribe(onProjectChanged);
  selectionStore.subscribe(onSelectionChanged);
  playheadStore.subscribe(onSelectionChanged);
  settingsVersion.subscribe(onSettingsChanged);
  themeVersionStore.subscribe(() => broadcast(() => event("theme", themeTokens())));
  // Progression du programme natif : la barre des tâches de fond ET le plugin (son panneau la montre).
  void events.extensionNativeProgress.listen((e) => {
    setPluginTaskProgress(e.payload.extension, e.payload.value);
    sendAll(e.payload.extension, event("progress", { value: e.payload.value }));
  });
  // Téléchargement de ressources (0.6.6-R) : barre des tâches de fond ET événement `resources`.
  void events.extensionResourcesProgress.listen((e) => {
    const { extension, resource, downloaded, total } = e.payload;
    const value = total > 0 ? downloaded / total : 0;
    setPluginTaskProgress(extension, value, "resources");
    sendAll(extension, event("resources", { resource, downloaded, total, value }));
  });
  // Rendu cloud : barre des tâches de fond ET événements `cloud.*`, même panneau fermé (la
  // logique du plugin les reçoit tant qu'il est activé).
  void events.extensionCloud.listen((e) => {
    const { extension, update } = e.payload;
    if (update.type === "progress") {
      setPluginTaskProgress(extension, cloudOverall(update.phase, update.progress ?? 0), "cloud");
    } else {
      cloudTasks.get(update.job)?.();
      cloudTasks.delete(update.job);
    }
    sendAll(extension, cloudEvent(update));
  });
  sync();
}

/** Tâches cloud affichées dans la barre du haut, par id de tâche : de quoi les retirer. */
const cloudTasks = new Map<string, () => void>();

/** Prend en compte les plugins activés, arrête les autres. */
function sync(): void {
  const wanted = extensionsStore
    .get()
    .filter((e) => e.extension.kind === "plugin" && e.extension.enabled && e.supported);
  for (const [id, plugin] of plugins) {
    const now = wanted.find((e) => e.extension.id === id);
    if (!now || now.extension.version !== plugin.view.extension.version) stop(id);
  }
  for (const view of wanted) {
    const plugin = plugins.get(view.extension.id);
    if (plugin)
      plugin.view = view; // permissions ou réglages mis à jour
    else start(view);
  }
  // Plugin désactivé, désinstallé ou panneau retiré par une mise à jour : la scène revient.
  if (!stagePanel(extensionsStore.get(), stageStore.get())) closeStage();
  onPanelsChanged();
}

/** Panneaux de plugin affichés au dernier passage (scène et onglet de la bibliothèque). */
let shownPanels: PanelKey[] = [];

/** Un panneau s'ouvre ou se ferme : événement `panel` à toutes les iframes de son plugin. */
function onPanelsChanged(): void {
  const now = openPanels(stageStore.get(), layoutStore.get().library, extensionsStore.get());
  const changes = panelChanges(shownPanels, now);
  shownPanels = now;
  for (const change of changes)
    sendAll(change.extension, event("panel", { id: change.panel, open: change.open }));
}

function closeStageOf(panel: PanelKey): void {
  if (sameKey(stageStore.get(), panel)) closeStage();
}

function start(view: ExtensionView): void {
  const id = view.extension.id;
  let logic: HTMLIFrameElement | null = null;
  if (view.has_main) {
    logic = isolatedFrame(extensionUrl(id, "__bobine/host.html"));
    logic.setAttribute("aria-hidden", "true");
    logic.tabIndex = -1;
    logic.style.display = "none";
    document.body.append(logic);
  }
  plugins.set(id, {
    view,
    logic,
    panels: new Set(),
    allow: rateLimiter(),
    unregister: registerActions(pluginActions(view)),
  });
}

function stop(id: string): void {
  const plugin = plugins.get(id);
  if (!plugin) return;
  plugin.unregister();
  plugin.logic?.remove();
  plugins.delete(id);
}

/** Iframe isolée : origine opaque, ni le DOM de l'app, ni Tauri, ni stockage. Seuls les scripts. */
export function isolatedFrame(src: string): HTMLIFrameElement {
  const frame = document.createElement("iframe");
  frame.setAttribute("sandbox", "allow-scripts");
  frame.src = src;
  return frame;
}

/**
 * Un panneau de plugin vient de s'afficher : son iframe parle au pont comme la logique, et reçoit
 * tout de suite les couleurs du thème. Renvoie de quoi le retirer quand le panneau se ferme.
 */
export function attachPanel(id: string, frame: HTMLIFrameElement): () => void {
  const plugin = plugins.get(id);
  if (!plugin) return () => undefined;
  plugin.panels.add(frame);
  frame.addEventListener("load", () => post(frame, event("theme", themeTokens())));
  return () => plugin.panels.delete(frame);
}

/** Les commandes déclarées deviennent des actions : palette (Ctrl+K) et menu Plugins. */
function pluginActions(view: ExtensionView): Action[] {
  const id = view.extension.id;
  const plugin = localizedName(view.extension.name);
  return (view.contributes.commands ?? []).map((command) => ({
    id: actionId(id, command.id),
    labelKey: "actions.plugins.run",
    labelValues: { plugin, command: localizedName(command.title) },
    group: "plugins",
    run: () => sendAll(id, event("command", { id: command.id })),
  }));
}

function post(frame: HTMLIFrameElement | Window | null, message: PluginReply | PluginEvent): void {
  // Origine opaque : seul « * » l'atteint ; le destinataire est fixé par la fenêtre visée.
  const target = frame instanceof HTMLIFrameElement ? frame.contentWindow : frame;
  target?.postMessage(message, "*");
}

/** Un événement à toutes les iframes d'un plugin (logique et panneaux). */
function sendAll(id: string, message: PluginEvent): void {
  const plugin = plugins.get(id);
  if (!plugin) return;
  post(plugin.logic, message);
  for (const frame of plugin.panels) post(frame, message);
}

function broadcast(make: (plugin: Plugin) => PluginEvent | null): void {
  for (const [id, plugin] of plugins) {
    const message = make(plugin);
    if (message) sendAll(id, message);
  }
}

/** À quel plugin appartient la fenêtre qui écrit ? (jamais une autre fenêtre que ses iframes) */
function owner(source: MessageEventSource | null): [string, Plugin] | null {
  if (!source) return null;
  for (const entry of plugins) {
    const plugin = entry[1];
    if (plugin.logic?.contentWindow === source) return entry;
    for (const frame of plugin.panels) if (frame.contentWindow === source) return entry;
  }
  return null;
}

function onMessage(e: MessageEvent): void {
  const found = owner(e.source);
  if (!found) return;
  const plugin = found[1];
  const call = asCall(e.data);
  if (!call) return;
  const source = e.source as Window;
  if (!plugin.allow()) {
    post(source, failure(call.id, new CallError("rate_limited", "too many calls")));
    return;
  }
  void handle(plugin, call.method, call.params, source).then(
    (value) => post(source, reply(call.id, value)),
    (error: unknown) => post(source, failure(call.id, error)),
  );
}

async function handle(
  plugin: Plugin,
  method: string,
  params: unknown,
  source: Window,
): Promise<unknown> {
  const view = plugin.view;
  const name = localizedName(view.extension.name);
  switch (checkPermission(method, view.extension.permissions)) {
    case "project.get":
      return projectStore.get().project;
    case "selection.get": {
      const selection = selectionStore.get();
      return { clips: selection.clips, playhead: playheadStore.get().seconds };
    }
    case "project.dispatch": {
      const tx = checkTransaction(params);
      // Le libellé de l'historique nomme le plugin : on sait toujours qui a fait quoi.
      const applied = await run(`${name} : ${tx.label}`, tx.commands, undefined, "plugin", true);
      return { applied };
    }
    case "project.propose": {
      const tx = checkTransaction(params);
      const diff = await commands.preview({
        label: tx.label,
        origin: "plugin",
        commands: tx.commands,
      });
      return new Promise((resolve) =>
        showProposal({
          label: `${name} : ${tx.label}`,
          list: tx.commands,
          diff,
          origin: "plugin",
          onResolved: (applied) => resolve({ applied }),
        }),
      );
    }
    case "project.null.create": {
      const { label, ...request } = checkNullCreate(params);
      const project = projectStore.get().project;
      const made = project ? createNullCommands(project, request) : null;
      if (!made) throw new CallError("no_sequence", "no sequence is open");
      const diff = await commands.preview({ label, origin: "plugin", commands: made.commands });
      return new Promise((resolve) =>
        showProposal({
          label: `${name} : ${label}`,
          list: made.commands,
          diff,
          origin: "plugin",
          onResolved: (applied) => resolve({ applied, null: made.clip }),
        }),
      );
    }
    case "ui.notify": {
      const n = checkNotify(params);
      notify(n.kind, `${name} : ${n.text}`);
      return null;
    }
    // 0.6.5 : sans permission, et seulement ses propres panneaux (`ownPanel`).
    case "ui.panel.open": {
      const panel = ownPanel(view, params);
      if (panel.place === "stage") openStage({ extension: panel.extension, panel: panel.panel });
      else showLibraryTab(panel.tab);
      return null;
    }
    case "ui.panel.close": {
      const panel = ownPanel(view, params);
      if (panel.place === "stage") closeStageOf(panel);
      else if (layoutStore.get().library.tab === panel.tab) setLibraryOpen(false);
      return null;
    }
    // 0.6.6 : Ctrl/Cmd+Z frappé dans un panneau (une touche de l'iframe n'arrive jamais à Bobine).
    // Panneaux seulement : la logique, sans geste de l'utilisateur, ne remonte pas l'historique.
    case "history.undo":
    case "history.redo": {
      if (![...plugin.panels].some((frame) => frame.contentWindow === source)) {
        throw new CallError("not_allowed", "history is only available to panels");
      }
      if (method === "history.undo") await undo();
      else await redo();
      return null;
    }
    case "settings.get":
      return effectiveSettings(view.extension.id, view.contributes.settings ?? []);
    case "theme.get":
      return themeTokens();
    case "plugin.post": {
      // Aux AUTRES iframes du même plugin (panneau → logique, logique → panneaux).
      const message = event("message", checkPost(params));
      if (plugin.logic && plugin.logic.contentWindow !== source) post(plugin.logic, message);
      for (const frame of plugin.panels) if (frame.contentWindow !== source) post(frame, message);
      return null;
    }
    case "native.stop":
      await commands.extensionNativeStop(view.extension.id);
      return null;
    case "media.thumbnail": {
      const t = checkThumbnail(params);
      // Image exacte du fichier d'origine (0.6.5), hors du cache des vignettes de l'app.
      const thumbnail = await commands
        .getPluginFrame(t.media, Math.round(t.time * FLICKS_PER_SECOND), t.height)
        .catch((error: unknown) => {
          throw asCallError(error);
        });
      if (!thumbnail) throw new CallError("no_video", "this media has no image");
      return thumbnail;
    }
    case "native.call": {
      const call = checkNativeCall(params);
      // Calcul long : montré comme une tâche de fond (barre du haut) jusqu'à la réponse.
      const end = beginPluginTask(view.extension.id, name);
      try {
        const text = await commands.extensionNativeCall(
          view.extension.id,
          call.method,
          call.params,
          call.timeout,
        );
        return JSON.parse(text) as unknown;
      } catch (error) {
        throw asCallError(error);
      } finally {
        end();
      }
    }
    case "media.frames": {
      const request = checkFrames(params);
      const end = beginPluginTask(view.extension.id, name);
      try {
        return await commands.extensionMediaFrames(view.extension.id, request);
      } catch (error) {
        throw asCallError(error);
      } finally {
        end();
      }
    }
    // Lot P5 : rendu ProRes des images du worker, importé par l'app (un plugin n'importe rien).
    case "media.encode.begin": {
      const request = checkEncodeBegin(params);
      const opened = await commands
        .extensionEncodeBegin(view.extension.id, request)
        .catch((error: unknown) => {
          throw asCallError(error);
        });
      renderNames.set(opened.session, request.name);
      return opened;
    }
    case "media.encode.append": {
      const { session, raw } = checkEncodeAppend(params);
      const end = beginPluginTask(view.extension.id, name);
      try {
        return await commands.extensionEncodeAppend(view.extension.id, session, raw);
      } catch (error) {
        throw asCallError(error);
      } finally {
        end();
      }
    }
    case "media.encode.finish": {
      const { session } = checkEncodeSession(params);
      // Le libellé de l'historique nomme le plugin, comme pour `project.dispatch`.
      const label = i18n.t("extensions.importRender", {
        plugin: name,
        name: renderNames.get(session) ?? "",
      });
      const end = beginPluginTask(view.extension.id, name);
      try {
        return await commands.extensionEncodeFinish(view.extension.id, session, label);
      } catch (error) {
        throw asCallError(error);
      } finally {
        renderNames.delete(session);
        end();
      }
    }
    // 0.6.6-R : ressources déclarées, téléchargées par Bobine (jamais par le plugin).
    case "resources.status":
      return (
        await commands
          .extensionResourcesStatus(view.extension.id, checkResourceIds(params))
          .catch((error: unknown) => {
            throw asCallError(error);
          })
      ).items;
    case "resources.fetch": {
      const ids = checkResourceIds(params);
      const id = view.extension.id;
      let end: () => void = () => undefined;
      try {
        return await fetchResources(
          {
            status: commands.extensionResourcesStatus,
            consent: commands.extensionResourcesConsent,
            fetch: (extension, wanted) => {
              // Déjà en cours (autre iframe du plugin) : `busy`, sans retirer la tâche affichée.
              const running = pluginTasksStore
                .get()
                .some((t) => t.extension === extension && t.kind === "resources");
              if (running) {
                return Promise.reject(new CallError("busy", "a download is already running"));
              }
              end = beginPluginTask(extension, name, "resources", () => {
                void commands.extensionResourcesCancel(extension).catch(reportIpcError);
              });
              return commands.extensionResourcesFetch(extension, wanted);
            },
            ask: askConsent,
            now: Date.now,
          },
          id,
          name,
          ids,
        );
      } catch (error) {
        throw asCallError(error);
      } finally {
        end();
      }
    }
    case "resources.remove":
      return (
        await commands
          .extensionResourcesRemove(view.extension.id, checkResourceIds(params))
          .catch((error: unknown) => {
            throw asCallError(error);
          })
      ).items;
    // Rendu cloud (§5.1) : Bobine appelle l'API avec le jeton du compte, jamais le plugin.
    case "cloud.render.estimate":
      return await commands
        .extensionCloudEstimate(view.extension.id, checkCloudRender(params))
        .catch((error: unknown) => {
          throw asCallError(error);
        });
    case "cloud.render.start": {
      const request = checkCloudRender(params);
      const extension = view.extension.id;
      // Libellé de l'historique de l'import final, nommé d'après le plugin.
      const label = i18n.t("extensions.importCloud", { plugin: name });
      const started = await commands
        .extensionCloudStart(extension, request, label)
        .catch((error: unknown) => {
          throw asCallError(error);
        });
      const end = beginPluginTask(extension, name, "cloud", () => {
        void commands.extensionCloudCancel(extension, started.job).catch(reportIpcError);
      });
      cloudTasks.set(started.job, end);
      return started;
    }
    case "cloud.render.cancel": {
      const { job } = checkCloudJob(params);
      await commands.extensionCloudCancel(view.extension.id, job).catch((error: unknown) => {
        throw asCallError(error);
      });
      return null;
    }
    case "media.encode.cancel": {
      const { session } = checkEncodeSession(params);
      renderNames.delete(session);
      await commands.extensionEncodeCancel(view.extension.id, session).catch((error: unknown) => {
        throw asCallError(error);
      });
      return null;
    }
  }
}

/** Nom donné à `media.encode.begin`, par session : il entre dans le libellé de l'import. */
const renderNames = new Map<string, string>();

/**
 * Couleurs et formes du thème actif, pour qu'un panneau de plugin ait l'allure de Bobine
 * (valeurs résolues : une iframe isolée ne lit pas les variables CSS de l'app).
 */
const THEME_TOKENS = [
  "--color-bg",
  "--color-surface",
  "--color-surface-raised",
  "--color-border",
  "--color-fg",
  "--color-fg-muted",
  "--color-fg-subtle",
  "--color-accent",
  "--color-accent-solid",
  "--color-accent-fg",
  "--color-danger",
  "--radius-sm",
  "--radius-md",
] as const;

export function themeTokens(): { mode: string; tokens: Record<string, string> } {
  const style = getComputedStyle(document.documentElement);
  const tokens: Record<string, string> = {};
  for (const token of THEME_TOKENS) tokens[token] = style.getPropertyValue(token).trim();
  return { mode: resolvedThemeStore.get(), tokens };
}

/** Un réglage a changé dans « Mes extensions » : chaque plugin reçoit ses valeurs à jour. */
function onSettingsChanged(): void {
  broadcast((plugin) => {
    const settings = plugin.view.contributes.settings ?? [];
    return settings.length > 0
      ? event("settings", effectiveSettings(plugin.view.extension.id, settings))
      : null;
  });
}

function readsProject(plugin: Plugin): boolean {
  return plugin.view.extension.permissions.some((p) => p.type === "project_read");
}

/**
 * Sélection ou tête de lecture changée : les plugins qui lisent le projet reçoivent la sélection
 * (comme `selection.get`), au plus une fois par 150 ms (la tête de lecture bouge à chaque image).
 */
let selectionTimer: ReturnType<typeof setTimeout> | undefined;
function onSelectionChanged(): void {
  if (selectionTimer !== undefined) return;
  selectionTimer = setTimeout(() => {
    selectionTimer = undefined;
    const data = { clips: selectionStore.get().clips, playhead: playheadStore.get().seconds };
    broadcast((plugin) => (readsProject(plugin) ? event("selection", data) : null));
  }, 150);
}

/**
 * Le projet a changé : les plugins qui le lisent sont prévenus, sans le contenu (ils le demandent
 * s'il les intéresse), et au plus une fois par 200 ms pendant un geste.
 */
let projectTimer: ReturnType<typeof setTimeout> | undefined;
function onProjectChanged(): void {
  if (projectTimer !== undefined) return;
  projectTimer = setTimeout(() => {
    projectTimer = undefined;
    broadcast((plugin) => (readsProject(plugin) ? event("project", null) : null));
  }, 200);
}
