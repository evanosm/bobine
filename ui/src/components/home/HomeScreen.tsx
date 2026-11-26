import * as ContextMenu from "@radix-ui/react-context-menu";
import { getVersion } from "@tauri-apps/api/app";
import { m } from "motion/react";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatCombo, shortcutFor } from "../../actions/shortcuts";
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
import { FilmStripArt } from "../brand/FilmStripArt";
import { formatDuration } from "../export/exportStore";
import { Button } from "../ui/Button";
import {
  CloseIcon,
  FilmIcon,
  FolderOpenIcon,
  type Icon,
  InfoIcon,
  MoreIcon,
  PlusIcon,
} from "../ui/icons";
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
  const starters = (
    <nav aria-label={t("home.startTitle")} className="grid grid-cols-1 gap-1 @2xl:grid-cols-2">
      <HomeAction
        icon={PlusIcon}
        primary
        label={t("home.newProject")}
        hint={t("home.newProjectHint")}
        actionId="file.new"
        onClick={() => void askNewProject()}
      />
      <HomeAction
        icon={FolderOpenIcon}
        label={t("home.open")}
        actionId="file.open"
        onClick={() => void openProjectDialog()}
      />
    </nav>
  );

  return (
    <m.section
      aria-label={t("home.title")}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      transition={{ duration: DUR.base, ease: EASE_OUT }}
      // Toute la fenêtre reçoit les fichiers déposés (App.tsx), pas seulement la zone de dépôt.
      className="@container absolute inset-0 z-40 flex bg-bg p-(--spacing-gutter)"
    >
      <div className="relative flex min-w-0 flex-1 flex-col overflow-hidden rounded-(--radius-panel) bg-surface shadow-[var(--shadow-inset)]">
        {/* La pellicule de la marque en fond, fixée au bas du panneau (elle ne défile pas avec le contenu), grande
            (jamais moins de 1180 px, centrée) et descendue : elle déborde du bas, coupée par le panneau. */}
        <FilmStripArt className="absolute bottom-0 left-1/2 w-[108%] min-w-[1180px] -translate-x-1/2 translate-y-[48%]" />
        <div className="relative flex min-h-0 flex-1 flex-col overflow-y-auto">
          <div className="relative mx-auto flex w-full max-w-4xl flex-1 flex-col gap-8 px-8 pt-10 pb-8">
            <header className="flex items-start gap-3">
              <Greeting version={version} last={recents.projects[0]} />
              <div className="flex-1" />
              {canReturn && (
                <Button variant="ghost" icon={CloseIcon} onClick={() => homeStore.set(false)}>
                  {t("home.back")}
                </Button>
              )}
            </header>

            <WhatsNew />

            <CrashNotice />
            <RecoveryCards />

            {hasRecents ? (
              <>
                <section aria-label={t("home.recents")} className="flex flex-col gap-3">
                  <h2 className="text-md font-semibold">{t("home.recents")}</h2>
                  <ul className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-x-4 gap-y-5">
                    {recents.projects.map((recent) => (
                      <RecentCard key={recent.path} recent={recent} />
                    ))}
                  </ul>
                </section>
                <section className="flex flex-col gap-2">
                  <h2 className="text-md font-semibold">{t("home.startTitle")}</h2>
                  {starters}
                </section>
                <DropZone compact />
              </>
            ) : (
              // Premier lancement : une vraie zone de dépôt, puis les départs.
              <>
                <DropZone />
                {starters}
              </>
            )}
          </div>
        </div>
      </div>
    </m.section>
  );
}

/**
 * Titre de l'accueil, comme l'amorce d'une bobine : numéro de bord (version, date), puis
 * « Bon retour, Evan. » (« Bienvenue » au premier lancement), révélé ligne par ligne au passage
 * d'une tête de lecture, le prénom dans la couleur de la marque. Dessous, de quoi reprendre le
 * dernier montage d'un clic. Prénom : celui du compte, sinon lu dans l'adresse ; sans compte, pas
 * de prénom. Mouvement réduit : `MotionConfig` (App.tsx) coupe les déplacements, le texte est là.
 */
function Greeting({ version, last }: { version: string | null; last: RecentProject | undefined }) {
  const { t, i18n } = useTranslation();
  const name = firstNameOf(useStore(accountStore));
  const lead = last ? t("home.welcomeBack") : t("home.welcome");
  const today = new Intl.DateTimeFormat(i18n.language, {
    weekday: "long",
    day: "numeric",
    month: "long",
  }).format(new Date());
  const resume = async () => {
    if (last && (await confirmDiscard())) await openProjectAt(last.path);
  };
  return (
    <div className="home-greeting flex min-w-0 flex-col gap-4">
      <p className="edge-num flex items-center gap-2">
        <img src="/bobine-logo-gradient.svg" alt="" className="h-4 w-4" draggable={false} />
        <span>{version ? t("home.version", { version }) : t("app.name")}</span>
        <span aria-hidden>·</span>
        <span>{today}</span>
      </p>
      <h1 className="relative text-[clamp(2.25rem,5cqi,3.25rem)] leading-[1.02] font-bold tracking-[-0.035em]">
        <RevealLine index={0}>{name ? `${lead},` : `${lead}.`}</RevealLine>
        {name && (
          <RevealLine index={1}>
            <span className="text-accent">{name}</span>.
          </RevealLine>
        )}
        {/* Tête de lecture : traverse le titre une fois, puis s'efface. */}
        <span aria-hidden className="pointer-events-none absolute inset-0 overflow-hidden">
          <m.span
            className="absolute inset-y-0 left-0 w-full border-r-2 border-accent"
            initial={{ x: "-100%", opacity: 1 }}
            animate={{ x: "0%", opacity: 0 }}
            transition={{
              x: { duration: DUR.reveal, ease: EASE_OUT },
              opacity: { duration: DUR.slow, delay: DUR.reveal, ease: EASE_OUT },
            }}
          />
        </span>
      </h1>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <p className="text-md text-fg-muted">
          {last ? t("home.lastEdit", { name: last.name }) : t("home.greetingHint")}
        </p>
        {last && (
          <Button variant="secondary" onClick={() => void resume()}>
            {t("home.resume")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Une ligne du titre, montée sous son masque l'une après l'autre (transform seul). */
function RevealLine({ index, children }: { index: number; children: ReactNode }) {
  return (
    <span className="block overflow-hidden pb-[0.08em]">
      <m.span
        className="block"
        initial={{ y: "110%" }}
        animate={{ y: "0%" }}
        transition={{ duration: DUR.reveal, delay: 0.08 + index * 0.1, ease: EASE_OUT }}
      >
        {children}
      </m.span>
    </span>
  );
}

/** Zone de dépôt : grande au premier lancement, en bandeau quand des projets attendent au-dessus. */
function DropZone({ compact = false }: { compact?: boolean }) {
  const choose = () => void pickMediaPaths().then(startFromFiles);
  const { t } = useTranslation();
  if (compact) {
    return (
      <div className="flex flex-col items-center gap-1 rounded-(--radius-panel) border border-dashed border-border-strong px-6 py-6 text-center">
        <p className="text-sm font-medium text-fg">{t("home.dropTitle")}</p>
        <p className="text-2xs text-fg-muted">{t("home.dropHint")}</p>
        <Button variant="secondary" icon={FolderOpenIcon} onClick={choose}>
          {t("home.chooseFiles")}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex w-full flex-col items-center gap-3 rounded-(--radius-panel) border border-dashed border-border-strong px-8 py-12 text-center">
      <GhostTimeline />
      <p className="text-2xl font-semibold tracking-tight text-fg">{t("home.dropTitle")}</p>
      <p className="max-w-md text-sm text-fg-muted">{t("home.dropHint")}</p>
      <Button variant="primary" icon={FolderOpenIcon} onClick={choose}>
        {t("home.chooseFiles")}
      </Button>
    </div>
  );
}

/** Pistes vides en filigrane (départ, largeur en %) : montre où iront les vidéos déposées. */
const GHOST_ROWS = [
  [
    [0, 34],
    [35, 22],
    [58, 30],
  ],
  [[12, 40]],
  [
    [0, 57],
    [58, 30],
  ],
];

function GhostTimeline() {
  return (
    <div aria-hidden className="relative mb-8 flex w-full max-w-xl flex-col gap-1.5">
      {GHOST_ROWS.map((row, i) => (
        <div key={row.flat().join("-")} className="relative h-9 rounded-sm bg-hover/40">
          {row.map(([start, width]) => (
            <span
              key={start}
              className={`absolute inset-y-0 rounded-sm shadow-[var(--shadow-inset)] ${
                i === 2 ? "bg-hover/70" : "bg-hover"
              }`}
              style={{ left: `${start}%`, width: `${width}%` }}
            />
          ))}
        </div>
      ))}
      <span className="absolute -inset-y-2 left-[46%] w-px bg-accent/70" />
    </div>
  );
}

/** Ligne d'action de l'accueil : pastille d'icône, libellé, explication courte facultative, raccourci. */
function HomeAction({
  icon: Glyph,
  label,
  hint,
  actionId,
  primary = false,
  onClick,
}: {
  icon: Icon;
  label: string;
  hint?: string;
  actionId: string;
  primary?: boolean;
  onClick: () => void;
}) {
  const combo = shortcutFor(actionId);
  return (
    <button
      type="button"
      onClick={onClick}
      className="press flex items-center gap-3 rounded-lg p-2 text-left transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover"
    >
      <span
        className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-md ${
          primary
            ? "bg-accent-solid text-accent-fg shadow-[var(--shadow-primary)]"
            : "bg-surface-raised text-fg shadow-[var(--shadow-control)]"
        }`}
      >
        <Glyph size={18} aria-hidden />
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-sm font-semibold text-fg">{label}</span>
        {hint && <span className="truncate text-2xs text-fg-muted">{hint}</span>}
      </span>
      {combo && <kbd className="kbd">{formatCombo(combo)}</kbd>}
    </button>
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
    <li className="group relative">
      <ContextMenu.Root>
        <ContextMenu.Trigger asChild>
          <button
            type="button"
            onClick={async () => {
              if (await confirmDiscard()) setFailed(!(await openProjectAt(recent.path)));
            }}
            title={recent.path}
            className={`press flex w-full flex-col gap-2 rounded-md p-1.5 text-left hover:bg-surface-raised ${
              failed ? "opacity-60" : ""
            }`}
          >
            {recent.thumbnail ? (
              <img
                src={recent.thumbnail}
                alt=""
                className="aspect-video w-full rounded-sm bg-black object-contain"
                draggable={false}
              />
            ) : (
              <span className="flex aspect-video w-full items-center justify-center rounded-sm bg-surface">
                <FilmIcon size={24} className="text-fg-subtle" aria-hidden />
              </span>
            )}
            <span className="flex flex-col gap-0.5 px-0.5">
              <span className="truncate text-sm font-medium text-fg">{recent.name}</span>
              {failed ? (
                <span className="truncate text-2xs text-danger">{t("home.openFailedCard")}</span>
              ) : (
                <span className="tabular truncate text-2xs text-fg-muted">
                  {[date, formatDuration(recent.durationSeconds), format]
                    .filter(Boolean)
                    .join(" · ")}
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
