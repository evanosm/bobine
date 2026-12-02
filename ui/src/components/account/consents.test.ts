import { describe, expect, it } from "vitest";
import type { Consents_Serialize as Consents } from "../../bindings";
import { usageToFollow } from "./account";

const consents = (usage: boolean | null): Consents => ({
  terms_version: "2026-11-29",
  terms_accepted_at: "2026-11-29T10:00:00Z",
  terms_current: "2026-11-29",
  required: false,
  cloud: true,
  cloud_at: "2026-11-29T10:00:00Z",
  usage,
  usage_at: usage === null ? null : "2026-11-29T10:00:00Z",
  news: false,
  video: false,
});

describe("mesure d'usage suivie depuis le compte", () => {
  it("prend le choix du compte quand l'appareil n'a pas répondu ou a répondu autrement", () => {
    expect(usageToFollow(consents(true), null)).toBe(true);
    expect(usageToFollow(consents(false), true)).toBe(false);
  });

  it("ne change rien quand le compte n'a jamais été interrogé, sans compte ou déjà aligné", () => {
    // `usage: null` : la carte de l'accueil reste posée.
    expect(usageToFollow(consents(null), null)).toBeNull();
    expect(usageToFollow(null, null)).toBeNull();
    expect(usageToFollow(consents(true), true)).toBeNull();
  });
});
