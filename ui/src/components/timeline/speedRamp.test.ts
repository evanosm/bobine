import { describe, expect, it } from "vitest";
import { RAMP_GRAPH_HEIGHT, RAMP_HEAD_HEIGHT, RAMP_MIN_WIDTH, rampPlace } from "./speedRamp";

const total = RAMP_GRAPH_HEIGHT + RAMP_HEAD_HEIGHT;

describe("place de la courbe de vitesse sur le clip", () => {
  it("s'aligne sur les bords du clip, au-dessus quand il y a la place", () => {
    const place = rampPlace(100, 500, 300, 360, 28, 600);
    expect(place).toMatchObject({ left: 100, width: 400, below: false });
    expect(place.top + total).toBeLessThan(300);
  });

  it("passe sous le clip quand la piste touche la règle", () => {
    const place = rampPlace(100, 500, 40, 100, 28, 600);
    expect(place.below).toBe(true);
    expect(place.top).toBeGreaterThan(100);
  });

  it("garde une largeur lisible sur un clip très court", () => {
    expect(rampPlace(100, 130, 300, 360, 28, 600).width).toBe(RAMP_MIN_WIDTH);
  });

  it("ne monte jamais au-dessus de la règle quand rien ne tient", () => {
    expect(rampPlace(0, 300, 40, 100, 28, 150).top).toBe(28);
  });
});
