import darkLoop from "../../assets/brand/reel-square-dark-loop.webp";
import darkPoster from "../../assets/brand/reel-square-dark-poster.png";
import lightLoop from "../../assets/brand/reel-square-light-loop.webp";
import lightPoster from "../../assets/brand/reel-square-light-poster.png";
import { useStore } from "../../lib/store";
import { resolvedThemeStore } from "../../styles/theme";

/**
 * La bobine de la marque (images exportées du site par `just brand-reel`, jamais de 3D en direct dans l'app :
 * budget mémoire, et pas de second contexte GPU à côté de wgpu). Boucle WebP animée avec transparence ; mouvement
 * réduit = image fixe (choisie par le navigateur, sans JS). Seulement à l'accueil et à la connexion, jamais dans
 * l'espace de montage. Décorative.
 */
export function ReelArt({
  className = "",
  tone,
}: {
  className?: string;
  /** Force la version claire ou sombre (sur un billet, toujours sombre). Sinon : le thème. */
  tone?: "light" | "dark";
}) {
  const theme = useStore(resolvedThemeStore);
  const [loop, poster] =
    (tone ?? theme) === "light" ? [lightLoop, lightPoster] : [darkLoop, darkPoster];
  return (
    // La pellicule entre par la droite et sort par le bas : elle s'efface sur ces deux bords au lieu d'être coupée net.
    <picture
      aria-hidden
      className={`pointer-events-none block select-none [mask-composite:intersect] [mask-image:linear-gradient(to_bottom,#000_70%,transparent),linear-gradient(to_left,transparent,#000_14%)] ${className}`}
    >
      <source media="(prefers-reduced-motion: reduce)" srcSet={poster} />
      <img src={loop} alt="" draggable={false} className="block h-full w-full" />
    </picture>
  );
}
