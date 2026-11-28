import { type ReactNode, useEffect, useState } from "react";
import { useStoreSelector } from "../../lib/store";
import { effectThumbsStore, type ThumbImage } from "../../project/effectThumbs";

/**
 * L'image d'une vignette rendue par le moteur sur le plan en cours (`startPlanThumbs`). Une
 * nouvelle image se pose AU-DESSUS de l'ancienne, invisible, et apparaît en fondu une fois
 * décodée ; l'ancienne part ensuite : jamais de vignette vide entre deux rendus. Une boucle de
 * mouvement est une bande d'images que le CSS fait défiler. Sans image : `fallback` (ou le fond
 * neutre), jamais un dessin qui imite l'effet.
 */
export function PlanThumb({
  id,
  className = "",
  fallback,
}: {
  id: string;
  className?: string;
  fallback?: ReactNode;
}) {
  const image = useStoreSelector(effectThumbsStore, (images) => images[id]);
  const [layers, setLayers] = useState<{ image: ThumbImage; loaded: boolean }[]>([]);
  useEffect(() => {
    setLayers((current) => {
      if (!image) return [];
      if (current.at(-1)?.image === image) return current;
      // L'image affichée (la dernière chargée) reste dessous jusqu'au fondu de la nouvelle.
      return [...current.filter((l) => l.loaded).slice(-1), { image, loaded: false }];
    });
  }, [image]);
  const loaded = (shown: ThumbImage) =>
    setLayers((current) => current.map((l) => (l.image === shown ? { ...l, loaded: true } : l)));
  const faded = (shown: ThumbImage) =>
    setLayers((current) => current.slice(current.findIndex((l) => l.image === shown)));
  return (
    <div className={`effect-thumb ${className}`} aria-hidden>
      {layers.length === 0 && fallback}
      {layers.map(({ image: layer, loaded: isLoaded }) => {
        const loop = layer.frames > 1;
        return (
          <img
            key={layer.src}
            src={layer.src}
            alt=""
            draggable={false}
            data-loaded={isLoaded}
            onLoad={() => loaded(layer)}
            onTransitionEnd={() => faded(layer)}
            className={loop ? "effect-thumb-img effect-thumb-loop" : "effect-thumb-img"}
            style={
              loop
                ? {
                    width: `${layer.frames * 100}%`,
                    animationDuration: `${layer.durationMs}ms`,
                    animationTimingFunction: `steps(${layer.frames})`,
                  }
                : undefined
            }
          />
        );
      })}
    </div>
  );
}
