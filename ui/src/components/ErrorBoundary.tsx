import { Component, type ErrorInfo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { reportError } from "../lib/ipc";
import { hideSplash } from "./home/splash";
import { Button } from "./ui/Button";

type Props = {
  /** Nom court du morceau d'interface (journal). */
  scope: string;
  /** `root` : dernier recours, recharge la page ; `panel` : remonte seulement le panneau. */
  variant?: "panel" | "root";
  children: ReactNode;
};

type State = { error: unknown; attempt: number };

/**
 * Filet d'erreur de rendu : une exception dans un panneau ne démonte pas le reste de l'app.
 * (Les erreurs de rendu ne passent que par une classe : pas d'équivalent en fonction.)
 */
export class ErrorBoundary extends Component<Props, State> {
  override state: State = { error: null, attempt: 0 };

  static getDerivedStateFromError(error: unknown): Partial<State> {
    return { error: error ?? new Error("erreur inconnue") };
  }

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    reportError(error, `rendu:${this.props.scope}`);
    // Un plantage au premier rendu ne doit pas laisser le logo de lancement par-dessus l'erreur.
    if (this.props.variant === "root") hideSplash();
    console.error(info.componentStack);
  }

  private reload = (): void => {
    if (this.props.variant === "root") {
      window.location.reload();
      return;
    }
    this.setState((s) => ({ error: null, attempt: s.attempt + 1 }));
  };

  override render(): ReactNode {
    if (this.state.error === null) {
      // `key` : « Recharger » remonte le panneau à neuf (états locaux perdus).
      return (
        <div key={this.state.attempt} className="contents">
          {this.props.children}
        </div>
      );
    }
    return <ErrorFallback variant={this.props.variant ?? "panel"} onReload={this.reload} />;
  }
}

function ErrorFallback({ variant, onReload }: { variant: "panel" | "root"; onReload: () => void }) {
  const { t } = useTranslation();
  const root = variant === "root";
  return (
    <div
      role="alert"
      className={`flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center ${root ? "min-h-[100dvh] bg-surface" : ""}`}
    >
      <p className="text-[13px] font-medium text-fg">
        {root ? t("errors.rootTitle") : t("errors.panelTitle")}
      </p>
      <Button onClick={onReload}>{root ? t("errors.rootReload") : t("errors.panelReload")}</Button>
    </div>
  );
}
