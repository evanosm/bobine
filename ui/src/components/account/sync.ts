import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { track } from "../../lib/track";
import { proposalResolvedStore } from "../../project/proposal";
import { agentStore } from "../ai/agent";
import { agentAccess, canBuyPack } from "../ai/agentAccess";
import { exportStatusStore } from "../export/exportStore";
import {
  accountStore,
  loadAccount,
  loadConsent,
  loadUsage,
  openPricing,
  refreshCredits,
  rememberForSplash,
  usageStore,
} from "./account";
import { type ConversionNotice, conversionNotices, loadSeen, saveSeen } from "./conversion";

const FOCUS_REFRESH_MS = 30_000;

let started = false;

/**
 * Au lancement : état du compte (puis renouvellement réseau en arrière-plan), consentement de
 * mesure, et les événements de mesure qui ne dépendent d'aucun écran (export, propositions,
 * étapes de la découverte). Les autres (projet créé, médias importés, quota) sont émis là où
 * ils se produisent. Rust ignore tout événement tant que l'utilisateur n'a pas dit oui.
 */
export function startAccountSync(): void {
  if (started) return;
  started = true;
  accountStore.subscribe(() => rememberForSplash(accountStore.get()));
  void loadAccount(false)
    .then(() => loadAccount(true))
    .then(loadUsage);
  void loadConsent();
  startConversionNotices();

  // Retour dans l'app (après un achat dans le navigateur, le plus souvent) : droits et compteurs
  // relus, au plus une fois toutes les 30 s. L'agent est utilisable sans relancer l'app.
  let lastFocusRefresh = 0;
  window.addEventListener("focus", () => {
    const now = Date.now();
    if (!accountStore.get()?.signed_in || now - lastFocusRefresh < FOCUS_REFRESH_MS) return;
    lastFocusRefresh = now;
    void refreshCredits();
  });

  // Fin d'une demande à l'agent : le compteur de demandes restantes suit.
  let running = agentStore.get().running;
  agentStore.subscribe(() => {
    const next = agentStore.get().running;
    if (running && !next && agentAccess() === "credits") void loadUsage();
    running = next;
  });

  let exporting = false;
  exportStatusStore.subscribe(() => {
    const status = exportStatusStore.get();
    const done = status?.state === "done";
    if (status?.state === "done" && !exporting)
      track("export_done", { seconds: Math.round(status.seconds ?? 0) });
    exporting = done;
  });

  let resolved = proposalResolvedStore.get().n;
  proposalResolvedStore.subscribe(() => {
    const { n, applied } = proposalResolvedStore.get();
    if (n === resolved) return;
    resolved = n;
    track(applied ? "proposal_applied" : "proposal_undone");
  });
}

function showNotice(notice: ConversionNotice): void {
  const plans = { label: tk("account.seePlans"), run: () => void openPricing("notice") };
  switch (notice.kind) {
    case "quota80": {
      track("paywall_shown", { source: "quota_80" });
      const action = canBuyPack()
        ? { label: tk("account.buyPack"), run: () => void openPricing("notice", "packs") }
        : plans;
      notify("info", tk("account.notices.quota80", { count: notice.left }), action);
      return;
    }
    case "quota0": {
      track("paywall_shown", { source: "quota_0" });
      const action = canBuyPack()
        ? { label: tk("account.buyPack"), run: () => void openPricing("notice", "packs") }
        : plans;
      notify("info", tk("account.notices.quota0"), action);
      return;
    }
    case "trialStart":
      notify("info", tk("account.notices.trialStart"));
      return;
    case "trialEnd":
      notify("info", tk("account.notices.trialEnd"), plans);
      return;
  }
}

/** Compteurs lus ou relus : les messages dus s'affichent, une seule fois chacun. */
function announceFrom(usage: Usage): void {
  const result = conversionNotices(usage, loadSeen(), Date.now());
  for (const notice of result.notices) showNotice(notice);
  saveSeen(result.seen);
}

function startConversionNotices(): void {
  usageStore.subscribe(() => {
    const state = usageStore.get();
    if (state.state !== "ready") return;
    announceFrom(state.usage);
  });
}
