import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {}, events: {} }));

import { TEXT_ANIMATOR_PRESETS, TRANSITION_PRESETS } from "../../project/easings";
import { curvePath } from "./EasingCurve";
import { EasingThumbs } from "./EasingThumbs";

describe("courbes d'easing en vignettes", () => {
  it("chaque vignette dessine la courbe calculée par easings.ts, la seule formule", () => {
    const html = renderToStaticMarkup(
      <EasingThumbs
        label="Accélération"
        presets={TRANSITION_PRESETS}
        value={{ type: "ease_out" }}
        onPick={() => {}}
        columns={4}
      />,
    );
    for (const p of TRANSITION_PRESETS)
      expect(html).toContain(`d="${curvePath(p.easing, 60, 40, 5)}"`);
  });

  it("groupe radio : la courbe choisie est cochée et seule dans l'ordre de tabulation", () => {
    const html = renderToStaticMarkup(
      <EasingThumbs
        label="Accélération"
        presets={TRANSITION_PRESETS}
        value={{ type: "ease_out" }}
        onPick={() => {}}
        columns={4}
      />,
    );
    expect(html).toContain('role="radiogroup"');
    expect(html.match(/aria-checked="true"/g)).toHaveLength(1);
    expect(html.match(/tabindex="0"/g)).toHaveLength(1);
  });

  it("une courbe hors des vignettes laisse la première comme arrêt de tabulation", () => {
    const html = renderToStaticMarkup(
      <EasingThumbs
        label="Accélération"
        presets={TEXT_ANIMATOR_PRESETS}
        value={{ type: "spring", bounce: 0.4 }}
        onPick={() => {}}
        columns={4}
      />,
    );
    expect(html).not.toContain('aria-checked="true"');
    expect(html.match(/tabindex="0"/g)).toHaveLength(1);
  });

  it("les transitions n'offrent pas de dépassement, les animateurs de texte oui", () => {
    expect(TRANSITION_PRESETS.map((p) => p.id)).not.toContain("overshoot");
    expect(TEXT_ANIMATOR_PRESETS.map((p) => p.id)).toContain("overshoot");
  });
});
