import { useEffect, useState } from "react";
import { type AppStats_Serialize, commands } from "../../bindings";

export type Stats = AppStats_Serialize;

/** Interroge les mesures du backend toutes les `intervalMs` millisecondes. */
export function useStats(intervalMs = 500): Stats | null {
  const [stats, setStats] = useState<Stats | null>(null);

  useEffect(() => {
    let cancelled = false;
    const poll = async () => {
      try {
        const next = await commands.getStats();
        if (!cancelled) setStats(next);
      } catch {
        // backend pas encore prêt : on réessaiera au prochain tick
      }
    };
    void poll();
    const timer = window.setInterval(() => void poll(), intervalMs);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [intervalMs]);

  return stats;
}
