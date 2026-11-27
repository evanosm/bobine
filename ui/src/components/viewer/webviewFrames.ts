import { type RefObject, useEffect } from "react";
import { IS_WINDOWS } from "../../actions/shortcuts";
import { commands } from "../../bindings";
import { createStore, useStore } from "../../lib/store";

/**
 * Viewer dessiné par la webview (0.5-G, `crates/app/src/viewer_webview.rs`). Sous Linux, une
 * surface wgpu et WebKitGTK se disputent la fenêtre : le moteur compose alors l'image hors
 * écran et la webview la tire par le protocole `bobine-viewer`, une requête à la fois (le
 * moteur garde la requête jusqu'à l'image suivante). Chaque réponse = un en-tête de 48 octets
 * puis les pixels RGBA, dessinés dans un canvas posé sous l'overlay du viewer. Ailleurs
 * (macOS, Windows), rien ne change : la surface wgpu est sous la webview transparente.
 */

/** `true` quand le moteur n'a pas de surface : l'UI dessine l'image du viewer. */
export const viewerOnWebviewStore = createStore(false);

let asked = false;

/** Demande une fois au moteur quel chemin il suit. */
function loadViewerPath(): void {
  if (asked) return;
  asked = true;
  void commands
    .viewerUsesWebview()
    .then((on) => viewerOnWebviewStore.set(on))
    .catch(() => {
      asked = false;
    });
}

export function useViewerOnWebview(): boolean {
  useEffect(loadViewerPath, []);
  return useStore(viewerOnWebviewStore);
}

export const FRAME_HEADER_BYTES = 48;

export type Rect = { x: number; y: number; width: number; height: number };

export type FrameHeader = {
  /** Numéro de l'image, à renvoyer dans la requête suivante. */
  number: number;
  width: number;
  height: number;
  /** Rectangle de la fenêtre couvert par l'image, en pixels PHYSIQUES. */
  rect: Rect;
  /** Instant de publication par le moteur (ms depuis l'époque Unix). */
  publishedMs: number;
};

/** Lit l'en-tête (petit-boutiste, voir `viewer_webview.rs`) ; `null` si la réponse est tronquée. */
export function parseFrameHeader(buffer: ArrayBuffer): FrameHeader | null {
  if (buffer.byteLength < FRAME_HEADER_BYTES) return null;
  const view = new DataView(buffer);
  const width = view.getUint32(4, true);
  const height = view.getUint32(8, true);
  if (buffer.byteLength !== FRAME_HEADER_BYTES + width * height * 4) return null;
  return {
    number: view.getUint32(0, true),
    width,
    height,
    rect: {
      x: view.getFloat32(16, true),
      y: view.getFloat32(20, true),
      width: view.getFloat32(24, true),
      height: view.getFloat32(28, true),
    },
    publishedMs: view.getFloat64(32, true),
  };
}

/**
 * Place du canvas (pixels CSS) dans `container`, à partir du rectangle de la fenêtre en pixels
 * physiques que le moteur a composé : même repère que `useViewerRect` et `frameRect`.
 */
export function canvasPlacement(rect: Rect, container: { left: number; top: number }, dpr: number) {
  return {
    left: rect.x / dpr - container.left,
    top: rect.y / dpr - container.top,
    width: rect.width / dpr,
    height: rect.height / dpr,
  };
}

/** URL de la prochaine image : `after` = dernière reçue, et les mesures de celle-ci (ms). */
export function frameUrl(after: number, measures?: { latency: number; draw: number }): string {
  const base = IS_WINDOWS
    ? "http://bobine-viewer.localhost/frame"
    : "bobine-viewer://localhost/frame";
  const query = measures
    ? `after=${after}&latency=${measures.latency.toFixed(2)}&draw=${measures.draw.toFixed(2)}`
    : `after=${after}`;
  return `${base}?${query}`;
}

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * Tire les images du moteur et les dessine dans `canvas`, placé dans `container`, jusqu'à
 * `signal`. Une seule requête à la fois : une image publiée pendant qu'on dessine attend, et
 * une plus récente la remplace (le moteur saute les images en retard, il ne les empile pas).
 */
async function stream(
  canvas: HTMLCanvasElement,
  container: HTMLElement,
  signal: AbortSignal,
): Promise<void> {
  const context = canvas.getContext("2d", { alpha: false });
  if (!context) return;
  let after = 0;
  let measures: { latency: number; draw: number } | undefined;
  const request = () => {
    const sent = fetch(frameUrl(after, measures), { signal, cache: "no-store" });
    measures = undefined;
    // Rejet lu plus tard par `await` : pas d'« unhandled rejection » en attendant.
    sent.catch(() => undefined);
    return sent;
  };
  let pending: Promise<Response> | null = null;
  while (!signal.aborted) {
    let response: Response;
    try {
      response = await (pending ?? request());
    } catch {
      pending = null;
      if (signal.aborted) return;
      await wait(250);
      continue;
    }
    pending = null;
    // 204 : une autre requête a pris la place (fenêtre rechargée, panneau remonté).
    if (response.status === 204) {
      await wait(16);
      continue;
    }
    if (!response.ok) {
      await wait(250);
      continue;
    }
    const received = performance.now();
    let buffer: ArrayBuffer;
    try {
      buffer = await response.arrayBuffer();
    } catch {
      continue;
    }
    const header = parseFrameHeader(buffer);
    if (!header || signal.aborted) continue;
    // La requête suivante part AVANT le dessin : le transfert de l'image suivante recouvre le
    // dessin de celle-ci (toujours une seule requête en cours). Les mesures de cette image
    // partiront avec la requête d'après.
    after = header.number;
    pending = request();
    const { width, height } = header;
    // Changer la taille vide et réalloue le canvas : seulement si elle change.
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    // Vue sur les pixels de la réponse, sans copie (`ImageData` les lit en place).
    const pixels = new Uint8ClampedArray(buffer, FRAME_HEADER_BYTES, width * height * 4);
    context.putImageData(new ImageData(pixels, width, height), 0, 0);
    const box = container.getBoundingClientRect();
    const place = canvasPlacement(header.rect, box, window.devicePixelRatio);
    canvas.style.left = `${place.left}px`;
    canvas.style.top = `${place.top}px`;
    canvas.style.width = `${place.width}px`;
    canvas.style.height = `${place.height}px`;
    canvas.style.visibility = "visible";
    const now = performance.timeOrigin + performance.now();
    measures = { latency: now - header.publishedMs, draw: performance.now() - received };
  }
}

/** Dessine dans `canvas` les images du moteur tant que le composant est monté. */
export function useWebviewFrames(
  canvas: RefObject<HTMLCanvasElement | null>,
  container: RefObject<HTMLElement | null>,
): void {
  useEffect(() => {
    const target = canvas.current;
    const box = container.current;
    if (!target || !box) return;
    const controller = new AbortController();
    void stream(target, box, controller.signal);
    return () => controller.abort();
  }, [canvas, container]);
}
