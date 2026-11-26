import {
  commands,
  events,
  type InstallFailure,
  type UpdateSettings_Serialize as UpdateSettings,
  type UpdateState,
} from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { rememberUpdate } from "../home/recents";

/**
 * Mises à jour (knowledge/07) côté UI : une notification discrète, jamais de dialog bloquant.
 * Rust vérifie, télécharge et vérifie la signature ; l'UI propose « Installer et redémarrer »,
 * « Plus tard » ou « Ignorer cette version ». Rien ne redémarre sans clic.
 */

export const updateStore = createStore<{ state: UpdateState; hidden: boolean }>({
  state: { state: "idle" },
  hidden: false,
});
/** La notification de mise à jour est à l'écran (les messages éphémères se décalent alors). */
export function updateNoticeShown({ state, hidden }: { state: UpdateState; hidden: boolean }) {
  return !hidden && (state.state === "downloading" || state.state === "ready");
}

export const updateSettingsStore = createStore<UpdateSettings>({
  auto_check: true,
  channel: "stable",
  ignored_version: null,
});

let started = false;

export function startUpdateSync(): void {
  if (started) return;
  started = true;
  void commands
    .getUpdateStatus()
    .then((state) => updateStore.set({ state, hidden: false }))
    .catch(reportIpcError);
  void commands
    .getUpdateSettings()
    .then((s) => updateSettingsStore.set(s))
    .catch(reportIpcError);
  void events.updateStatus.listen(({ payload }) => {
    // « Plus tard » masque la notification pendant l'étape en cours ; elle revient à l'étape
    // suivante (téléchargement terminé : on peut enfin installer) ou sur demande.
    const previous = updateStore.get();
    const hidden =
      previous.hidden && !payload.manual && payload.state.state === previous.state.state;
    updateStore.set({ state: payload.state, hidden });
    if (!payload.manual) return;
    if (payload.state.state === "up_to_date") notify("ok", i18n.t("updates.upToDate"));
    if (payload.state.state === "failed")
      notify("error", i18n.t("updates.checkFailed", { detail: payload.state.message }));
  });
}

export function checkForUpdates(): void {
  updateStore.set((s) => ({ ...s, hidden: false }));
  void commands.checkForUpdates().catch(reportIpcError);
}

export async function toggleAutoCheck(): Promise<void> {
  const next = { ...updateSettingsStore.get(), auto_check: !updateSettingsStore.get().auto_check };
  updateSettingsStore.set(next);
  try {
    await commands.saveUpdateSettings(next);
  } catch (error) {
    notify("error", `${i18n.t("updates.settingsFailed")} ${String(error)}`);
  }
}

/** Canal bêta (V10) : versions de test en avance, plus les stables. Vérifie tout de suite. */
export async function toggleBetaChannel(): Promise<void> {
  const current = updateSettingsStore.get();
  const next = { ...current, channel: current.channel === "beta" ? "stable" : "beta" };
  updateSettingsStore.set(next);
  try {
    await commands.saveUpdateSettings(next);
    if (next.channel === "beta") void commands.checkForUpdates().catch(reportIpcError);
  } catch (error) {
    notify("error", `${i18n.t("updates.settingsFailed")} ${String(error)}`);
  }
}

export function later(): void {
  updateStore.set((s) => ({ ...s, hidden: true }));
}

export async function ignoreVersion(version: string): Promise<void> {
  updateSettingsStore.set((s) => ({ ...s, ignored_version: version }));
  await commands.ignoreUpdate(version);
}

function isFailure(error: unknown): error is InstallFailure {
  return typeof error === "object" && error !== null && "code" in error;
}

/** « Installer et redémarrer » : Rust enregistre le projet, installe et relance l'app. */
export async function installUpdate(): Promise<void> {
  // « Nouveautés » (V1) : les notes de cette version seront montrées sur l'écran d'accueil.
  const state = updateStore.get().state;
  if (state.state === "ready") await rememberUpdate(state.version, state.notes ?? null);
  try {
    await commands.installUpdate();
  } catch (error) {
    if (isFailure(error))
      notify("error", tk(`updates.errors.${error.code}`, { detail: error.detail }));
    else notify("error", String(error));
  }
}
