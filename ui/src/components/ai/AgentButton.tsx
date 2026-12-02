import { useEffect, useRef } from "react";
import { useStore } from "../../lib/store";
import { Tooltip } from "../ui/Tooltip";
import { voiceLevelStore } from "./agentView";

/**
 * Bouton de Bob, l'agent (V2, knowledge/12) : dans la pastille « Bob » et en tête de la
 * conversation. Dégradé IA, légère lueur. Il montre l'état de l'agent :
 * - inactif : Bob cligne des yeux de temps en temps (transform seul) ;
 * - à l'écoute : sa bouche s'ouvre au niveau du micro ;
 * - réflexion : balayage lent du dégradé ;
 * - proposition prête : pastille.
 */
export type AgentButtonState = "idle" | "listening" | "thinking" | "ready";

export function agentButtonState(input: {
  listening: boolean;
  running: boolean;
  proposalReady: boolean;
}): AgentButtonState {
  if (input.listening) return "listening";
  if (input.running) return "thinking";
  if (input.proposalReady) return "ready";
  return "idle";
}

/** Classes du fond selon l'état. Seule la réflexion anime le dégradé (testé). */
export function agentButtonClass(state: AgentButtonState): string {
  return state === "thinking" ? "ai-gradient-sweep ai-glow" : "ai-gradient ai-glow";
}

/** Ouverture de la bouche de Bob pendant l'écoute, selon le niveau du micro (0,25 à 1). */
export function mouthOpen(level: number): number {
  return 0.25 + Math.max(0, Math.min(1, level)) * 0.75;
}

/**
 * Le regard suit le pointeur (`--lx` / `--ly`, de -1 à 1, course pleine à partir de 320 px). Aucun coût tant que le
 * pointeur ne bouge pas.
 */
function useGaze() {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let frame = 0;
    const look = (e: PointerEvent) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const box = el.getBoundingClientRect();
        const dx = e.clientX - (box.left + box.width / 2);
        const dy = e.clientY - (box.top + box.height / 2);
        const k = 1 / Math.max(Math.hypot(dx, dy), 320);
        el.style.setProperty("--lx", (dx * k).toFixed(3));
        el.style.setProperty("--ly", (dy * k).toFixed(3));
      });
    };
    window.addEventListener("pointermove", look, { passive: true });
    return () => {
      window.removeEventListener("pointermove", look);
      cancelAnimationFrame(frame);
    };
  }, []);
  return ref;
}

/**
 * Bob, l'agent : une boule au dégradé de l'IA et deux yeux blancs qui suivent le pointeur (la même
 * que sur le site). Animé en transform seulement (`.bob-*` dans `index.css`, coupé en mouvement
 * réduit et pendant la lecture) : il cligne au repos ; quand il réfléchit, la matière tourne ; il
 * ouvre la bouche au rythme du micro et sourit les yeux plissés quand une proposition attend.
 */
function BobFace({ state, px }: { state: AgentButtonState; px: number }) {
  const level = useStore(voiceLevelStore);
  return (
    <svg
      width={px}
      height={px}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      className="bob"
      aria-hidden="true"
    >
      <g className="bob-eyes">
        {state === "ready" ? (
          <path d="M6.8 11.2l1.7-1.9 1.7 1.9M13.8 11.2l1.7-1.9 1.7 1.9" />
        ) : (
          <>
            <rect
              x="7.3"
              y="7.6"
              width="2.4"
              height="4.6"
              rx="1.2"
              fill="currentColor"
              stroke="none"
            />
            <rect
              x="14.3"
              y="7.6"
              width="2.4"
              height="4.6"
              rx="1.2"
              fill="currentColor"
              stroke="none"
            />
          </>
        )}
      </g>
      {state === "listening" && (
        <ellipse
          className="bob-mouth"
          cx="12"
          cy="16"
          rx="2"
          ry="1.8"
          fill="currentColor"
          stroke="none"
          style={{ transform: `scaleY(${mouthOpen(level).toFixed(3)})` }}
        />
      )}
      {state === "ready" && <path className="bob-mouth" d="M8.4 14.6q3.6 3.4 7.2 0" />}
    </svg>
  );
}

/**
 * La tête de Bob, sans bouton autour (la pastille « Bob » la pose dans la sienne), avec une
 * pastille quand une proposition attend.
 */
export function AgentGlyph({
  state,
  size = "md",
}: {
  state: AgentButtonState;
  size?: "xs" | "sm" | "md";
}) {
  const box = size === "xs" ? "h-4 w-4" : size === "sm" ? "h-6 w-6" : "h-8 w-8";
  const gaze = useGaze();
  return (
    <span
      ref={gaze}
      aria-hidden
      data-state={state}
      className={`bob-head relative flex ${box} shrink-0 items-center justify-center rounded-full text-white ${agentButtonClass(state)}`}
    >
      <BobFace state={state} px={size === "xs" ? 13 : size === "sm" ? 20 : 26} />
      {state === "ready" && (
        <span className="absolute -top-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-(--ticket-bg) bg-accent-solid" />
      )}
    </span>
  );
}

export function AgentButton({
  state,
  label,
  onClick,
}: {
  state: AgentButtonState;
  label: string;
  onClick: () => void;
}) {
  return (
    <Tooltip label={label} actionId="ai.agent">
      <button
        type="button"
        aria-label={label}
        data-state={state}
        onClick={onClick}
        className="press relative flex shrink-0 rounded-md"
      >
        <AgentGlyph state={state} />
      </button>
    </Tooltip>
  );
}
