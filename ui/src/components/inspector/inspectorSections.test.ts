import { describe, expect, it } from "vitest";
import type { Clip, Track } from "../../bindings";
import type { AppliedRow } from "./appliedRows";
import { blocksFor, type FocusContext, resolveFocus } from "./inspectorSections";
import type { Selected } from "./PropField";

type Source = "media" | "text" | "shape";

function pick(id: string, source: Source, kind: Track["kind"] = "video"): Selected {
  const clip = { id, source: { type: source }, props: {} } as unknown as Clip;
  const track = { id: `t-${kind}`, kind, clips: [clip] } as unknown as Track;
  return { clip, track };
}

describe("blocs fixes de l'Inspector", () => {
  it("une vidéo seule n'a que le Cadre (le reste est dans la pile)", () => {
    expect(blocksFor([pick("v", "media")])).toEqual(["frame"]);
  });

  it("une forme seule commence par son Style (géométrie, couleurs), puis son Cadre", () => {
    expect(blocksFor([pick("s", "shape")])).toEqual(["style", "frame"]);
  });

  it("un texte commence par son Style, puis son Cadre", () => {
    expect(blocksFor([pick("t", "text")])).toEqual(["style", "frame"]);
  });

  it("un son a le bloc Son, sans Cadre", () => {
    expect(blocksFor([pick("a", "media", "audio")])).toEqual(["sound"]);
  });

  it("une vidéo et son audio liés : Cadre puis Son", () => {
    expect(blocksFor([pick("v", "media"), pick("a", "media", "audio")])).toEqual([
      "frame",
      "sound",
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

  it("l'animation mène au menu Ajouter quand rien n'est appliqué", () => {
    expect(resolveFocus("keyframes", video)).toEqual({ type: "add" });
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
