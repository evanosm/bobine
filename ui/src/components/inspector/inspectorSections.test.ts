import { describe, expect, it } from "vitest";
import type { Clip, Track } from "../../bindings";
import type { AppliedRow } from "./appliedRows";
import {
  blocksFor,
  type FocusContext,
  groupSelection,
  type InspectorKind,
  type InspectorTab,
  kindOf,
  resolveFocus,
  tabOf,
  tabsFor,
} from "./inspectorSections";
import type { Selected } from "./PropField";

type Source = "media" | "text" | "shape";

function pick(id: string, source: Source, kind: Track["kind"] = "video"): Selected {
  const clip = { id, source: { type: source }, props: {} } as unknown as Clip;
  const track = { id: `t-${kind}`, kind, clips: [clip] } as unknown as Track;
  return { clip, track };
}

describe("blocs fixes de l'Inspector", () => {
  it("une vidéo a son Cadre et son Animation (entrée, sortie, fondu)", () => {
    expect(blocksFor([pick("v", "media")])).toEqual(["frame", "animation"]);
  });

  it("une forme seule commence par son Style (géométrie, couleurs), puis son Cadre", () => {
    expect(blocksFor([pick("s", "shape")])).toEqual(["style", "frame", "animation"]);
  });

  it("un texte commence par son Style, puis son Cadre", () => {
    expect(blocksFor([pick("t", "text")])).toEqual(["style", "frame", "animation"]);
  });

  it("un son a le bloc Son, sans Cadre", () => {
    expect(blocksFor([pick("a", "media", "audio")])).toEqual(["sound"]);
  });

  it("une vidéo et son audio liés : Cadre puis Son", () => {
    expect(blocksFor([pick("v", "media"), pick("a", "media", "audio")])).toEqual([
      "frame",
      "sound",
      "animation",
    ]);
  });

  it("rien de sélectionné : aucun bloc", () => {
    expect(blocksFor([])).toEqual([]);
  });
});

const row = (id: string, fields: Partial<AppliedRow>): AppliedRow =>
  ({ id, clips: ["v"], pending: false, ...fields }) as AppliedRow;

describe("resolveFocus", () => {
  const video: FocusContext = {
    blocks: ["frame"],
    rows: [],
    pinnable: ["fade", "speed"],
  };

  it("une ligne appliquée s'ouvre à sa place dans la pile", () => {
    const rows = [row("fade:v", { kind: "fade" }), row("speed:v", { kind: "speed" })];
    expect(resolveFocus("fade", { ...video, rows })).toEqual({ type: "row", id: "fade:v" });
    expect(resolveFocus("speed", { ...video, rows })).toEqual({ type: "row", id: "speed:v" });
  });

  it("sans fondu ni vitesse, la ligne apparaît en attente (rien n'est appliqué)", () => {
    expect(resolveFocus("fade", video)).toEqual({ type: "pin", kind: "fade" });
    expect(resolveFocus("speed", video)).toEqual({ type: "pin", kind: "speed" });
  });

  it("rien d'animé : Animer ne mène nulle part sans bloc Animation", () => {
    expect(resolveFocus("keyframes", video)).toBeNull();
  });

  it("traduit les anciens noms d'onglets et les ids complets de sections", () => {
    expect(resolveFocus("video", video)).toEqual({ type: "section", id: "inspector.frame" });
    expect(resolveFocus("crop", video)).toEqual({ type: "section", id: "inspector.frame.more" });
  });

  it("le volume d'un son ouvre son animation si elle existe, sinon le bloc Son", () => {
    const sound: FocusContext = { blocks: ["sound"], rows: [], pinnable: ["fade"] };
    expect(resolveFocus("volume", sound)).toEqual({ type: "section", id: "inspector.sound" });
    const animated = [row("motion.volume_db:a", { kind: "motion", prop: "volume_db" })];
    expect(resolveFocus("volume", { ...sound, rows: animated })).toEqual({
      type: "row",
      id: "motion.volume_db:a",
    });
  });

  it("ce que la sélection n'a pas ne s'ouvre pas", () => {
    expect(resolveFocus("volume", video)).toBeNull();
    expect(resolveFocus("speed", { ...video, pinnable: [] })).toBeNull();
    expect(resolveFocus("inconnu", video)).toBeNull();
  });
});

describe("nature de la sélection", () => {
  const kinds = (clip: Clip) => (clip.id.startsWith("img") ? "image" : "video");
  const one = (id: string, source: string, track: Track["kind"] = "video") =>
    pick(id, source as Source, track);

  it("un média est une vidéo ou une image selon le projet ; une piste audio, un son", () => {
    expect(kindOf([one("v", "media")], kinds)).toBe("video");
    expect(kindOf([one("img", "media")], kinds)).toBe("image");
    expect(kindOf([one("a", "media", "audio")], kinds)).toBe("audio");
  });

  it("une vidéo et son son liés gardent la nature de la vidéo", () => {
    expect(kindOf([one("a", "media", "audio"), one("v", "media")], kinds)).toBe("video");
  });

  it("plusieurs clips de même nature la gardent, sinon la sélection est mêlée", () => {
    expect(kindOf([one("t", "text"), one("u", "text")], kinds)).toBe("text");
    expect(kindOf([one("t", "text"), one("s", "shape")], kinds)).toBe("mixed");
  });

  it("chaque nature a sa source à elle : forme, groupe, caméra, calque d'effets, nul", () => {
    for (const source of ["shape", "group", "camera", "adjustment", "null"])
      expect(kindOf([one("x", source)], kinds)).toBe(source);
  });
});

describe("onglets par nature", () => {
  const tabs = (kind: InspectorKind, ...selected: Selected[]) =>
    tabsFor(kind, groupSelection(selected));

  it("un texte garde Texte · Cadre · Animation", () => {
    expect(tabs("text", pick("t", "text"))).toEqual(["text", "frame", "animation"]);
  });

  it("une vidéo : Cadre · Effets · Animation, et Son quand son son est choisi avec elle", () => {
    expect(tabs("video", pick("v", "media"))).toEqual(["frame", "effects", "animation"]);
    expect(tabs("video", pick("v", "media"), pick("a", "media", "audio"))).toEqual([
      "frame",
      "effects",
      "animation",
      "sound",
    ]);
  });

  it("un son : Son · Effets", () => {
    expect(tabs("audio", pick("a", "media", "audio"))).toEqual(["sound", "effects"]);
  });

  it("forme et groupe commencent par ce qui les fait, puis Cadre et Animation", () => {
    expect(tabs("shape", pick("s", "shape"))).toEqual(["shape", "frame", "animation"]);
    expect(tabs("group", pick("g", "group" as Source))).toEqual(["group", "frame", "animation"]);
  });

  it("une caméra et un nul : Cadre · Animation ; un calque d'effets : Effets · Animation", () => {
    expect(tabs("camera", pick("c", "camera" as Source))).toEqual(["frame", "animation"]);
    expect(tabs("null", pick("n", "null" as Source))).toEqual(["frame", "animation"]);
    expect(tabs("adjustment", pick("e", "adjustment" as Source))).toEqual(["effects", "animation"]);
  });

  it("plusieurs images n'ont pas d'onglet Effets (un clip à la fois)", () => {
    expect(tabs("video", pick("v", "media"), pick("w", "media"))).toEqual(["frame", "animation"]);
    expect(tabs("mixed", pick("t", "text"), pick("v", "media"))).toEqual(["frame", "animation"]);
  });
});

describe("ouverture d'une section depuis la mini-barre", () => {
  const video: InspectorTab[] = ["frame", "effects", "animation"];
  const text: InspectorTab[] = ["text", "frame", "animation"];

  it("Style ouvre l'onglet qui fait le calque (Texte, Forme), Cadre et Effets le leur", () => {
    expect(tabOf({ type: "section", id: "inspector.style" }, text)).toBe("text");
    expect(tabOf({ type: "section", id: "inspector.style" }, ["shape", "frame"])).toBe("shape");
    expect(tabOf({ type: "section", id: "inspector.text.font" }, text)).toBe("text");
    expect(tabOf({ type: "section", id: "inspector.frame" }, video)).toBe("frame");
    expect(tabOf({ type: "section", id: "inspector.effects" }, video)).toBe("effects");
  });

  it("les effets d'un texte sont dans Cadre ; la dose d'un calque d'effets dans Effets", () => {
    expect(tabOf({ type: "section", id: "inspector.effects" }, text)).toBe("frame");
    expect(tabOf({ type: "section", id: "inspector.frame" }, ["effects", "animation"])).toBe(
      "effects",
    );
  });

  it("une ligne (entrée, fondu, vitesse) est dans Animation, ou dans Son pour un son", () => {
    expect(tabOf({ type: "row", id: "entry:t" }, text)).toBe("animation");
    expect(tabOf({ type: "pin", kind: "fade" }, video)).toBe("animation");
    expect(tabOf({ type: "pin", kind: "fade" }, ["sound", "effects"])).toBe("sound");
    expect(tabOf({ type: "section", id: "inspector.voice" }, ["sound", "effects"])).toBe("effects");
  });

  it("Animer mène à « Entrée et sortie » quand rien n'est animé, Effets d'un son à sa voix", () => {
    const context: FocusContext = { blocks: ["frame", "animation"], rows: [], pinnable: [] };
    expect(resolveFocus("animation", context)).toEqual({
      type: "section",
      id: "inspector.animation",
    });
    const sound: FocusContext = { blocks: ["sound"], rows: [], pinnable: ["fade"] };
    expect(resolveFocus("effects", sound)).toEqual({ type: "section", id: "inspector.voice" });
  });
});
