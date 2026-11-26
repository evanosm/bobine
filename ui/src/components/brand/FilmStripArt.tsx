import { m, useReducedMotion } from "motion/react";
import { IS_MAC } from "../../actions/shortcuts";
import darkMov from "../../assets/brand/reel-strip-dark-loop.mov";
import darkWebm from "../../assets/brand/reel-strip-dark-loop.webm";
import darkPoster from "../../assets/brand/reel-strip-dark-poster.png";
import lightMov from "../../assets/brand/reel-strip-light-loop.mov";
import lightWebm from "../../assets/brand/reel-strip-light-loop.webm";
import lightPoster from "../../assets/brand/reel-strip-light-poster.png";
import { useStore } from "../../lib/store";
import { EASE_OUT } from "../../styles/motion";
import { resolvedThemeStore } from "../../styles/theme";

/**
 * La pellicule de la marque en bande horizontale avec les photos (cadrage `strip` exporté par `just brand-reel`,
 * jamais de 3D en direct dans l'app), sur une aura rouge. Fond du bas de l'accueil : elle s'efface vers le haut et
 * déborde du bas (le parent coupe). VIDÉO avec transparence, décodée par le GPU (un WebP animé de cette taille
 * saccadait) : HEVC sous macOS (WKWebView), VP9 ailleurs (WebView2, WebKitGTK) ; aucune des deux ne lit l'autre avec
 * sa transparence. Mouvement réduit = image fixe, aura immobile. Décorative.
 */
export function FilmStripArt({ className = "" }: { className?: string }) {
  const theme = useStore(resolvedThemeStore);
  const reduced = useReducedMotion() ?? false;
  const light = theme === "light";
  const poster = light ? lightPoster : darkPoster;
  const video = IS_MAC ? (light ? lightMov : darkMov) : light ? lightWebm : darkWebm;
  return (
    <div aria-hidden className={`pointer-events-none select-none ${className}`}>
      {/* Aura : lumière rouge diffuse sous la pellicule, qui respire lentement. */}
      <m.div
        className="absolute inset-x-[4%] -top-[6%] bottom-0 bg-[radial-gradient(55%_60%_at_50%_58%,color-mix(in_oklab,var(--color-accent)_38%,transparent),transparent)]"
        initial={{ opacity: 0.7 }}
        animate={reduced ? { opacity: 0.85 } : { opacity: [0.7, 1, 0.7] }}
        transition={reduced ? { duration: 0 } : { duration: 9, repeat: Infinity, ease: EASE_OUT }}
      />
      <div className="relative opacity-55 [mask-image:linear-gradient(to_bottom,transparent,#000_45%)]">
        {reduced ? (
          <img src={poster} alt="" draggable={false} className="block h-auto w-full" />
        ) : (
          <video
            key={video}
            src={video}
            poster={poster}
            autoPlay
            loop
            muted
            playsInline
            disablePictureInPicture
            className="block h-auto w-full"
          />
        )}
      </div>
    </div>
  );
}
