import { AnimatePresence, m } from "motion/react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { type CrashNotice as CrashNoticeData, commands } from "../../bindings";
import { createStore, useStore } from "../../lib/store";
import { type RecoveryEntry, recoveryApi } from "../../project/autosave";
import { confirmDiscard, openRecovery } from "../../project/files";
import { pref } from "../../settings/prefs";
import { DUR, EASE_OUT } from "../../styles/motion";
import { Button } from "../ui/Button";
import { ClockIcon } from "../ui/icons";

/**
 * « Reprendre ton travail » : les copies de secours laissées par un arrêt brutal (sauvegarde
 * automatique, `recovery.rs`). Rouvrir remet le projet tel qu'il était, encore « modifié » ;
 * Ignorer jette la copie. Chaque carte apparaît et part en fondu court (transform, opacity).
 */
const recoveriesStore = createStore<RecoveryEntry[]>([]);

export function RecoveryCards() {
  const { t, i18n } = useTranslation();
  const entries = useStore(recoveriesStore);
  useEffect(() => {
    void recoveryApi
      .list(pref("general.recoveryDays"))
      .then((list) => recoveriesStore.set(list))
      .catch(() => recoveriesStore.set([]));
  }, []);
  if (entries.length === 0) return null;
  const when = new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium", timeStyle: "short" });
  return (
    <section aria-label={t("home.recoveryTitle")} className="flex flex-col gap-3">
      <div className="flex flex-col gap-0.5">
        <h2 className="text-md font-semibold">{t("home.recoveryTitle")}</h2>
        <p className="text-2xs text-fg-muted">{t("home.recoveryHint")}</p>
      </div>
      <ul className="flex flex-col gap-2">
        <AnimatePresence initial={false}>
          {entries.map((entry) => (
            <m.li
              key={entry.key}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4, transition: { duration: DUR.fast, ease: EASE_OUT } }}
              transition={{ duration: DUR.base, ease: EASE_OUT }}
            >
              <RecoveryCard entry={entry} date={when.format(new Date(entry.saved_at * 1000))} />
            </m.li>
          ))}
        </AnimatePresence>
      </ul>
    </section>
  );
}

function RecoveryCard({ entry, date }: { entry: RecoveryEntry; date: string }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const remove = () =>
    recoveriesStore.set((list) => list.filter((other) => other.key !== entry.key));
  const reopen = async () => {
    if (busy || !(await confirmDiscard())) return;
    setBusy(true);
    // Succès : l'accueil se ferme. Échec : la carte reste, prête pour un autre essai.
    if (!(await openRecovery(entry.key))) setBusy(false);
  };
  const ignore = async () => {
    setBusy(true);
    await recoveryApi.discard(entry.key).catch(() => null);
    remove();
  };
  return (
    <div className="flex items-center gap-3 rounded-(--radius-panel) bg-surface-raised p-3 shadow-[var(--shadow-control)]">
      <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-accent-solid text-accent-fg">
        <ClockIcon size={16} aria-hidden />
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-sm font-semibold text-fg">
          {entry.name ?? t("home.recoveryUntitled")}
        </span>
        <span className="tabular text-2xs text-fg-muted">{t("home.recoveryAt", { date })}</span>
      </span>
      <Button variant="ghost" disabled={busy} onClick={() => void ignore()}>
        {t("home.recoveryIgnore")}
      </Button>
      <Button variant="primary" disabled={busy} onClick={() => void reopen()}>
        {busy ? t("home.recoveryOpening") : t("home.recoveryOpen")}
      </Button>
    </div>
  );
}

/**
 * Rapport du dernier plantage (`crash.rs`). Il reste sur l'ordinateur ; « Envoyer » n'est proposé
 * que si la mesure est acceptée, et ne part ni message ni chemin (version, système, module, ligne).
 */
export function CrashNotice() {
  const { t } = useTranslation();
  const [notice, setNotice] = useState<CrashNoticeData | null>(null);
  const [canSend, setCanSend] = useState(false);
  useEffect(() => {
    void commands
      .getCrashNotice()
      .then(setNotice)
      .catch(() => setNotice(null));
    void commands
      .getTelemetryConsent()
      .then((consent) => setCanSend(consent === true))
      .catch(() => setCanSend(false));
  }, []);
  if (!notice) return null;
  const close = (send: boolean) => {
    void commands.resolveCrash(send).catch(() => null);
    setNotice(null);
  };
  return (
    <section
      aria-label={t("home.crashTitle")}
      className="flex items-center gap-3 rounded-(--radius-panel) bg-surface-raised p-3 shadow-[var(--shadow-control)]"
    >
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-sm font-semibold text-fg">{t("home.crashTitle")}</span>
        <span className="text-2xs text-fg-muted">{t("home.crashHint")}</span>
      </span>
      <Button variant="ghost" onClick={() => close(false)}>
        {t("home.crashIgnore")}
      </Button>
      {canSend && (
        <Button variant="primary" onClick={() => close(true)}>
          {t("home.crashSend")}
        </Button>
      )}
    </section>
  );
}
