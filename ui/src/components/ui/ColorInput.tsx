import { type InputHTMLAttributes, useEffect, useRef, useState } from "react";

/** Délai sans mouvement dans le nuancier avant d'enregistrer la couleur. */
const SETTLE_MS = 250;

/**
 * Pastille de couleur (`<input type="color">`) qui n'envoie QU'UNE valeur par choix : le nuancier
 * du système émet un événement à chaque mouvement, ce qui créait des dizaines d'étapes
 * d'historique (« Texte : Couleur » ×40, audit panels-2). La pastille suit tout de suite ; la
 * valeur part après une courte pause, ou à la fermeture du nuancier.
 */
export function ColorInput({
  value,
  onCommit,
  className = "",
  ...rest
}: { value: string; onCommit: (hex: string) => void } & Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type" | "value" | "onChange"
>) {
  const [draft, setDraft] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const latest = useRef(onCommit);
  latest.current = onCommit;

  const flush = (hex: string | null) => {
    clearTimeout(timer.current);
    if (hex !== null && hex.toLowerCase() !== value.toLowerCase())
      latest.current(hex.toUpperCase());
    setDraft(null);
  };

  useEffect(() => () => clearTimeout(timer.current), []);

  return (
    <input
      {...rest}
      // Une seule taille de pastille dans tous les panneaux (audit panels-20).
      className={`h-6 w-8 rounded-sm border border-border-strong bg-transparent ${className}`}
      type="color"
      value={(draft ?? value).toLowerCase()}
      onChange={(e) => {
        const hex = e.target.value;
        setDraft(hex);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => flush(hex), SETTLE_MS);
      }}
      onBlur={() => flush(draft)}
    />
  );
}
