import { describe, expect, it } from "vitest";
import type { Clip, Command_Deserialize, Sequence } from "../bindings";
import type { ClipboardGroup } from "../state/selection";
import {
  type AttributeChoice,
  attributeSource,
  attributeTargets,
  availableParts,
  pasteAttributesCommands,
} from "./pasteAttributes";

function clip(id: string, type = "media", props: Record<string, unknown> = {}): Clip {
  return { id, source: { type, id: "m" }, props } as unknown as Clip;
}

const fx = { id: "fx1", kind: "gaussian_blur", enabled: true, seed: 0, params: {}, options: {} };
const source = clip("src", "media", {
  effects: [fx],
  speed: { type: "constant", rate: 2 },
  speed_sound: "mute",
});
const sequence = {
  tracks: [
    {
      id: "v1",
      kind: "video",
      clips: [source, clip("a"), clip("title", "text"), clip("nul", "null")],
    },
    { id: "a1", kind: "audio", clips: [clip("sound")] },
  ],
} as unknown as Sequence;

const all: AttributeChoice = { effects: true, transform: true, speed: true, masks: true };
const types = (list: Command_Deserialize[] | null) => list?.map((c) => c.type);

describe("coller les attributs", () => {
  it("prend comme source le premier clip vidéo copié encore dans la séquence", () => {
    const board = [
      [{ kind: "video", track: "v1", clip: clip("gone") }],
      [{ kind: "video", track: "v1", clip: source }],
    ] as unknown as ClipboardGroup[];
    expect(attributeSource(board, sequence)?.id).toBe("src");
    expect(attributeSource([], sequence)).toBeNull();
  });

  it("ne propose ni effets ni masques quand la source n'en a pas", () => {
    expect(availableParts(clip("plain"))).toEqual({
      effects: false,
      transform: true,
      speed: true,
      masks: false,
    });
    expect(availableParts(clip("t", "text")).speed).toBe(false);
  });

  it("vise la sélection des pistes vidéo sans la source", () => {
    const targets = attributeTargets(sequence, ["src", "a", "sound"], source);
    expect(targets.map((c) => c.id)).toEqual(["a"]);
  });

  it("met la vitesse avant la recopie, pour couper les keyframes à la nouvelle durée", () => {
    expect(types(pasteAttributesCommands(source, [clip("a")], all))).toEqual([
      "SetClipSpeed",
      "SetSpeedSound",
      "ReverseClip",
      "SetRetime",
      "PasteAttributes",
    ]);
  });

  it("ne donne la vitesse qu'aux médias et laisse un nul hors des effets", () => {
    const list = pasteAttributesCommands(source, [clip("title", "text"), clip("nul", "null")], all);
    expect(types(list)).toEqual(["PasteAttributes"]);
    const paste = list?.[0];
    expect(paste?.type === "PasteAttributes" && paste.clips).toEqual(["title"]);
  });

  it("ne rend rien quand aucune part n'est cochée", () => {
    const none: AttributeChoice = { effects: false, transform: false, speed: false, masks: false };
    expect(pasteAttributesCommands(source, [clip("a")], none)).toBeNull();
  });
});
