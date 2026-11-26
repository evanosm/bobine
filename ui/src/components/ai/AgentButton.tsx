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

/** Bouche de Bob selon l'état (l'écoute est une ellipse à part, ouverte par le micro). */
const MOUTHS: Record<Exclude<AgentButtonState, "listening">, string> = {
  idle: "M9 15.2q3 2.2 6 0",
  thinking: "M10 16h4",
  ready: "M8.4 14.6q3.6 3.4 7.2 0",
};

/**
 * Bob, l'agent : la tuile au dégradé est sa tête, deux yeux et une bouche en blanc. Animé en
 * transform seulement (`.bob-*` dans `index.css`, coupé en mouvement réduit et pendant la
 * lecture) : il cligne au repos, regarde de côté quand il réfléchit, ouvre la bouche au rythme
 * du micro, sourit les yeux plissés quand une proposition attend.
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
      {state === "listening" ? (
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
      ) : (
        <path className="bob-mouth" d={MOUTHS[state]} />
      )}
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
  size?: "sm" | "md";
}) {
  const box = size === "sm" ? "h-6 w-6" : "h-8 w-8";
  return (
    <span
      aria-hidden
      data-state={state}
      className={`bob-head relative flex ${box} shrink-0 items-center justify-center rounded-[34%] text-white ${agentButtonClass(state)}`}
    >
      <BobFace state={state} px={size === "sm" ? 20 : 26} />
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
  tour,
}: {
  state: AgentButtonState;
  label: string;
  onClick: () => void;
  /** Ancrage de la découverte (`data-tour`), quand ce bouton est la porte d'entrée de l'agent. */
  tour?: string | undefined;
}) {
  return (
    <Tooltip label={label} actionId="ai.agent">
      <button
        type="button"
        aria-label={label}
        data-state={state}
        data-tour={tour}
        onClick={onClick}
        className="press relative flex shrink-0 rounded-md"
      >
        <AgentGlyph state={state} />
      </button>
    </Tooltip>
  );
}
