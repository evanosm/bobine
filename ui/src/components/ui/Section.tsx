import { type ReactNode, useEffect, useRef, useState } from "react";
import { useInspectorFocus } from "../../layout/inspectorFocus";
import "./animated.css";
import { ChevronDownIcon } from "./icons";
import { usePropLook } from "./propLook";
import { readSectionOpen, type SectionLevel, writeSectionOpen } from "./sectionMemory";

/** Dernière demande de focus traitée, par id de section (survit au démontage). */
const handledFocus = new Map<string, number>();

/**
 * Section repliable à niveau (refonte UI) : `essential` ouverte, `advanced` et `expert`
 * repliées, puis le choix de l'utilisateur est gardé par `id`. Une demande
 * `focusInspectorSection(id)` la déplie et la fait défiler jusqu'à être visible.
 */
export function Section({
  id,
  title,
  level = "essential",
  actions,
  children,
}: {
  /** Stable et unique dans l'app (`text.style`, `clip.fade`) : sert à la mémoire et au focus. */
  id: string;
  title: string;
  level?: SectionLevel;
  /** Boutons à droite du titre (réinitialiser, ajouter). */
  actions?: ReactNode;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(() => readSectionOpen(id, level));
  const element = useRef<HTMLElement>(null);
  const focus = useInspectorFocus();
  const propLook = usePropLook();

  const toggle = () => {
    writeSectionOpen(id, !open);
    setOpen(!open);
  };

  // Seul `nonce` déclenche : une demande ancienne ne rouvre pas une section repliée depuis.
  // Chaque demande n'est traitée qu'une fois, même si la section est remontée (nouvelle
  // sélection) ; une demande faite avant le montage (Inspector qui apparaît) l'est encore.
  const nonce = focus?.sectionId === id ? focus.nonce : null;
  useEffect(() => {
    if (nonce === null || handledFocus.get(id) === nonce) return;
    handledFocus.set(id, nonce);
    setOpen(true);
    element.current?.scrollIntoView({ block: "nearest" });
  }, [id, nonce]);

  // Inspector (Scène) : titre `.h4` (petit, gris, semi-gras), chevron à droite.
  if (propLook) {
    return (
      <section ref={element} data-section={id} className="pt-3">
        <div className="flex h-8 items-center gap-1">
          <button
            type="button"
            aria-expanded={open}
            onClick={toggle}
            className="no-press flex h-full min-w-0 flex-1 items-center gap-1.5 pl-1 text-left text-2xs font-semibold text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg"
          >
            <span className="truncate">{title}</span>
            <ChevronDownIcon
              size={12}
              className={`shrink-0 text-fg-subtle transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "" : "-rotate-90"}`}
              aria-hidden
            />
          </button>
          {actions}
        </div>
        <SectionBody open={open}>{children}</SectionBody>
      </section>
    );
  }

  return (
    <section ref={element} data-section={id} className="py-2">
      <div className="flex h-row items-center gap-1">
        <button
          type="button"
          aria-expanded={open}
          onClick={toggle}
          className={`no-press flex h-full min-w-0 flex-1 items-center gap-1.5 text-left text-base font-semibold transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg ${
            level === "essential" ? "text-fg" : "text-fg-muted"
          }`}
        >
          <ChevronDownIcon
            size={14}
            className={`shrink-0 transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "" : "-rotate-90"}`}
            aria-hidden
          />
          <span className="truncate">{title}</span>
        </button>
        {actions}
      </div>
      <SectionBody open={open}>{children}</SectionBody>
    </section>
  );
}

/** Un peu plus que `--dur-base` : fin du dépliage ou du repli. */
const SETTLE_MS = 220;

/**
 * Contenu qui se déplie en hauteur animée (`animated.css`, 0fr → 1fr) au lieu d'apparaître d'un
 * coup : les sections du dessous glissent au lieu de sauter. Un nouveau clic repart de la
 * hauteur en cours (transition CSS). Ouvert au montage : aucune animation.
 */
export function SectionBody({ open, children }: { open: boolean; children: ReactNode }) {
  const [mounted, setMounted] = useState(open);
  const [expanded, setExpanded] = useState(open);
  const [settled, setSettled] = useState(open);
  const first = useRef(true);

  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    setSettled(false);
    if (open) {
      setMounted(true);
      // Une image repliée d'abord, sinon la transition n'a pas de point de départ.
      const frame = requestAnimationFrame(() => setExpanded(true));
      const timer = setTimeout(() => setSettled(true), SETTLE_MS);
      return () => {
        cancelAnimationFrame(frame);
        clearTimeout(timer);
      };
    }
    setExpanded(false);
    const timer = setTimeout(() => setMounted(false), SETTLE_MS);
    return () => clearTimeout(timer);
  }, [open]);

  if (!mounted && !open) return null;
  return (
    <div className="section-body" data-expanded={expanded} data-settled={settled} inert={!open}>
      <div>
        <div className="flex flex-col gap-0.5">{children}</div>
      </div>
    </div>
  );
}
