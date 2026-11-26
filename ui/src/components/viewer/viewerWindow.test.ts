import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MENU_SPEC } from "../../actions/nativeMenu";
import { isEnabled } from "../../actions/registry";
import { commands } from "../../bindings";
import i18n from "../../i18n";
import { noticeLogStore } from "../../lib/notifications";
import { DetachedNotice } from "./ViewerPanel";
import {
  detachViewer,
  keyStaysInViewerWindow,
  type RelayedKey,
  viewerDetachedStore,
  viewerWindowActions,
} from "./viewerWindow";

function key(k: string, mods: Partial<RelayedKey> = {}): RelayedKey {
  return {
    type: "keydown",
    key: k,
    code: "",
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    ...mods,
  };
}

function action(id: string) {
  const found = viewerWindowActions.find((a) => a.id === id);
  if (!found) throw new Error(id);
  return found;
}

afterEach(() => {
  vi.restoreAllMocks();
  viewerDetachedStore.set(false);
});

describe("touches de la fenêtre du viewer détaché", () => {
  it("F bascule le plein écran dans la fenêtre du viewer, Cmd+F part vers la principale", () => {
    expect(keyStaysInViewerWindow(key("f"), false)).toBe(true);
    expect(keyStaysInViewerWindow(key("F", { shiftKey: true }), false)).toBe(true);
    expect(keyStaysInViewerWindow(key("f", { metaKey: true }), false)).toBe(false);
  });

  it("Échap sort du plein écran, sinon il agit dans la fenêtre principale", () => {
    expect(keyStaysInViewerWindow(key("Escape"), true)).toBe(true);
    expect(keyStaysInViewerWindow(key("Escape"), false)).toBe(false);
  });

  it("lecture et navette (Espace, J, K, L) agissent dans la fenêtre principale", () => {
    for (const k of [" ", "j", "k", "l", "ArrowLeft"]) {
      expect(keyStaysInViewerWindow(key(k), true)).toBe(false);
    }
  });
});

describe("détacher et rattacher le viewer", () => {
  it("une seule des deux actions est proposée selon où est l'image", () => {
    expect(isEnabled(action("window.detachViewer"))).toBe(true);
    expect(isEnabled(action("window.attachViewer"))).toBe(false);
    viewerDetachedStore.set(true);
    expect(isEnabled(action("window.detachViewer"))).toBe(false);
    expect(isEnabled(action("window.attachViewer"))).toBe(true);
  });

  it("les deux actions sont dans le menu Fenêtre", () => {
    const window = MENU_SPEC.find((menu) => menu.labelKey === "menu.window");
    expect(window?.items).toContain("window.detachViewer");
    expect(window?.items).toContain("window.attachViewer");
  });

  it("une fenêtre ouverte passe le viewer en détaché", async () => {
    vi.spyOn(commands, "detachViewer").mockResolvedValue(null);
    await detachViewer();
    expect(viewerDetachedStore.get()).toBe(true);
  });

  it("une surface refusée laisse le viewer rattaché, avec une notice claire", async () => {
    vi.spyOn(commands, "detachViewer").mockRejectedValue("viewer_surface");
    await detachViewer();
    expect(viewerDetachedStore.get()).toBe(false);
    const last = noticeLogStore.get()[0];
    expect(last?.kind).toBe("error");
    expect(last?.text).toBe(i18n.t("viewer.detached.failed"));
  });

  it("le panneau principal montre où est l'image et le bouton Rattacher", () => {
    const html = renderToStaticMarkup(createElement(DetachedNotice));
    expect(html).toContain(i18n.t("viewer.detached.title"));
    expect(html).toContain(i18n.t("viewer.detached.attach"));
  });
});
