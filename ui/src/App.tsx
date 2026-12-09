import { getCurrentWebview } from "@tauri-apps/api/webview";
import { domAnimation, LazyMotion, MotionConfig } from "motion/react";
import { useEffect } from "react";
import { startNativeMenu } from "./actions/nativeMenu";
import { startShortcuts } from "./actions/shortcuts";
import { useAppActions } from "./actions/useAppActions";
import { commands } from "./bindings";
import { useBrowserActions } from "./browser/actions";
import { draftAccess, startBrowserSync } from "./browser/store";
import { AccountDialog } from "./components/account/AccountDialog";
import { BuyCreditsDialog } from "./components/account/BuyCreditsDialog";
import { ConsentNotice } from "./components/account/ConsentNotice";
import { FeedbackDialog } from "./components/account/FeedbackDialog";
import { PastDueNotice } from "./components/account/PastDueNotice";
import { startAccountSync } from "./components/account/sync";
import { AgentCursor } from "./components/ai/AgentCursor";
import { startAgentSync } from "./components/ai/agent";
import { startAgentViewSync } from "./components/ai/agentView";
import { startConversationSync } from "./components/ai/conversation";
import { McpActivityStack } from "./components/ai/McpActivity";
import { McpGlow } from "./components/ai/McpGlow";
import { ModelDialog } from "./components/ai/ModelDialog";
import { startAiSync } from "./components/ai/models";
import { PickerOverlay } from "./components/ai/PickerOverlay";
import { SilenceDialog } from "./components/ai/SilenceDialog";
import { TranscribeDialog } from "./components/ai/TranscribeDialog";
import { useAgentActions } from "./components/ai/useAgentActions";
import { startVoiceSync } from "./components/ai/voice";
import { AccessDialog } from "./components/browser/AccessDialog";
import { DragGhost } from "./components/browser/BrowserContent";
import { startAutoFormatWatch } from "./components/composition/autoFormat";
import { CompositionDialog } from "./components/composition/CompositionDialog";
import { DeleteSequenceDialog } from "./components/composition/DeleteSequenceDialog";
import { ExportCelebration } from "./components/export/ExportCelebration";
import { startExportSync } from "./components/export/exportStore";
import { HelpDialogs } from "./components/help/HelpDialogs";
import { HomeScreen } from "./components/home/HomeScreen";
import { NewProjectDialog } from "./components/home/NewProjectDialog";
import { hideSplash } from "./components/home/splash";
import { Notices } from "./components/Notices";
import { CommandPalette } from "./components/palette/CommandPalette";
import { PluginsDialog } from "./components/plugins/PluginsDialog";
import { ResourcesConsentDialog } from "./components/plugins/ResourcesConsentDialog";
import { QuitDialog } from "./components/QuitDialog";
import { SettingsWindow } from "./components/settings/SettingsWindow";
import { ShareDialog } from "./components/share/ShareDialog";
import { TopBar } from "./components/TopBar";
import { PasteAttributesDialog } from "./components/timeline/PasteAttributesDialog";
import { TooltipProvider } from "./components/ui/Tooltip";
import { UpdateNotice } from "./components/updates/UpdateNotice";
import { startUpdateSync } from "./components/updates/updates";
import { startViewerWindowSync } from "./components/viewer/viewerWindow";
import { startExtensionsSync } from "./extensions/extensions";
import { startPluginHost } from "./extensions/pluginHost";
import { startThemeActions } from "./extensions/themeActions";
import { loadLayouts } from "./layout/store";
import { WorkspaceShell } from "./layout/WorkspaceShell";
import { reportIpcError } from "./lib/ipc";
import { startNativeWindow } from "./lib/nativeWindow";
import { listenSafe } from "./lib/tauriEvent";
import { PANEL_IDS } from "./panels/registry";
import { startAutosave } from "./project/autosave";
import { startCompositionCacheSync } from "./project/compositionCache";
import { startCompositionRendersSync } from "./project/compositionRenders";
import { homeStore, leaveHome, startFromFiles } from "./project/files";
import { startGraphicSizes } from "./project/graphicSizes";
import { importPaths } from "./project/importFiles";
import { startLayoutBoxes } from "./project/layoutBoxes";
import { startMediaAssetsSync } from "./project/mediaAssets";
import { startMigrationNotices } from "./project/migrated";
import { startPlayheadSync } from "./project/playhead";
import { startProposalGuard } from "./project/proposal";
import { startSourceSync } from "./project/source";
import { startProjectSync } from "./project/useProject";
import { mediaDragStore } from "./state/mediaDrag";
import { osDragStore, osDropPoint, whenMediaReady } from "./state/osDrop";
import { DUR, EASE_OUT } from "./styles/motion";

/**
 * Coquille de l'app : barre du haut, puis le layout de travail (V0) : colonne d'icônes, arbre
 * de panneaux (knowledge/04, `layout/tree.ts`, restauré au lancement), Inspector contextuel et
 * sidebar agent (`layout/WorkspaceShell.tsx`).
 *
 * Mouvement : `motion` en version légère (`LazyMotion` + `m`, ~5 Ko) ; `MotionConfig
 * reducedMotion="user"` suit le réglage de l'OS (transform coupé, opacité gardée).
 *
 * La page est transparente : seule la zone d'image du Viewer laisse voir la surface wgpu.
 */
let captureStarted = false;

export function App() {
  useAppActions();
  useAgentActions();
  useBrowserActions();

  useEffect(() => {
    startProjectSync();
    startPlayheadSync();
    startMediaAssetsSync();
    startCompositionRendersSync();
    startCompositionCacheSync();
    startExportSync();
    startAiSync();
    startAgentSync();
    startConversationSync();
    startVoiceSync();
    startGraphicSizes();
    startLayoutBoxes();
    startAgentViewSync();
    startViewerWindowSync();
    startUpdateSync();
    startExtensionsSync();
    startPluginHost();
    startThemeActions();
    startAutoFormatWatch();
    const stopAutosave = startAutosave();
    startSourceSync();
    startAccountSync();
    startProposalGuard();
    startBrowserSync();
    void loadLayouts(PANEL_IDS);
    const stopShortcuts = startShortcuts();
    // macOS : menu natif généré depuis le registre, fenêtre montrée au premier rendu.
    const stopNativeMenu = startNativeMenu();
    const stopNativeWindow = startNativeWindow();
    const stopMigrationNotices = startMigrationNotices();
    // Fichiers déposés depuis l'explorateur : importés dans le panneau Médias, et posés bout à
    // bout là où ils tombent s'ils tombent sur la timeline (jamais destructif : nouvelle piste si
    // la place est prise). Sur l'écran d'accueil, ils ouvrent « Nouveau projet » (V1).
    const unlisten = listenSafe(() =>
      getCurrentWebview().onDragDropEvent((event) => {
        const payload = event.payload;
        // Survol : la timeline montre où les fichiers tomberont.
        if (payload.type === "enter" || payload.type === "over") {
          osDragStore.set(homeStore.get() ? null : osDropPoint(payload.position));
          return;
        }
        osDragStore.set(null);
        if (payload.type !== "drop") return;
        if (homeStore.get()) {
          void startFromFiles(payload.paths);
          return;
        }
        const { x, y } = osDropPoint(payload.position);
        // Un dossier déposé sur le panneau Fichiers devient un accès rapide (0.3).
        const firstPath = payload.paths[0];
        if (firstPath && document.elementFromPoint(x, y)?.closest("[data-browser-drop]")) {
          draftAccess(firstPath);
          return;
        }
        const onTimeline = document.elementFromPoint(x, y)?.closest("[data-timeline-drop]");
        void importPaths(payload.paths)
          .then((media) => (onTimeline && media.length > 0 ? whenMediaReady(media) : []))
          .then((media) => {
            if (media.length === 0) return;
            mediaDragStore.set({ media, x, y, dropped: true });
            mediaDragStore.set(null);
          })
          .catch(reportIpcError);
      }),
    );
    // Projet rouvert après une mise à jour : pas d'écran d'accueil.
    void commands
      .getProjectStatus()
      .then((status) => {
        if (status.file) leaveHome();
      })
      .catch(reportIpcError);
    // Après le premier affichage réel : mesure « lancement → UI interactive », et fin du logo
    // de lancement (V1).
    requestAnimationFrame(() => {
      hideSplash();
      void commands.uiReady().catch(reportIpcError);
      const capture = import.meta.env.DEV ? import.meta.env.VITE_CAPTURE_MEDIA : undefined;
      // Une seule fois : StrictMode lance cet effet deux fois en dev.
      if (capture && !captureStarted) {
        captureStarted = true;
        void import("./dev/captureSetup").then((m) => m.captureSetup(capture));
      }
      const open = import.meta.env.DEV ? (import.meta.env.VITE_CAPTURE_OPEN ?? "") : "";
      // `signin` : la fenêtre de connexion ouverte sur l'accueil (captures, sans clic).
      if (open === "signin" && !captureStarted) {
        captureStarted = true;
        void import("./components/account/account").then((m) => m.accountDialogOpen.set(true));
      }
      // `credits:buy[:<montant>]` (achat de crédits) et `share:*` (partage), sans compte ni média.
      if ((open.startsWith("credits:buy") || open.startsWith("share:")) && !captureStarted) {
        captureStarted = true;
        void import("./dev/captureSetup").then((m) => m.captureOpen(open));
      }
      // `project:<chemin>` : ouvre ce projet (migration d'un projet 4 de référence, sans clic).
      if (open.startsWith("project:") && !captureStarted) {
        captureStarted = true;
        void import("./project/files").then((m) => m.openProjectAt(open.slice(8)));
      }
    });
    return () => {
      stopAutosave();
      stopShortcuts();
      stopNativeMenu();
      stopNativeWindow();
      stopMigrationNotices();
      unlisten();
    };
  }, []);

  return (
    <LazyMotion features={domAnimation} strict>
      <MotionConfig reducedMotion="user" transition={{ duration: DUR.base, ease: EASE_OUT }}>
        <TooltipProvider>
          <div className="flex h-full flex-col">
            <TopBar />
            <div className="relative flex min-h-0 flex-1 flex-col">
              <WorkspaceShell />
              <HomeScreen />
            </div>
            <CommandPalette />
            <ExportCelebration />
            <SilenceDialog />
            <PasteAttributesDialog />
            <NewProjectDialog />
            <CompositionDialog />
            <DeleteSequenceDialog />
            <ModelDialog />
            <TranscribeDialog />
            <SettingsWindow />
            <HelpDialogs />
            <PluginsDialog />
            <ResourcesConsentDialog />
            <AccountDialog />
            <BuyCreditsDialog />
            <ShareDialog />
            <FeedbackDialog />
            <AccessDialog />
            <DragGhost />
            <ConsentNotice />
            <QuitDialog />
            <McpActivityStack />
            <UpdateNotice />
            <PastDueNotice />
            <Notices />
            <PickerOverlay />
            <McpGlow />
            <AgentCursor />
          </div>
        </TooltipProvider>
      </MotionConfig>
    </LazyMotion>
  );
}
