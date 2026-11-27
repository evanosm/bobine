import * as ContextMenu from "@radix-ui/react-context-menu";
import { getVersion } from "@tauri-apps/api/app";
import { m } from "motion/react";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "../../bindings";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { formatRate, sizeLabel } from "../../project/compositions";
import {
  askNewProject,
  confirmDiscard,
  homeStore,
  openProjectAt,
  openProjectDialog,
  projectOpenedStore,
  startFromFiles,
} from "../../project/files";
import { pickMediaPaths } from "../../project/importFiles";
import { DUR, EASE_OUT } from "../../styles/motion";
import { accountStore, firstNameOf } from "../account/account";
import { formatDuration } from "../export/exportStore";
import { Button } from "../ui/Button";
import { CloseIcon, FilmIcon, FolderOpenIcon, InfoIcon, MoreIcon, PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../ui/Menu";
import { CrashNotice, RecoveryCards } from "./RecoveryCards";
import {
  dismissWhatsNew,
  forgetProject,
  loadRecents,
  type RecentProject,
  recentsStore,
} from "./recents";

/**
 * Écran d'accueil (V1, knowledge/12), DANS la fenêtre principale : une grande zone de dépôt
 * avec trois actions (Nouveau projet, Ouvrir, Projet d'exemple de la découverte V9), les projets
 * récents en vignettes, et « Nouveautés » seulement après une mise à jour. Accessible à tout
 * moment (menu Fichier, palette), comme le bouton Home de Resolve.
 */
export function HomeScreen() {
  const open = useStore(homeStore);
  useEffect(() => {
    void loadRecents();
  }, []);
  if (!open) return null;
  return <Home />;
}

function Home() {
  const { t } = useTranslation();
  const recents = useStore(recentsStore);
  // Un projet a été créé ou ouvert (accueil rouvert depuis le menu) : on peut y revenir.
  const canReturn = useStore(projectOpenedStore);
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    void getVersion()
      .then(setVersion)
      .catch(() => setVersion(null));
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && canReturn && !document.querySelector("[role=dialog]")) {
        // Échap a servi : pas aussi `edit.deselect` sur le projet (audit shell-5).
        e.preventDefault();
        homeStore.set(false);
      }
    };
    // En capture : passe avant les raccourcis globaux (`startShortcuts`).
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [canReturn]);
  const hasRecents = recents.projects.length > 0;
  const choose = () => void pickMediaPaths().then(startFromFiles);

  return (
    <m.section
      aria-label={t("home.title")}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      transition={{ duration: DUR.base, ease: EASE_OUT }}
      // Toute la fenêtre reçoit les fichiers déposés (App.tsx), pas seulement la scène.
      className="@container absolute inset-0 z-40 flex flex-col bg-bg"
    >
      {/* Scène vide (2026-11-27) : l'accueil est la fenêtre de montage sans projet, la scène au
        centre là où l'image apparaîtra, les projets récents à la place de la bande. */}
      <div className="relative flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-10 pt-4 pb-6">
        {canReturn && (
          <div className="absolute top-3 right-4">
            <Button variant="ghost" icon={CloseIcon} onClick={() => homeStore.set(false)}>
              {t("home.back")}
            </Button>
          </div>
        )}
        <div className="flex w-full max-w-[60rem] flex-1 flex-col justify-center gap-4">
          <WhatsNew />
          <CrashNotice />
          <RecoveryCards />
          <div className="flex aspect-video max-h-full w-full flex-col items-center justify-center gap-6 rounded-xl bg-surface/60 px-8 text-center shadow-[inset_0_0_0_1px_var(--color-border)]">
            <span className="flex h-16 w-16 items-center justify-center rounded-[20px] bg-surface-raised text-fg shadow-[var(--shadow-control)]">
              <FilmIcon size={28} aria-hidden />
            </span>
            <Greeting />
            <div className="flex flex-wrap items-center justify-center gap-2">
              <Button variant="primary" size="lg" icon={FolderOpenIcon} onClick={choose}>
                {t("home.chooseFiles")}
              </Button>
              <Button
                variant="secondary"
                size="lg"
                icon={PlusIcon}
                onClick={() => void askNewProject()}
              >
                {t("home.newProject")}
              </Button>
              <Button variant="ghost" size="lg" onClick={() => void openProjectDialog()}>
                {t("home.open")}
              </Button>
            </div>
          </div>
          <p className="edge-num self-center text-fg-subtle">
            {version ? t("home.version", { version }) : t("app.name")}
          </p>
        </div>
      </div>
      {hasRecents && (
        <section
          aria-label={t("home.recents")}
          className="flex shrink-0 flex-col gap-3 border-t border-border bg-surface px-6 pt-4 pb-5"
        >
          <h2 className="flex items-baseline gap-2 text-base font-semibold">
            {t("home.recents")}
            <span className="tabular text-2xs font-normal text-fg-subtle">
              {recents.projects.length}
            </span>
          </h2>
          <ul className="flex gap-4 overflow-x-auto pb-1 [scrollbar-width:thin]">
            {recents.projects.map((recent) => (
              <RecentCard key={recent.path} recent={recent} />
            ))}
          </ul>
        </section>
      )}
    </m.section>
  );
}

/**
 * Titre de la scène vide : « Bon retour, Evan. » (« Bienvenue » au premier lancement), révélé
 * ligne par ligne, le prénom dans la couleur de la marque, puis l'invitation à déposer. Prénom :
 * celui du compte, sinon lu dans l'adresse ; sans compte, pas de prénom. Mouvement réduit :
 * `MotionConfig` (App.tsx) coupe les déplacements, le texte est là.
 */
function Greeting() {
  const { t } = useTranslation();
  const name = firstNameOf(useStore(accountStore));
  const recents = useStore(recentsStore);
  const lead = recents.projects.length > 0 ? t("home.welcomeBack") : t("home.welcome");
  return (
    <div className="home-greeting flex flex-col items-center gap-2">
      <h1 className="text-[clamp(1.75rem,3.6cqi,2.5rem)] leading-[1.05] font-bold tracking-[-0.03em]">
        <RevealLine index={0}>
          {name ? (
            <>
              {lead}, <span className="text-accent">{name}</span>.
            </>
          ) : (
            `${lead}.`
          )}
        </RevealLine>
      </h1>
      <p className="text-md text-fg-muted">{t("home.dropTitle")}</p>
    </div>
  );
}

/** Une ligne du titre, montée sous son masque (transform seul, ease-out). */
function RevealLine({ index, children }: { index: number; children: ReactNode }) {
  return (
    <span className="block overflow-hidden pb-[0.08em]">
      <m.span
        className="block"
        initial={{ y: "110%" }}
        animate={{ y: "0%" }}
        transition={{ duration: DUR.slow, delay: 0.06 + index * 0.08, ease: EASE_OUT }}
      >
        {children}
      </m.span>
    </span>
  );
}

function RecentCard({ recent }: { recent: RecentProject }) {
  const { t, i18n } = useTranslation();
  const date = new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium" }).format(
    new Date(recent.openedAt),
  );
  const format =
    recent.width > 0
      ? `${sizeLabel(recent.width, recent.height)} · ${t("composition.fpsShort", { fps: formatRate(recent.fps, i18n.language) })}`
      : "";
  // Ouverture ratée (fichier déplacé, supprimé ou illisible) : la carte le dit et propose de la retirer.
  const [failed, setFailed] = useState(false);
  const reveal = () =>
    void commands.revealInFolder(recent.path).catch(() => notify("error", t("home.missingFile")));
  const forget = () => void forgetProject(recent.path);
  return (
    <li className="group relative w-60 shrink-0">
      <ContextMenu.Root>
        <ContextMenu.Trigger asChild>
          <button
            type="button"
            onClick={async () => {
              if (await confirmDiscard()) setFailed(!(await openProjectAt(recent.path)));
            }}
            // Date et format au survol : une seule ligne sous la vignette (plus de légende grise).
            title={[recent.path, date, format].filter(Boolean).join("\n")}
            className={`press flex w-full flex-col gap-2 rounded-xl text-left ${failed ? "opacity-60" : ""}`}
          >
            {recent.thumbnail ? (
              <img
                src={recent.thumbnail}
                alt=""
                className="aspect-video w-full rounded-lg bg-black object-cover transition-opacity duration-(--dur-fast) ease-(--ease-out) group-hover:opacity-90"
                draggable={false}
              />
            ) : (
              <span className="flex aspect-video w-full items-center justify-center rounded-lg bg-surface-raised">
                <FilmIcon size={24} className="text-fg-subtle" aria-hidden />
              </span>
            )}
            <span className="flex items-baseline gap-2 px-0.5">
              <span className="min-w-0 flex-1 truncate text-sm font-medium text-fg">
                {recent.name}
              </span>
              {failed ? (
                <span className="shrink-0 text-2xs text-danger">{t("home.openFailedCard")}</span>
              ) : (
                <span className="tabular shrink-0 font-mono text-2xs text-fg-muted">
                  {formatDuration(recent.durationSeconds)}
                </span>
              )}
            </span>
          </button>
        </ContextMenu.Trigger>
        <ContextMenu.Portal>
          <ContextMenu.Content className="float-in z-50 min-w-48 rounded-lg bg-overlay/95 p-1 text-sm shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150">
            <ContextMenu.Item
              className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
              onSelect={reveal}
            >
              {t("home.reveal")}
            </ContextMenu.Item>
            <ContextMenu.Item
              className="flex h-7 items-center rounded-md px-2 outline-none data-[highlighted]:bg-pressed"
              onSelect={forget}
            >
              {t("home.forget")}
            </ContextMenu.Item>
          </ContextMenu.Content>
        </ContextMenu.Portal>
      </ContextMenu.Root>
      {/* Le même menu sans clic droit : visible au survol et au focus clavier. */}
      <Menu>
        <MenuTrigger asChild>
          <button
            type="button"
            aria-label={t("home.moreOptions", { name: recent.name })}
            className="absolute top-3 right-3 flex h-6 w-6 items-center justify-center rounded-md bg-overlay/90 text-fg-muted opacity-0 shadow-[var(--shadow-control)] transition-opacity duration-(--dur-fast) ease-(--ease-out) group-hover:opacity-100 hover:text-fg focus-visible:opacity-100 data-[state=open]:opacity-100"
          >
            <MoreIcon size={16} aria-hidden />
          </button>
        </MenuTrigger>
        <MenuContent align="end">
          <MenuItem onSelect={reveal}>{t("home.reveal")}</MenuItem>
          <MenuItem onSelect={forget}>{t("home.forget")}</MenuItem>
        </MenuContent>
      </Menu>
      {failed && (
        <Button variant="ghost" className="mt-1 ml-1" onClick={forget}>
          {t("home.forget")}
        </Button>
      )}
    </li>
  );
}

/** « Nouveautés » : seulement après une mise à jour, discret, refermable. */
function WhatsNew() {
  const { t } = useTranslation();
  const { whatsNew } = useStore(recentsStore);
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    void getVersion()
      .then(setVersion)
      .catch(() => setVersion(null));
  }, []);
  if (!whatsNew || whatsNew.version !== version) return null;
  return (
    <aside className="flex items-start gap-3 rounded-md bg-surface px-4 py-3 text-sm">
      <InfoIcon size={16} className="mt-0.5 shrink-0 text-fg-muted" aria-hidden />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p className="font-medium text-fg">{t("home.whatsNew", { version: whatsNew.version })}</p>
        {whatsNew.notes && (
          <p className="selectable line-clamp-4 whitespace-pre-line text-fg-muted">
            {whatsNew.notes}
          </p>
        )}
      </div>
      <button
        type="button"
        aria-label={t("dialogs.close")}
        onClick={() => void dismissWhatsNew()}
        className="text-fg-muted hover:text-fg"
      >
        <CloseIcon size={14} aria-hidden />
      </button>
    </aside>
  );
}
