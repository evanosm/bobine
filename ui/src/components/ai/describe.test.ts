import { beforeAll, describe, expect, it } from "vitest";
import type { Project } from "../../bindings";
import i18n from "../../i18n";
import { describeCommands } from "./describe";

const SECOND = 705_600_000;

/** Un projet minimal : une musique posée sur la piste A1. */
const project = {
  id: "p",
  format_version: 1,
  settings: {},
  media: [{ id: "music", path: "C:\\sons\\Musique.mp3", fingerprint: "f", info: null }],
  sequences: [
    {
      id: "s",
      name: "Séquence",
      tracks: [
        {
          id: "s.a1",
          kind: "audio",
          name: "A1",
          clips: [{ id: "m1", source: { type: "media", id: "music" } }],
        },
      ],
      markers: [],
    },
  ],
  active_sequence: "s",
} as unknown as Project;

describe("describeCommands", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("fr");
  });

  it("names the clip by its source file and formats the volume in dB", () => {
    const [line] = describeCommands(
      [{ type: "SetClipProp", clip: "m1", prop: "volume_db", value: -18 }],
      project,
    );
    expect(line).toBe("Volume de Musique.mp3 : −18 dB");
  });

  it("describes a ripple delete with its range and tracks", () => {
    const [line] = describeCommands(
      [
        {
          type: "RippleDeleteRange",
          tracks: ["s.a1"],
          start: 0,
          end: 12 * SECOND,
          id_prefix: "x",
        },
      ],
      project,
    );
    expect(line).toBe("Retirer de 0 s à 12 s et resserrer (A1)");
  });

  it("follows the interface language", async () => {
    await i18n.changeLanguage("en");
    const [line] = describeCommands(
      [{ type: "SetClipEnabled", clips: ["m1", "m2"], enabled: false }],
      project,
    );
    expect(line).toBe("Disable 2 clips");
    await i18n.changeLanguage("fr");
  });

  it("tells the motion design commands of apply_preset in plain words (0.6)", () => {
    const lines = describeCommands(
      [
        { type: "AddTrack", id: "ai-1-camera.track", kind: "video", index: 0, name: null },
        { type: "AddCamera", id: "ai-1-camera", track: "ai-1-camera.track", at: 0, duration: null },
        {
          type: "AddGroup",
          id: "ai-1-group",
          track: "s.a1",
          clips: ["m1", "m2", "m3"],
          layout: null,
        },
        { type: "SetGroupBackground", group: "ai-1-group", background: null },
        { type: "SetTextStyle", clips: ["m1"], style: { reveal_unit: "letter" } },
        { type: "AddTextClip", id: "t", track: "s.a1", at: SECOND, text: "Bobine  0.6" },
        { type: "AddBehavior", clips: ["m1"], behavior: "b1", kind: "wiggle" },
      ],
      project,
    );
    expect(lines.slice(1)).toEqual([
      "Ajouter une caméra à 0 s",
      "Grouper 3 clips",
      "Changer le fond du groupe",
      "Changer le style du texte de Musique.mp3",
      "Ajouter le texte « Bobine 0.6 » à 1 s",
      "Ajouter le comportement Tremblement à Musique.mp3",
    ]);
  });
});
