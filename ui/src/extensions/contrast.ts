/**
 * Contraste entre deux couleurs CSS (n'importe quelle syntaxe : `oklch()`, `var(--…)`, hex), au
 * sens de WCAG 2 : de 1 (identiques) à 21 (noir sur blanc). Le navigateur résout la couleur en
 * la dessinant sur un canvas d'un pixel. `null` si la page ne permet pas la mesure (tests).
 */
export function contrastRatio(foreground: string, background: string): number | null {
  const a = resolve(foreground);
  const b = resolve(background);
  if (!a || !b) return null;
  return ratioOf(a, b);
}

export function ratioOf(a: [number, number, number], b: [number, number, number]): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function luminance([r, g, b]: [number, number, number]): number {
  const channel = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

/** La couleur résolue en sRGB : une variable CSS passe par un élément, puis par un canvas. */
function resolve(color: string): [number, number, number] | null {
  if (typeof document === "undefined") return null;
  const probe = document.createElement("span");
  probe.style.color = color;
  probe.style.display = "none";
  document.body.append(probe);
  const computed = getComputedStyle(probe).color;
  probe.remove();
  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = 1;
  const ctx = canvas.getContext("2d");
  if (!ctx || !computed) return null;
  ctx.fillStyle = computed;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
  if (r === undefined || g === undefined || b === undefined) return null;
  return [r, g, b];
}
