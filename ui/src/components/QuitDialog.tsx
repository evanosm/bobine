import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type Job } from "../bindings";
import { tk } from "../i18n";
import { Button } from "./ui/Button";
import { Dialog } from "./ui/Dialog";

/**
 * Confirmation de fermeture (`quit.rs`). Rust ne la déclenche que si un export ou une analyse tourne :
 * le projet, lui, est déjà en copie de secours, donc jamais de question « Enregistrer ? ».
 */
export function QuitDialog() {
  const { t } = useTranslation();
  const [jobs, setJobs] = useState<Job[] | null>(null);
  // Exports en cours ou en attente : la file n'est pas gardée, tous seraient perdus.
  const [exports, setExports] = useState(1);
  useEffect(() => {
    const listening = events.quitBlocked.listen(({ payload }) => {
      setExports(payload.exports);
      setJobs(payload.jobs);
    });
    return () => void listening.then((stop) => stop());
  }, []);
  return (
    <Dialog
      open={jobs !== null}
      onClose={() => setJobs(null)}
      width="sm"
      title={t("quit.title")}
      description={t("quit.hint")}
      actions={
        <>
          <Button variant="ghost" onClick={() => setJobs(null)}>
            {t("quit.stay")}
          </Button>
          <Button variant="primary" onClick={() => void commands.confirmQuit().catch(() => null)}>
            {t("quit.confirm")}
          </Button>
        </>
      }
    >
      <ul className="list-disc pl-5 text-sm text-fg">
        {(jobs ?? []).map((job) => (
          <li key={job}>{tk(`quit.jobs.${job}`, { count: exports })}</li>
        ))}
      </ul>
    </Dialog>
  );
}
