import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Clip, Command_Deserialize, Track } from "../../bindings";
import i18n from "../../i18n";
import { DEFAULT_DUCKING, duckUnderVoiceCommands, setTrackDucking } from "../sound/ducking";
import { setTrackRole, TrackDuckingControls } from "./TrackVolume";

const sent: { label: string; list: Command_Deserialize[] }[] = [];
vi.mock("../../project/dispatch", () => ({
  run: async (label: string, list: Command_Deserialize[]) => {
    sent.push({ label, list });
    return true;
  },
}));

/** Une piste son ; `linked` : ses clips sont liés à une image (le son d'une interview). */
function track(id: string, patch: Partial<Track> = {}, linked = false): Track {
  const clip = { id: `${id}-c`, link: linked ? "l" : null } as unknown as Clip;
  return {
    id,
    kind: "audio",
    name: id,
    muted: false,
    solo: false,
    locked: false,
    volume_db: 0,
    pan: 0,
    clips: [clip],
    transitions: [],
    ...patch,
  };
}

beforeEach(async () => {
  sent.length = 0;
  await i18n.changeLanguage("fr");
});

describe("baisser sous la voix (ducking de piste)", () => {
  it("chaque réglage du menu est une seule commande de piste, donc une étape d'annulation", () => {
    setTrackDucking(track("a2"), { amount_db: -18 });
    expect(sent).toHaveLength(1);
    expect(sent[0]?.label).toBe("mixer.history.duckingSetting");
    expect(sent[0]?.list).toEqual([
      expect.objectContaining({ type: "SetTrackState", track: "a2", ducking: { amount_db: -18 } }),
    ]);
  });

  it("choisir le rôle Musique fait baisser la piste sous la voix, dans la même étape", () => {
    setTrackRole(track("a2"), "music");
    expect(sent[0]?.list).toEqual([
      expect.objectContaining({ role: "music", ducking: { enabled: true } }),
    ]);
    // Un ducking déjà réglé (même coupé à la main) n'est pas rallumé.
    setTrackRole(track("a3", { ducking: { ...DEFAULT_DUCKING, amount_db: -20 } }), "music");
    expect(sent[1]?.list).toEqual([expect.objectContaining({ role: "music", ducking: null })]);
  });

  it("le menu montre l'interrupteur, et les réglages seulement quand il est allumé", () => {
    const off = renderToStaticMarkup(<TrackDuckingControls track={track("a2")} />);
    expect(off).toContain('role="switch"');
    expect(off).toContain('aria-checked="false"');
    expect(off).not.toContain('type="range"');
    const on = renderToStaticMarkup(
      <TrackDuckingControls
        track={track("a2", { ducking: { ...DEFAULT_DUCKING, enabled: true } })}
      />,
    );
    expect(on).toContain('aria-checked="true"');
    expect(on.match(/type="range"/g)).toHaveLength(3);
    expect(on).toContain("-12 dB");
    expect(on).toContain("50 ms");
    expect(on).toContain("500 ms");
  });

  it("une piste de voix ne peut pas baisser sous elle-même", () => {
    const html = renderToStaticMarkup(
      <TrackDuckingControls track={track("a1", { role: "voice" })} />,
    );
    expect(html).toContain("disabled");
    expect(html).toContain(i18n.t("ducking.isVoice"));
  });

  it("l'action marque la voix et fait baisser les autres pistes son en une transaction", () => {
    const list = duckUnderVoiceCommands([track("a1", {}, true), track("a2")]);
    expect(list).toEqual([
      expect.objectContaining({ track: "a1", role: "voice", ducking: null }),
      expect.objectContaining({ track: "a2", role: null, ducking: { enabled: true } }),
    ]);
    // Sans voix devinable ni autre piste : rien à faire.
    expect(duckUnderVoiceCommands([track("a2")])).toBeNull();
  });
});
