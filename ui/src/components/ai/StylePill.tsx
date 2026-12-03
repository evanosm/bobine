import * as Popover from "@radix-ui/react-popover";
import { type KeyboardEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events } from "../../bindings";
import { useStore } from "../../lib/store";
import { listenSafe } from "../../lib/tauriEvent";
import { useSelection } from "../../state/selection";
import { openAccount } from "../account/account";
import { formatCredits } from "../account/credits";
import { Button } from "../ui/Button";
import { SwatchIcon } from "../ui/icons";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import type { AgentAccess } from "./agentAccess";
import { creditsFactor } from "./aiTasks";
import {
  cancelStyle,
  dismissStyle,
  effectFinished,
  previewStyle,
  sendStyle,
  setStyleOpen,
  styleAsk,
  styleStore,
} from "./styleSelection";

/**
 * Partie « Habiller la sélection » de la pilule de Bob (lot E1). Visible quand des clips sont
 * choisis ou qu'un habillage est en cours, prêt ou raté. Prêt : une pastille discrète, et le clic
 * montre l'aperçu (rien ne bouge avant). La demande s'écrit dans une petite fenêtre au-dessus.
 */
export function StyleSegment({ access }: { access: AgentAccess | null }) {
  const { t } = useTranslation();
  const style = useStore(styleStore);
  const clips = useSelection().clips.length;

  // La fin annoncée par Rust pose la pastille, même si la réponse de la commande tarde.
  useEffect(
    () =>
      listenSafe(() =>
        events.aiTaskFinished.listen((e) => {
          if (e.payload.kind === "effect") effectFinished(e.payload.effect ?? null, e.payload.ok);
        }),
      ),
    [],
  );

  if (style.phase === "idle" && clips === 0 && !style.open) return null;

  const label =
    style.phase === "working"
      ? t("styleSelection.working")
      : style.phase === "ready"
        ? t("styleSelection.ready")
        : style.phase === "preview"
          ? t("styleSelection.previewing")
          : style.phase === "failed"
            ? t("styleSelection.failed")
            : t("styleSelection.open");
  const dot = style.phase === "ready" || style.phase === "failed";

  return (
    <Popover.Root
      open={style.open}
      onOpenChange={(open) => {
        // Prêt : le clic montre l'aperçu au lieu d'ouvrir la fenêtre.
        if (open && style.phase === "ready") void previewStyle();
        else setStyleOpen(open);
      }}
    >
      <Popover.Trigger asChild>
        <button
          type="button"
          data-style-segment
          data-phase={style.phase}
          className="press relative flex h-10 shrink-0 items-center gap-2 rounded-r-full border-l border-border pr-3.5 pl-3 text-sm text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg data-[state=open]:text-fg"
        >
          <span className="relative flex">
            <SwatchIcon size={16} aria-hidden className={dot ? "text-accent" : ""} />
            {dot && (
              <span
                aria-hidden
                className={`float-in absolute -top-0.5 -right-0.5 size-1.5 rounded-full ${style.phase === "failed" ? "bg-danger" : "bg-accent"}`}
              />
            )}
          </span>
          <span className="truncate @max-[44rem]:hidden">{label}</span>
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          side="top"
          align="end"
          sideOffset={10}
          aria-label={t("styleSelection.open")}
          className="float-in z-50 flex w-80 flex-col gap-3 rounded-lg bg-overlay p-3 shadow-[var(--shadow-float)]"
        >
          {style.phase === "working" ? (
            <Working />
          ) : style.phase === "preview" ? (
            <p className="text-sm text-fg">{style.message || t("styleSelection.previewing")}</p>
          ) : (
            <Ask access={access} clips={clips} />
          )}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function Working() {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-2">
      <p role="status" className="min-w-0 flex-1 text-sm text-fg">
        {t("styleSelection.working")}
      </p>
      <Button variant="secondary" onClick={cancelStyle}>
        {t("styleSelection.cancel")}
      </Button>
    </div>
  );
}

/** Le champ de la demande, l'option « Soigné », l'estimation et l'envoi. */
function Ask({ access, clips }: { access: AgentAccess | null; clips: number }) {
  const { t } = useTranslation();
  const style = useStore(styleStore);
  const estimate = useEffectEstimate(style.prompt, style.premium, clips);

  if (access === "signIn") {
    return (
      <div className="flex items-center gap-2">
        <p className="min-w-0 flex-1 text-sm text-fg-muted">{t("agentSidebar.signIn")}</p>
        <Button variant="primary" onClick={openAccount}>
          {t("agentSidebar.signInAction")}
        </Button>
      </div>
    );
  }

  const canSend = style.prompt.trim() !== "" && clips > 0;
  const send = () => {
    if (canSend) void sendStyle(styleAsk(styleStore.get()));
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      send();
    }
  };

  return (
    <>
      <header className="flex items-baseline justify-between gap-2">
        <h3 className="text-sm font-medium text-fg">{t("styleSelection.open")}</h3>
        <span className="tabular text-2xs text-fg-muted">
          {t("styleSelection.clips", { count: clips })}
        </span>
      </header>
      {style.phase === "failed" && style.error && (
        <p role="alert" className="text-2xs text-danger">
          {style.error}
        </p>
      )}
      <textarea
        // biome-ignore lint/a11y/noAutofocus: la fenêtre s'ouvre pour écrire la demande
        autoFocus
        rows={3}
        value={style.prompt}
        aria-label={t("styleSelection.prompt")}
        placeholder={t("styleSelection.placeholder")}
        onChange={(e) => styleStore.set((s) => ({ ...s, prompt: e.target.value }))}
        onKeyDown={onKey}
        className="min-h-16 w-full resize-none rounded-md bg-field px-2.5 py-2 text-sm text-fg outline-none placeholder:text-fg-subtle focus-visible:ring-2 focus-visible:ring-accent"
      />
      <Tooltip label={t("styleSelection.premiumHint")} side="top">
        <span>
          <Toggle
            label={t("styleSelection.premium")}
            checked={style.premium}
            onChange={(premium) => styleStore.set((s) => ({ ...s, premium }))}
          />
        </span>
      </Tooltip>
      <footer className="flex items-center gap-2">
        <span className="tabular min-w-0 flex-1 truncate text-2xs text-fg-muted">
          {estimate !== null &&
            t("styleSelection.estimate", { count: estimate, n: formatCredits(estimate) })}
        </span>
        {style.phase === "failed" && (
          <Button variant="ghost" onClick={dismissStyle}>
            {t("styleSelection.close")}
          </Button>
        )}
        <Button variant="primary" disabled={!canSend} onClick={send}>
          {t("styleSelection.send")}
        </Button>
      </footer>
    </>
  );
}

/** Estimation en crédits (Rust, sans réseau), recalculée 300 ms après la frappe ou l'option. */
function useEffectEstimate(prompt: string, premium: boolean, clips: number): number | null {
  const [estimate, setEstimate] = useState<number | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: la demande est relue dans le magasin
  useEffect(() => {
    if (clips === 0) {
      setEstimate(null);
      return;
    }
    let alive = true;
    const timer = setTimeout(() => {
      const ask = styleAsk({ ...styleStore.get(), prompt: prompt || " " });
      void commands
        .estimateEffect(ask, creditsFactor())
        .then((n) => alive && setEstimate(n))
        .catch(() => alive && setEstimate(null));
    }, 300);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [prompt, premium, clips]);
  return estimate;
}
