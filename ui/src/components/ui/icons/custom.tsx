import type { SVGProps } from "react";

/**
 * Icônes vidéo absentes d'Heroicons (knowledge/11 et 12, V0), dessinées à la main dans le même
 * style : formes PLEINES, grille de 20 px (variante mini), réduites telles quelles en 16 px.
 * `currentColor` partout : la couleur vient du texte, comme pour Heroicons.
 */
type SvgProps = SVGProps<SVGSVGElement>;

function Svg({ children, ...rest }: SvgProps) {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" aria-hidden="true" {...rest}>
      {children}
    </svg>
  );
}

/** Aimant (magnétisme de la timeline). */
export function MagnetGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M4 3h4v6.5a2 2 0 1 0 4 0V3h4v6.5a6 6 0 0 1-12 0V3Z" />
      <path d="M4 3h4v2.5H4zM12 3h4v2.5h-4z" opacity="0.55" />
    </Svg>
  );
}

/** Lame (outil de coupe). */
export function BladeGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M9 2h2v4H9zM9 14h2v4H9z" />
      <path d="M5 7h10v6H5z" opacity="0.55" />
      <path d="M9.25 6h1.5v8h-1.5z" />
    </Svg>
  );
}

/** Keyframe (losange). */
export function KeyframeGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M10 2.5 17.5 10 10 17.5 2.5 10Z" />
    </Svg>
  );
}

/** Keyframe absente à cet instant (losange creux). */
export function KeyframeOutlineGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path fillRule="evenodd" d="M10 2.5 17.5 10 10 17.5 2.5 10Zm0 3L5.5 10l4.5 4.5 4.5-4.5Z" />
    </Svg>
  );
}

/** Forme d'onde (audio). */
export function WaveformGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="8" width="2" height="4" rx="1" />
      <rect x="5.5" y="5" width="2" height="10" rx="1" />
      <rect x="9" y="2.5" width="2" height="15" rx="1" />
      <rect x="12.5" y="6" width="2" height="8" rx="1" />
      <rect x="16" y="8.5" width="2" height="3" rx="1" />
    </Svg>
  );
}

/** Piste / timeline (trois pistes décalées). */
export function TimelineGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="3" width="10" height="4" rx="1" />
      <rect x="6" y="8" width="12" height="4" rx="1" />
      <rect x="3" y="13" width="8" height="4" rx="1" />
    </Svg>
  );
}

/** Écouteurs (solo d'une piste). */
export function HeadphonesGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M10 3a7 7 0 0 0-7 7v5a2 2 0 0 0 2 2h1.5a1 1 0 0 0 1-1v-4.5a1 1 0 0 0-1-1H4.6a5.5 5.5 0 0 1 10.8 0h-1.9a1 1 0 0 0-1 1V16a1 1 0 0 0 1 1H15a2 2 0 0 0 2-2v-5a7 7 0 0 0-7-7Z" />
    </Svg>
  );
}

/** Outil Roll : deux clips qui partagent un point de montage. */
export function RollGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="5" width="7" height="10" rx="1" />
      <rect x="11" y="5" width="7" height="10" rx="1" />
      <path d="M9.25 2h1.5v16h-1.5z" />
    </Svg>
  );
}

/** Outil Slip : le contenu glisse dans un clip immobile. */
export function SlipGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M3 5h14a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Zm2.5 5 2.5 2.5v-5L5.5 10Zm9 0L12 7.5v5l2.5-2.5Z" />
    </Svg>
  );
}

/** Outil Slide : le clip glisse entre ses voisins. */
export function SlideGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <rect x="6" y="5" width="8" height="10" rx="1" />
      <path d="M1 10 4 7v6l-3-3ZM19 10l-3-3v6l3-3Z" />
    </Svg>
  );
}

/** Transcription (cartouche avec deux lignes). */
export function TranscriptGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M3 4h14a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Zm2 7.5v1.5h5v-1.5H5Zm6.5 0v1.5H15v-1.5h-3.5ZM5 9v1.5h3V9H5Zm4.5 0v1.5H15V9H9.5Z" />
    </Svg>
  );
}

/** Texte (grand T). */
export function TextGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M3 3h14v4h-2V5h-4v10h2v2H7v-2h2V5H5v2H3V3Z" />
    </Svg>
  );
}

/** Transitions (deux plans qui se chevauchent). */
export function TransitionGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="4" width="9" height="12" rx="1" opacity="0.55" />
      <rect x="9" y="4" width="9" height="12" rx="1" />
    </Svg>
  );
}

/** Viewer (écran avec triangle de lecture). */
export function ViewerGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M3 3h14a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Zm5 3.5v5l4.5-2.5L8 6.5ZM6 16.5h8V18H6z" />
    </Svg>
  );
}

/** Bobine (export terminé, layout Export). */
export function ReelGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path
        fillRule="evenodd"
        d="M10 2a8 8 0 1 0 0 16 8 8 0 0 0 0-16Zm0 2.5a1.75 1.75 0 1 1 0 3.5 1.75 1.75 0 0 1 0-3.5Zm-4.25 4a1.75 1.75 0 1 1 0 3.5 1.75 1.75 0 0 1 0-3.5Zm8.5 0a1.75 1.75 0 1 1 0 3.5 1.75 1.75 0 0 1 0-3.5ZM10 12a1.75 1.75 0 1 1 0 3.5A1.75 1.75 0 0 1 10 12Z"
      />
    </Svg>
  );
}

/** Rail replié de la sidebar (panneau à droite). */
export function SidebarGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M3 3h14a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Zm9 1.5v11h4.5v-11H12Z" />
    </Svg>
  );
}

/** Colonne de gauche (bibliothèque « Ajouter ») : le pendant de `SidebarGlyph`. */
export function LibraryGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M3 3h14a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Zm.5 1.5v11H8v-11H3.5Z" />
    </Svg>
  );
}

/** Point d'entrée (crochet ouvrant, dérush). */
export function MarkInGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M6 3h6v2.5H8.5v9H12V17H6V3Z" />
    </Svg>
  );
}

/** Point de sortie (crochet fermant, dérush). */
export function MarkOutGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M14 3H8v2.5h3.5v9H8V17h6V3Z" />
    </Svg>
  );
}

/* Boutons de fenêtre sous Windows (barre de titre native retirée) : traits fins de 1 px sur
 * une grille de 10 px, comme les glyphes de Windows 11. Dessinés au trait, pas en plein. */
function CaptionSvg({ children, ...rest }: SvgProps) {
  return (
    <svg
      viewBox="0 0 10 10"
      fill="none"
      stroke="currentColor"
      strokeWidth="1"
      shapeRendering="geometricPrecision"
      aria-hidden="true"
      {...rest}
    >
      {children}
    </svg>
  );
}

/** Réduire la fenêtre. */
export function WindowMinimizeGlyph(props: SvgProps) {
  return (
    <CaptionSvg {...props}>
      <path d="M0 5.5h10" />
    </CaptionSvg>
  );
}

/** Agrandir la fenêtre. */
export function WindowMaximizeGlyph(props: SvgProps) {
  return (
    <CaptionSvg {...props}>
      <rect x="0.5" y="0.5" width="9" height="9" rx="1" />
    </CaptionSvg>
  );
}

/** Restaurer la fenêtre agrandie (deux cadres décalés). */
export function WindowRestoreGlyph(props: SvgProps) {
  return (
    <CaptionSvg {...props}>
      <rect x="0.5" y="2.5" width="7" height="7" rx="1" />
      <path d="M2.5 0.5h6a1 1 0 0 1 1 1v6" />
    </CaptionSvg>
  );
}

/** Fermer la fenêtre. */
export function WindowCloseGlyph(props: SvgProps) {
  return (
    <CaptionSvg {...props}>
      <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" />
    </CaptionSvg>
  );
}

/** Masque rectangle (0.3) : un cadre plein, l'intérieur adouci. */
export function MaskRectGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path
        fillRule="evenodd"
        d="M3 4.5A1.5 1.5 0 0 1 4.5 3h11A1.5 1.5 0 0 1 17 4.5v11a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 15.5v-11ZM5 5v10h10V5H5Z"
      />
      <path d="M6.5 6.5h7v7h-7z" opacity="0.4" />
    </Svg>
  );
}

/** Masque ellipse (0.3). */
export function MaskEllipseGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path
        fillRule="evenodd"
        d="M10 3a7 7 0 1 1 0 14 7 7 0 0 1 0-14Zm0 2a5 5 0 1 0 0 10 5 5 0 0 0 0-10Z"
      />
      <circle cx="10" cy="10" r="3.5" opacity="0.4" />
    </Svg>
  );
}

/** Masque polygone (barre d'outils du viewer) : un hexagone, l'intérieur adouci. */
export function MaskPolygonGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path
        fillRule="evenodd"
        d="m10 2.5 6.5 3.75v7.5L10 17.5l-6.5-3.75v-7.5L10 2.5Zm0 2.3L5.5 7.4v5.2l4.5 2.6 4.5-2.6V7.4L10 4.8Z"
      />
      <path d="m10 7 2.6 1.5v3L10 13l-2.6-1.5v-3L10 7Z" opacity="0.4" />
    </Svg>
  );
}

/** Masque étoile (barre d'outils du viewer). */
export function MaskStarGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path
        fillRule="evenodd"
        d="m10 2 2.35 4.9 5.35.7-3.9 3.7 1 5.3L10 14l-4.8 2.6 1-5.3-3.9-3.7 5.35-.7L10 2Zm0 4.6-1.05 2.2-2.4.3 1.75 1.65-.45 2.4L10 12l2.15 1.15-.45-2.4 1.75-1.65-2.4-.3L10 6.6Z"
      />
    </Svg>
  );
}

/** Outil Sélection (barre d'outils du viewer) : la flèche du pointeur. */
export function SelectArrowGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M5 2.5 15.5 11l-4.6.6 2.6 5-2 1-2.6-5.1L5 15.9V2.5Z" />
    </Svg>
  );
}

/** Plume (tracé de masque, 0.3). */
export function PenGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <path d="M10 2.5 15 9l-3 7H8L5 9l5-6.5Zm0 4.25a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z" />
      <path d="M8 17h4v1.5H8z" opacity="0.55" />
    </Svg>
  );
}

/**
 * Signe de Bob (Scène, 2026-11-27) : la bobine du logo, pleine, en `currentColor`. Remplace les
 * étincelles partout où l'app parle de Bob ou d'une action de l'IA.
 */
export function BobGlyph(props: SvgProps) {
  return (
    <svg viewBox="0 0 513 513" fill="currentColor" aria-hidden="true" {...props}>
      <path
        fillRule="evenodd"
        clipRule="evenodd"
        d="M268.51 13.0527C317.736 -5.70844 357.585 -4.19352 379.302 17.2646C400.907 38.8347 402.59 78.5685 383.98 127.737C365.37 176.906 327.989 231.489 280.049 279.495C232.11 327.501 177.532 365.003 128.306 383.765C79.0797 402.526 39.2312 401.011 17.514 379.553C-4.09146 357.983 -5.7739 318.249 12.8363 269.08C31.4465 219.911 68.8273 165.328 116.767 117.322C164.706 69.3166 219.284 31.8138 268.51 13.0527ZM253.952 177.384C259.587 162.628 259.155 150.674 252.751 144.141C246.262 137.692 234.342 137.21 219.603 142.8C204.865 148.39 188.511 159.595 174.126 173.96C159.741 188.325 148.499 204.678 142.864 219.433C137.229 234.189 137.661 246.143 144.065 252.677C150.554 259.125 162.474 259.607 177.213 254.017C191.951 248.428 208.305 237.222 222.69 222.857C237.075 208.492 248.317 192.14 253.952 177.384ZM173.451 512.364C154.554 510.663 139.705 503.559 129.8 491.482C109.932 475.189 103.742 445.712 112.208 407.703C136.924 402.198 164.465 390.668 192.926 373.946L216.51 397.53C216.553 397.572 216.596 397.615 216.639 397.657C216.682 397.7 216.726 397.742 216.769 397.785L216.857 397.871C227.833 408.436 247.808 409.053 272.409 399.587C297.01 390.121 324.234 371.343 348.125 347.361C372.016 323.38 390.627 296.148 399.885 271.625C409.144 247.102 408.297 227.285 397.529 216.511L373.945 192.926C390.667 164.466 402.197 136.924 407.702 112.209C445.711 103.743 475.188 109.933 491.481 129.801C503.559 139.705 510.663 154.554 512.364 173.452C514.065 192.349 510.328 214.903 501.379 239.754C492.43 264.604 478.454 291.235 460.295 318.041C442.135 344.846 420.168 371.271 395.719 395.72C371.27 420.169 344.846 442.136 318.04 460.296C291.234 478.455 264.603 492.431 239.753 501.38C214.903 510.329 192.348 514.066 173.451 512.364Z"
      />
    </svg>
  );
}

/** Formes (onglet de la bibliothèque, 2026-11-29) : un rond et un carré qui se chevauchent. */
export function ShapesGlyph(props: SvgProps) {
  return (
    <Svg {...props}>
      <circle cx="7.5" cy="7.5" r="4.5" />
      <path d="M9 9.75h7.25V17H9z" opacity="0.55" />
    </Svg>
  );
}
