import { type ReactNode, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type AccountView_Serialize as AccountView, commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { ReelArt } from "../brand/ReelArt";
import { Button } from "../ui/Button";
import {
  accountErrorText,
  accountStore,
  cleanCode,
  guessFirstName,
  isAccountFailure,
  isCompleteCode,
  saveFirstName,
} from "./account";

/**
 * Parcours de connexion (docs/ux-refonte/connexion.md), par e-mail seulement en 0.2 (Google en
 * 0.3). L'e-mail porte un code à taper ici, lisible sur n'importe quel appareil, ET un lien qui
 * suffit sur cet ordinateur (retour PKCE sur le port local) : le premier des deux qui aboutit gagne.
 * Connecté sans prénom connu, une dernière étape le demande (proposé d'après l'adresse, facultatif)
 * pour l'accueil « Bonjour … ».
 */
type Step =
  | { step: "email" }
  | { step: "code"; email: string; sentAt: number }
  | { step: "name"; view: AccountView };

const STEPS: Step["step"][] = ["email", "code", "name"];

/** Délai avant de pouvoir renvoyer un code (Supabase limite les envois par adresse). */
const RESEND_AFTER_MS = 30_000;

const fieldClass = "h-10 w-full field px-3 text-sm text-fg outline-none placeholder:text-fg-subtle";

export function SignInFlow({
  onStart,
  onDone,
}: {
  /** Le parcours s'affiche : son parent le garde jusqu'à `onDone`, même une fois connecté. */
  onStart: () => void;
  onDone: (view: AccountView) => void;
}) {
  const { t } = useTranslation();
  const [flow, setFlow] = useState<Step>({ step: "email" });
  const [email, setEmail] = useState("");
  const [error, setError] = useState<string | null>(null);
  // Attente du lien côté Rust : on la laisse finir avant d'en lancer une autre (renvoi).
  const pending = useRef<Promise<void> | null>(null);

  // Fermer la fenêtre pendant l'attente arrête la connexion (le port local se ferme).
  // Rien à arrêter tant qu'aucune demande n'est partie : le démontage simulé de StrictMode (dev)
  // n'envoie donc plus d'annulation à vide.
  const onStartRef = useRef(onStart);
  onStartRef.current = onStart;
  useEffect(() => {
    onStartRef.current();
    return () => {
      if (pending.current) void commands.cancelSignIn().catch(reportIpcError);
    };
  }, []);

  // Connecté (lien ou code) : la barre du haut le montre tout de suite ; prénom à demander ou fin.
  const signedIn = (view: AccountView) => {
    accountStore.set(view);
    if (view.first_name) onDone(view);
    else setFlow({ step: "name", view });
  };

  const stopWaiting = async () => {
    await commands.cancelSignIn();
    await pending.current;
  };

  const startEmail = (address: string) => {
    setError(null);
    setFlow({ step: "code", email: address, sentAt: Date.now() });
    pending.current = commands.signInWithEmail(address).then(signedIn, (e: unknown) => {
      // Délai du lien dépassé : le code de l'e-mail reste valable, on reste sur l'écran du code.
      if (isAccountFailure(e) && (e.code === "cancelled" || e.code === "timeout")) return;
      setError(
        isAccountFailure(e) && e.code === "refused"
          ? t("account.signIn.sendRefused")
          : accountErrorText(e),
      );
      setFlow({ step: "email" });
    });
  };

  if (flow.step === "name") {
    return (
      <Shell step="name" title={t("account.signIn.nameTitle")} text={t("account.signIn.nameHint")}>
        <NameStep view={flow.view} onDone={onDone} />
      </Shell>
    );
  }

  if (flow.step === "code") {
    return (
      <Shell
        step="code"
        title={t("account.signIn.codeTitle")}
        text={
          <span className="flex items-center gap-2">
            <span className="live-dot shrink-0" aria-hidden />
            {t("account.signIn.codeSent", { email: flow.email })}
          </span>
        }
      >
        <CodeStep
          email={flow.email}
          sentAt={flow.sentAt}
          onSignedIn={signedIn}
          onResend={() => void stopWaiting().then(() => startEmail(flow.email))}
          onChangeEmail={() => {
            void stopWaiting();
            setError(null);
            setFlow({ step: "email" });
          }}
        />
      </Shell>
    );
  }

  const address = email.trim();
  return (
    <Shell step="email" title={t("account.signIn.emailTitle")} text={t("account.signIn.why")}>
      <form
        className="flex flex-col gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (address.includes("@")) startEmail(address);
        }}
      >
        <label className="flex flex-col gap-1.5 text-2xs font-medium text-fg-muted">
          {t("account.email")}
          <input
            // biome-ignore lint/a11y/noAutofocus: la fenêtre ne sert qu'à taper cette adresse
            autoFocus
            type="email"
            autoComplete="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            placeholder={t("account.emailPlaceholder")}
            className={fieldClass}
          />
        </label>
        <Button
          type="submit"
          variant="primary"
          disabled={!address.includes("@")}
          className="h-10! justify-center"
        >
          {t("account.signIn.sendCode")}
        </Button>
      </form>
      {error && (
        <p role="alert" className="text-2xs text-danger">
          {error}
        </p>
      )}
    </Shell>
  );
}

/** En-tête en billet de pellicule (étapes, titre, explication), puis le contenu de l'étape. */
function Shell({
  step,
  title,
  text,
  children,
}: {
  step: Step["step"];
  title: string;
  text: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const index = STEPS.indexOf(step);
  return (
    <div className="flex flex-col gap-4">
      <div className="ticket flex min-h-36 flex-col gap-2 pr-28">
        <span className="ticket-shine" aria-hidden />
        {/* La pellicule de la marque entre par le haut à droite du billet. */}
        <ReelArt tone="dark" className="absolute -top-4 -right-6 -z-10 size-36 opacity-90" />
        <div className="flex items-center gap-3">
          <span className="ticket-edge">{t("app.name")}</span>
          <span
            className="steps"
            role="img"
            aria-label={t("account.signIn.step", { step: index + 1, total: STEPS.length })}
          >
            {STEPS.map((s, i) => (
              <span
                key={s}
                data-on={i <= index || undefined}
                data-current={i === index || undefined}
              />
            ))}
          </span>
        </div>
        <h3 className="mt-1 text-xl font-bold tracking-tight">{title}</h3>
        <div className="ticket-muted text-sm">{text}</div>
      </div>
      <div className="flex flex-col gap-3" aria-live="polite">
        {children}
      </div>
    </div>
  );
}

/** Écran du code : saisie (collée ou tapée), renvoi après 30 s, changement d'adresse. */
function CodeStep({
  email,
  sentAt,
  onSignedIn,
  onResend,
  onChangeEmail,
}: {
  email: string;
  sentAt: number;
  onSignedIn: (view: AccountView) => void;
  onResend: () => void;
  onChangeEmail: () => void;
}) {
  const { t } = useTranslation();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const wait = Math.max(0, Math.ceil((sentAt + RESEND_AFTER_MS - now) / 1000));

  const verify = async (value: string) => {
    if (!isCompleteCode(value) || busy) return;
    setBusy(true);
    setError(null);
    try {
      onSignedIn(await commands.verifyEmailCode(email, value));
    } catch (e) {
      setError(
        isAccountFailure(e) && e.code === "refused"
          ? t("account.signIn.codeRefused")
          : accountErrorText(e),
      );
      setBusy(false);
    }
  };

  return (
    <>
      <form
        className="flex flex-col gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void verify(code);
        }}
      >
        <input
          // biome-ignore lint/a11y/noAutofocus: l'écran n'existe que pour taper ce code
          autoFocus
          inputMode="numeric"
          autoComplete="one-time-code"
          aria-label={t("account.signIn.codeLabel")}
          aria-invalid={error !== null}
          value={code}
          onChange={(e) => {
            setCode(cleanCode(e.target.value));
            setError(null);
          }}
          onPaste={(e) => {
            // Un code collé entier part tout seul ; tapé, on attend Entrée (sa longueur varie).
            const pasted = cleanCode(e.clipboardData.getData("text"));
            if (isCompleteCode(pasted)) {
              e.preventDefault();
              setCode(pasted);
              void verify(pasted);
            }
          }}
          placeholder={t("account.signIn.codePlaceholder")}
          className={`${fieldClass} h-12! tabular text-center font-mono text-xl font-semibold tracking-[0.4em] placeholder:font-sans placeholder:text-sm placeholder:font-normal placeholder:tracking-normal`}
        />
        <Button
          type="submit"
          variant="primary"
          disabled={!isCompleteCode(code) || busy}
          className="h-10! justify-center"
        >
          {busy ? t("account.signIn.verifying") : t("account.signIn.verify")}
        </Button>
      </form>
      {error && (
        <p role="alert" className="text-2xs text-danger">
          {error}
        </p>
      )}
      <p className="text-2xs text-fg-muted">{t("account.signIn.linkHint")}</p>
      <div className="flex flex-wrap items-center gap-2 border-t border-border pt-3">
        <Button variant="ghost" disabled={wait > 0} onClick={onResend}>
          {wait > 0 ? t("account.signIn.resendIn", { seconds: wait }) : t("account.signIn.resend")}
        </Button>
        <Button variant="ghost" onClick={onChangeEmail}>
          {t("account.changeEmail")}
        </Button>
      </div>
    </>
  );
}

/** Dernière étape, facultative : le prénom (proposé d'après l'adresse). */
function NameStep({ view, onDone }: { view: AccountView; onDone: (view: AccountView) => void }) {
  const { t } = useTranslation();
  const [name, setName] = useState(() => guessFirstName(view.email) ?? "");
  const [busy, setBusy] = useState(false);
  const trimmed = name.trim();

  const save = async () => {
    if (!trimmed || busy) return;
    setBusy(true);
    const saved = await saveFirstName(trimmed);
    setBusy(false);
    // Échec (déjà signalé) : on n'empêche pas d'entrer dans l'app pour un prénom.
    onDone(saved ? (accountStore.get() ?? view) : view);
  };

  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <label className="flex flex-col gap-1.5 text-2xs font-medium text-fg-muted">
        {t("account.firstName")}
        <input
          // biome-ignore lint/a11y/noAutofocus: l'écran n'existe que pour taper ce prénom
          autoFocus
          autoComplete="given-name"
          maxLength={40}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onFocus={(e) => e.target.select()}
          placeholder={t("account.firstNamePlaceholder")}
          className={fieldClass}
        />
      </label>
      <Button
        type="submit"
        variant="primary"
        disabled={!trimmed || busy}
        className="h-10! justify-center"
      >
        {t("account.signIn.nameSave")}
      </Button>
      <Button variant="ghost" className="justify-center" onClick={() => onDone(view)}>
        {t("account.signIn.nameSkip")}
      </Button>
    </form>
  );
}
