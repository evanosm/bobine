import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "../../bindings";
import { CAPTION_STYLES, type CaptionStyleId, captionLook } from "../../project/captionStyles";
import { decodeBase64 } from "../../project/mediaAssets";
import { useSequence } from "../../project/useProject";

/**
 * Choix d'un style de sous-titres en vignettes « Aa » : chacune est dessinée par le moteur de
 * texte (le même que le viewer et l'export), mot actif compris. `active` : le style en place.
 */
export function CaptionStylePicker({
  active,
  onPick,
}: {
  active: CaptionStyleId | null;
  onPick: (id: CaptionStyleId) => void;
}) {
  const { t } = useTranslation();
  return (
    <fieldset className="m-0 grid min-w-0 grid-cols-3 gap-1.5 border-0 p-0 pb-2">
      <legend className="sr-only">{t("captions.styles.heading")}</legend>
      {CAPTION_STYLES.map((id) => (
        <StyleTile
          key={id}
          id={id}
          label={t(`captions.styles.${id}`)}
          pressed={active === id}
          onPick={() => onPick(id)}
        />
      ))}
    </fieldset>
  );
}

function StyleTile({
  id,
  label,
  pressed,
  onPick,
}: {
  id: CaptionStyleId;
  label: string;
  pressed: boolean;
  onPick: () => void;
}) {
  const sequence = useSequence();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [frame, setFrame] = useState<ImageBitmap | null>(null);
  const loaded = useRef(false);
  const width = sequence?.width;
  const height = sequence?.height;

  // Dessinée une fois, quand la vignette est visible ; refaite si le format de la séquence change.
  // biome-ignore lint/correctness/useExhaustiveDependencies: la séquence entière n'entre pas en jeu
  useEffect(() => {
    loaded.current = false;
    setFrame(null);
    const element = canvas.current;
    if (!element || !sequence || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting) || loaded.current) return;
      loaded.current = true;
      observer.disconnect();
      const look = captionLook(id, sequence);
      void commands
        .previewCaptionStyle(look.style, look.highlight, 96)
        .then((thumb) =>
          thumb
            ? createImageBitmap(
                new ImageData(decodeBase64(thumb.rgba_base64), thumb.width, thumb.height),
              )
            : null,
        )
        .then(setFrame)
        .catch(() => setFrame(null));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [id, width, height]);

  useEffect(() => {
    const element = canvas.current;
    const ctx = element?.getContext("2d");
    if (!element || !ctx) return;
    ctx.clearRect(0, 0, element.width, element.height);
    if (!frame) return;
    const ratio = Math.min(element.width / frame.width, element.height / frame.height, 1);
    const w = frame.width * ratio;
    const h = frame.height * ratio;
    ctx.drawImage(frame, (element.width - w) / 2, (element.height - h) / 2, w, h);
  }, [frame]);

  return (
    <button
      type="button"
      aria-pressed={pressed}
      onClick={onPick}
      className={`flex flex-col items-stretch gap-1 rounded-md border bg-surface-raised p-1 text-left text-2xs text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) ${pressed ? "border-accent" : "border-border hover:border-border-strong"}`}
    >
      <canvas
        ref={canvas}
        width={192}
        height={96}
        aria-hidden
        className="h-10 w-full rounded-sm bg-viewer"
      />
      <span className="truncate px-0.5">{label}</span>
    </button>
  );
}
