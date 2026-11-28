import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cancelViewAnimation,
  FIT_INSET,
  FIT_VIEW,
  registerViewerSurface,
  setViewerZoom,
  stepViewerZoom,
  viewerViewStore,
  zoomViewerAt,
} from "./viewerView";

const area = { x: 0, y: 0, width: 800, height: 600 };
const canvas = { width: 1920, height: 1080 };

function stubWindow(reduced: boolean) {
  vi.stubGlobal("window", {
    devicePixelRatio: 1,
    matchMedia: () => ({ matches: reduced }),
  });
}

function mount() {
  return registerViewerSurface({ area: () => area, canvas: () => canvas });
}

/** Rejoue `requestAnimationFrame` à la main : une image toutes les 16 ms. */
function frames(count: number) {
  let now = 0;
  let queue: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    queue.push(cb);
    return queue.length;
  });
  vi.stubGlobal("cancelAnimationFrame", () => {
    queue = [];
  });
  vi.spyOn(performance, "now").mockImplementation(() => now);
  return {
    run() {
      for (let i = 0; i < count; i++) {
        now += 16;
        const batch = queue;
        queue = [];
        for (const cb of batch) cb(now);
      }
    },
  };
}

afterEach(() => {
  cancelViewAnimation();
  viewerViewStore.set(FIT_VIEW);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("zoom lissé du viewer", () => {
  it("un cran de zoom ne saute pas : la vue passe par des valeurs intermédiaires", () => {
    stubWindow(false);
    const clock = frames(1);
    const stop = mount();
    setViewerZoom(1);
    clock.run();
    const middle = viewerViewStore.get().zoom;
    expect(middle).not.toBeNull();
    expect(middle).toBeGreaterThan(0.4);
    expect(middle).toBeLessThan(1);
    stop();
  });

  it("arrive exactement sur le zoom demandé", () => {
    stubWindow(false);
    const clock = frames(40);
    const stop = mount();
    setViewerZoom(2);
    clock.run();
    expect(viewerViewStore.get().zoom).toBeCloseTo(2, 6);
    stop();
  });

  it("garde le point sous le curseur immobile pendant tout le mouvement", () => {
    stubWindow(false);
    const clock = frames(3);
    const stop = mount();
    viewerViewStore.set({ zoom: 0.5, pan: { x: 0, y: 0 } });
    const at = { x: 600, y: 200 };
    // Point de l'image sous le curseur au départ (repère de l'image, en pixels de séquence).
    const point = (view: { zoom: number | null; pan: { x: number; y: number } }) => {
      const zoom = (view.zoom ?? 1) / window.devicePixelRatio;
      const cx = area.width / 2 + view.pan.x;
      const centerY = FIT_INSET.top + (area.height - FIT_INSET.top - FIT_INSET.bottom) / 2;
      const cy = centerY + view.pan.y;
      return { x: (at.x - cx) / zoom, y: (at.y - cy) / zoom };
    };
    const before = point(viewerViewStore.get());
    zoomViewerAt(3, at);
    clock.run();
    const after = point(viewerViewStore.get());
    expect(after.x).toBeCloseTo(before.x, 3);
    expect(after.y).toBeCloseTo(before.y, 3);
    stop();
  });

  it("en mouvement réduit, le zoom est instantané", () => {
    stubWindow(true);
    const stop = mount();
    stepViewerZoom(1);
    expect(viewerViewStore.get().zoom).not.toBeNull();
    stop();
  });
});
