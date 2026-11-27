import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Command_Deserialize, ContextRef } from "../../bindings";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import { agentButtonClass, agentButtonState, mouthOpen } from "./AgentButton";
import { mentionQuery } from "./AgentSidebar";
import { AgentKey, DOUBLE_MS, HOLD_MS } from "./agentKey";
import { buildView, sameView } from "./agentView";
import { commandTarget } from "./commandTargets";
import { type ChatMessage, describeFailure, historyOf, parseConversations } from "./conversation";
import {
  cursorRead,
  cursorStore,
  HIDE_AFTER_MS,
  hideCursor,
  MCP_IDLE_HIDE_MS,
  MOVE_MS,
  mcpCursorRead,
  pendingTimers,
  replay,
  skipReplay,
} from "./cursor";
import { parseHesitations } from "./SilenceDialog";

const rect = (x: number) => ({ x, y: 10, width: 40, height: 20 });
/** Résolveur simulé : chaque clip `cN` est à x = N × 100. */
const resolve = (ref: ContextRef) =>
  ref.kind === "clip" && ref.clip.startsWith("c") ? rect(Number(ref.clip.slice(1)) * 100) : null;
const step = (id: string) => ({ refs: [{ kind: "clip", clip: id } as ContextRef], label: id });

describe("curseur « Bobine »", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    hideCursor();
  });
  afterEach(() => vi.useRealTimers());

  it("rejoue chaque commande, un déplacement de 150 à 250 ms par cible, puis s'efface", () => {
    expect(MOVE_MS).toBeGreaterThanOrEqual(150);
    expect(MOVE_MS).toBeLessThanOrEqual(250);
    replay([step("c1"), step("c2"), step("c3")], "Bobine", resolve, false);
    vi.advanceTimersByTime(0);
    expect(cursorStore.get()).toMatchObject({ status: "replaying", step: 0, x: 116 });
    vi.advanceTimersByTime(MOVE_MS);
    expect(cursorStore.get()).toMatchObject({ step: 1, x: 216 });
    vi.advanceTimersByTime(MOVE_MS);
    expect(cursorStore.get()).toMatchObject({ step: 2, highlight: rect(300) });
    vi.advanceTimersByTime(MOVE_MS + HIDE_AFTER_MS);
    expect(cursorStore.get().status).toBe("hidden");
  });

  it("les commandes sans cible visible ne déplacent pas le curseur", () => {
    replay([step("x"), step("c2")], "Bobine", resolve, false);
    vi.advanceTimersByTime(0);
    expect(cursorStore.get().step).toBe(1);
  });

  it("« Passer » saute le rejeu", () => {
    replay([step("c1"), step("c2"), step("c3")], "Bobine", resolve, false);
    vi.advanceTimersByTime(0);
    skipReplay();
    expect(cursorStore.get().status).toBe("hidden");
    expect(pendingTimers()).toBe(0);
  });

  it("avec reduced-motion, pas de rejeu : il se pose sur la dernière cible", () => {
    replay([step("c1"), step("c2")], "Bobine", resolve, true);
    expect(cursorStore.get()).toMatchObject({ status: "done", step: 1 });
  });

  it("au repos, aucun minuteur : coût nul", () => {
    replay([step("c1")], "Bobine", resolve, false);
    vi.runAllTimers();
    expect(cursorStore.get().status).toBe("hidden");
    expect(pendingTimers()).toBe(0);
  });

  it("une lecture du client MCP montre son nom", () => {
    cursorRead([{ kind: "clip", clip: "c4" }], "lit le transcript", "Claude Desktop", resolve);
    expect(cursorStore.get()).toMatchObject({ name: "Claude Desktop", status: "reading", x: 416 });
  });

  it("après une lecture du client MCP, il reste sur place puis s'efface sans nouvelle activité", () => {
    mcpCursorRead([{ kind: "clip", clip: "c4" }], "lit le transcript", "Claude Desktop", resolve);
    vi.advanceTimersByTime(MCP_IDLE_HIDE_MS - 1);
    expect(cursorStore.get().status).toBe("reading");
    // Une nouvelle lecture repousse l'effacement.
    mcpCursorRead([{ kind: "clip", clip: "c2" }], "lit la timeline", "Claude Desktop", resolve);
    vi.advanceTimersByTime(MCP_IDLE_HIDE_MS - 1);
    expect(cursorStore.get()).toMatchObject({ status: "reading", x: 216 });
    vi.advanceTimersByTime(1);
    expect(cursorStore.get().status).toBe("hidden");
    expect(pendingTimers()).toBe(0);
  });
});

describe("Ctrl+< : trois gestes sur la même touche", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  function setup() {
    const log: string[] = [];
    const key = new AgentKey({
      toggle: () => log.push("toggle"),
      startListening: (handsFree) => log.push(handsFree ? "handsFree" : "talk"),
      stopListening: () => log.push("stop"),
    });
    return { key, log };
  }

  it("appui bref : déplie et focus (un second appui plus tard replie)", () => {
    const { key, log } = setup();
    key.down(0);
    key.up(100);
    key.down(1000);
    key.up(1100);
    expect(log).toEqual(["toggle", "toggle"]);
  });

  it("maintien : parle tant que la touche est maintenue, envoi au relâchement", () => {
    const { key, log } = setup();
    key.down(0);
    vi.advanceTimersByTime(HOLD_MS);
    expect(log).toEqual(["talk"]);
    expect(key.listening).toBe(true);
    key.up(2000);
    expect(log).toEqual(["talk", "stop"]);
  });

  it("double appui : mains libres jusqu'à un nouvel appui", () => {
    const { key, log } = setup();
    key.down(0);
    key.up(80);
    key.down(80 + DOUBLE_MS / 2);
    key.up(80 + DOUBLE_MS / 2 + 60);
    expect(log).toEqual(["toggle", "handsFree"]);
    expect(key.listening).toBe(true);
    key.down(5000);
    expect(log).toEqual(["toggle", "handsFree", "stop"]);
  });

  it("Échap pendant l'écoute remet la touche au repos", () => {
    const { key } = setup();
    key.down(0);
    vi.advanceTimersByTime(HOLD_MS);
    key.reset();
    expect(key.listening).toBe(false);
  });
});

describe("bouton agent", () => {
  it("montre l'état : écoute, réflexion, proposition prête, inactif", () => {
    const base = { listening: false, running: false, proposalReady: false };
    expect(agentButtonState(base)).toBe("idle");
    expect(agentButtonState({ ...base, listening: true, running: true })).toBe("listening");
    expect(agentButtonState({ ...base, running: true })).toBe("thinking");
    expect(agentButtonState({ ...base, proposalReady: true })).toBe("ready");
  });

  it("immobile au repos : seule la réflexion anime le dégradé", () => {
    for (const state of ["idle", "listening", "ready"] as const)
      expect(agentButtonClass(state)).not.toMatch(/sweep|running|animate/);
    expect(agentButtonClass("thinking")).toContain("ai-gradient-sweep");
  });

  it("la bouche de Bob s'ouvre avec le niveau du micro", () => {
    expect(mouthOpen(1)).toBeGreaterThan(mouthOpen(0));
    expect(mouthOpen(2)).toBe(1);
  });
});

describe("cible d'une commande (rejeu, clic dans la liste)", () => {
  const p = project([track("v1", "video", [clip("a", "m", 10, 5)])]);

  it("un réglage de clip vise le clip et son début", () => {
    const c: Command_Deserialize = { type: "SetClipProp", clip: "a", prop: "opacity", value: 0.5 };
    expect(commandTarget(c, p)).toEqual({ refs: [{ kind: "clip", clip: "a" }], time: s(10) });
  });

  it("un texte ajouté vise sa piste et son instant, un style vise les clips touchés (V3)", () => {
    const add: Command_Deserialize = {
      type: "AddTextClip",
      id: "t",
      track: "v1",
      at: s(3),
      text: "Titre",
    };
    expect(commandTarget(add, p)).toEqual({ refs: [{ kind: "track", track: "v1" }], time: s(3) });
    const style: Command_Deserialize = { type: "SetTextStyle", clips: ["a"], style: {} };
    expect(commandTarget(style, p)).toEqual({ refs: [{ kind: "clip", clip: "a" }], time: s(10) });
  });

  it("un keyframe vise le keyframe, à son temps sur la timeline", () => {
    const c: Command_Deserialize = {
      type: "SetKeyframe",
      clip: "a",
      prop: "scale",
      time: s(1),
      value: 1.2,
      easing: null,
    };
    expect(commandTarget(c, p).time).toBe(s(11));
    expect(commandTarget(c, p).refs[0]).toEqual({
      kind: "keyframe",
      clip: "a",
      prop: "scale",
      time: s(1),
    });
  });

  it("un retrait de plage vise la plage", () => {
    const c: Command_Deserialize = {
      type: "RippleDeleteRange",
      start: s(2),
      end: s(4),
      tracks: ["v1"],
      id_prefix: "x",
    };
    expect(commandTarget(c, p)).toEqual({
      refs: [{ kind: "range", start: s(2), end: s(4) }],
      time: s(2),
    });
  });
});

describe("conversation suivie", () => {
  const user = (text: string): ChatMessage => ({ id: text, role: "user", text, chips: [] });
  const agent = (text: string, extra: Partial<ChatMessage> = {}): ChatMessage =>
    ({
      id: `a-${text}`,
      role: "agent",
      text,
      steps: [],
      streaming: false,
      error: false,
      proposal: null,
      credits: null,
      ...extra,
    }) as ChatMessage;

  it("les échanges précédents partent au modèle, avec ce qu'est devenue chaque proposition", () => {
    const history = historyOf([
      user("Mets la musique à −18 dB"),
      agent("C'est proposé.", {
        proposal: { label: "Musique à −18 dB", count: 1, status: "pending" },
      }),
      user("Combien dure l'intro ?"),
      agent("8 secondes."),
      user("en cours"),
      agent("", { streaming: true }),
    ]);
    expect(history).toEqual([
      {
        user: "Mets la musique à −18 dB",
        assistant:
          'C\'est proposé. [Proposed transaction "Musique à −18 dB" (1 commands): still in preview, not applied]',
      },
      { user: "Combien dure l'intro ?", assistant: "8 secondes." },
    ]);
  });

  it("un journal abîmé ou d'une autre version ne donne aucune conversation", () => {
    expect(parseConversations("{pas du json")).toEqual([]);
    expect(parseConversations(JSON.stringify({ version: 99, conversations: [] }))).toEqual([]);
    const ok = { version: 1, conversations: [{ id: "c", createdAt: 1, messages: [] }] };
    expect(parseConversations(JSON.stringify(ok))).toHaveLength(1);
  });

  it("la mention @ est reconnue au curseur", () => {
    expect(mentionQuery("anime @inter")).toBe("inter");
    expect(mentionQuery("@")).toBe("");
    expect(mentionQuery("mail@exemple")).toBeNull();
    expect(mentionQuery("anime @inter puis")).toBeNull();
  });
});

describe("échec d'une demande à l'agent", () => {
  it("garde le détail technique à part et propose de réessayer après une erreur réseau", () => {
    const failure = describeFailure({ code: "network", detail: "error sending request for url" });
    expect(failure.text).not.toContain("error sending request");
    expect(failure.detail).toBe("error sending request for url");
    expect(failure.retryable).toBe(true);
  });

  it("ne propose pas de réessayer quand la clé manque", () => {
    expect(describeFailure({ code: "missing_key", detail: "" }).retryable).toBe(false);
  });

  it("n'affiche jamais « [object Object] » pour une erreur inconnue", () => {
    const failure = describeFailure({ reason: 42 });
    expect(failure.text).not.toContain("[object Object]");
    expect(failure.text).not.toContain("{{");
    expect(failure.detail).toBe('{"reason":42}');
  });
});

describe("vue de l'agent", () => {
  it("deux vues aux mêmes valeurs sont identiques, même reconstruites", () => {
    const view = buildView();
    expect(sameView(view, { ...view, voice: { ...view.voice } })).toBe(true);
    expect(sameView(view, { ...view, running: !view.running })).toBe(false);
  });
});

describe("liste des hésitations", () => {
  it("découpe aux virgules et ignore les vides", () => {
    expect(parseHesitations("euh, ben ,, bah ")).toEqual(["euh", "ben", "bah"]);
    expect(parseHesitations("euh,")).toEqual(["euh"]);
  });
});
