import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { type AiSettings_Serialize as AiSettings, commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { accountErrorText, accountStore, videoAllowed } from "../account/account";
import { aiSettingsStore, mcpStatusStore } from "../ai/agent";
import { Button } from "../ui/Button";
import { CheckIcon, CopyIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { Applied, useApplied } from "./Applied";
import { LibrarySettings } from "./LibrarySettings";

/** Copie un texte dans le presse-papiers, avec un retour visuel. */
function CopyButton({ text }: { text: string }) {
  const { t } = useTranslation();
  const [done, setDone] = useState(false);
  return (
    <Button
      variant="ghost"
      icon={done ? CheckIcon : CopyIcon}
      onClick={() => {
        void navigator.clipboard.writeText(text).then(() => {
          setDone(true);
          setTimeout(() => setDone(false), 1500);
        });
      }}
    >
      {t("aiSettings.copy")}
    </Button>
  );
}

/**
 * Réglages de Bob (ex-fenêtre « Réglages de l'IA », R-1) : validation et dictée, taille du
 * contexte, journal, serveur MCP (comptes autorisés seulement). Plus de fournisseur ni de clé
 * API : l'agent passe par les crédits du compte (2026-11-20). Chaque changement est enregistré
 * dans la foulée et confirmé, comme les autres réglages.
 */
export function BobSettings() {
  const { t } = useTranslation();
  const mcp = useStore(mcpStatusStore);
  const account = useStore(accountStore);
  const mcpAllowed = account?.mcp_allowed === true;
  const video = videoAllowed(account);
  const [draft, setDraft] = useState<AiSettings | null>(null);
  const [saved, flash] = useApplied();

  useEffect(() => {
    void commands.getAiSettings().then(setDraft).catch(reportIpcError);
  }, []);

  if (!draft) return null;

  const change = async (patch: Partial<AiSettings>) => {
    // Les skills se choisissent dans la conversation : garder le choix le plus récent.
    // Pareil pour les bibliothèques, réglées par leur propre section (`LibrarySettings`).
    const latest = aiSettingsStore.get();
    const next = {
      ...draft,
      ...patch,
      skills: latest?.skills ?? draft.skills,
      library_folders: latest?.library_folders ?? draft.library_folders,
    };
    setDraft(next);
    try {
      aiSettingsStore.set(await commands.saveAiSettings(next));
      flash();
    } catch (error) {
      notify("error", `${t("aiSettings.saveFailed")} ${String(error)}`);
    }
  };

  const claudeCode =
    mcp.url && mcp.token
      ? `claude mcp add --transport http bobine ${mcp.url} --header "Authorization: Bearer ${mcp.token}"`
      : null;
  const desktopConfig = JSON.stringify(
    { mcpServers: { bobine: { command: mcp.bridge ?? t("aiSettings.bridgePath") } } },
    null,
    2,
  );

  return (
    <div className="flex flex-col gap-4">
      <section className="flex flex-col gap-1">
        <div className="flex items-center justify-between">
          <h3 className="text-2xs font-semibold text-fg-muted">{t("aiSettings.agent")}</h3>
          <Applied shown={saved} />
        </div>
        <Toggle
          label={t("aiSettings.voiceAutoSend")}
          checked={draft.voice_auto_send}
          onChange={(v) => void change({ voice_auto_send: v })}
        />
        <Toggle
          label={t("aiSettings.voiceDetectLanguage")}
          checked={draft.voice_detect_language}
          onChange={(v) => void change({ voice_detect_language: v })}
        />
        <NumberField
          label={t("aiSettings.contextClips")}
          value={draft.max_context_clips}
          unit={t("aiSettings.clipsUnit")}
          precision={0}
          defaultValue={200}
          min={10}
          max={2000}
          step={10}
          onCommit={(v) => void change({ max_context_clips: Math.round(v) })}
        />
        <Toggle
          label={t("aiSettings.journal")}
          checked={draft.journal}
          onChange={(v) => void change({ journal: v })}
        />
      </section>

      {/* Accord vidéo de Bob (2026-12-01) : donné ou retiré sur le site, l'app le reflète (droit `video` du jeton). */}
      {account?.signed_in && (
        <section className="flex flex-col gap-1 border-t border-border pt-3">
          <Tooltip label={t("aiSettings.videoHint")} side="top">
            <h3 className="self-start text-2xs font-semibold text-fg-muted">
              {t("aiSettings.video")}
            </h3>
          </Tooltip>
          <p className="text-xs text-fg">
            {video ? t("aiSettings.videoOn") : t("aiSettings.videoOff")}
          </p>
          <Button
            variant="ghost"
            className="self-start"
            onClick={() =>
              void commands
                .openPricing("bob_video")
                .catch((error) => notify("error", accountErrorText(error)))
            }
          >
            {t("aiSettings.videoManage")}
          </Button>
        </section>
      )}

      <LibrarySettings />

      {/* Serveur MCP réservé aux comptes dont le jeton porte le droit `mcp` (case `accounts.mcp_access`
        dans Supabase) : caché aux autres. */}
      {mcpAllowed && (
        <section className="flex flex-col gap-1 border-t border-border pt-3">
          <Tooltip label={t("aiSettings.mcpHint")} side="top">
            <h3 className="self-start text-2xs font-semibold text-fg-muted">
              {t("aiSettings.mcp")}
            </h3>
          </Tooltip>
          <Toggle
            label={t("aiSettings.mcpEnable")}
            checked={draft.mcp_enabled}
            onChange={(v) => void change({ mcp_enabled: v })}
          />
          <NumberField
            label={t("aiSettings.mcpPort")}
            value={draft.mcp_port}
            unit=""
            precision={0}
            defaultValue={47615}
            min={1024}
            max={65535}
            onCommit={(v) => void change({ mcp_port: Math.round(v) })}
          />
          {mcp.error && (
            <p className="text-2xs text-danger">{t("aiSettings.mcpError", { error: mcp.error })}</p>
          )}
          {mcp.running && claudeCode && (
            <div className="flex flex-col gap-2 rounded-md bg-bg p-2 text-2xs text-fg-muted">
              <span>
                {mcp.client
                  ? t("aiSettings.mcpConnected", { client: mcp.client })
                  : t("aiSettings.mcpWaiting", { url: mcp.url })}
              </span>
              <span>{t("aiSettings.claudeCode")}</span>
              <div className="flex items-start gap-1">
                <code className="min-w-0 flex-1 break-all text-fg">{claudeCode}</code>
                <CopyButton text={claudeCode} />
              </div>
              <span>{t("aiSettings.claudeDesktop")}</span>
              <div className="flex items-start gap-1">
                <pre className="min-w-0 flex-1 overflow-x-auto text-fg">{desktopConfig}</pre>
                <CopyButton text={desktopConfig} />
              </div>
            </div>
          )}
        </section>
      )}
    </div>
  );
}
