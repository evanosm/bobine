import { events, type Removed } from "../bindings";
import i18n from "../i18n";
import { notify } from "../lib/notifications";
import { listenSafe } from "../lib/tauriEvent";

/** « suivi de mouvement (2), effets (5) » : ce que la migration a retiré, avec les nombres. */
export function removedSummary(removed: Removed[]): string {
  return removed
    .map((r) => `${i18n.t(`removed.${r.domain}`, { defaultValue: r.domain })} (${r.count})`)
    .join(", ");
}

/** À l'ouverture d'un projet d'un ancien format, dit ce qui a été retiré. Rend le désabonnement. */
export function startMigrationNotices(): () => void {
  return listenSafe(() =>
    events.projectMigrated.listen(({ payload }) => {
      if (payload.removed.length === 0) return;
      notify("info", i18n.t("file.migrated", { list: removedSummary(payload.removed) }));
    }),
  );
}
