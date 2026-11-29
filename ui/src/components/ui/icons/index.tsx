import * as Micro from "@heroicons/react/16/solid";
import * as Mini from "@heroicons/react/20/solid";
import type { ComponentType, SVGProps } from "react";
import * as Custom from "./custom";

/**
 * Icônes de l'app (knowledge/11) : Heroicons Solid, variante **micro** (16 px) dans l'UI dense
 * (timeline, têtes de piste, Inspector), **mini** (20 px) dans la colonne d'icônes, la barre du
 * haut et les boutons. Les icônes vidéo absentes d'Heroicons sont dans `custom.tsx`.
 *
 * Les composants n'importent JAMAIS `@heroicons/react` directement : tout passe par ici, avec
 * un nom qui dit à quoi sert l'icône (« Undo », pas « ArrowUturnLeft »).
 */
export type IconProps = {
  /** Taille en px : 16 ou moins → variante micro, au-delà → variante mini. */
  size?: number;
  className?: string;
  "aria-hidden"?: boolean;
};

export type Icon = ComponentType<IconProps>;

type Svg = ComponentType<SVGProps<SVGSVGElement>>;

/** Assemble une icône à deux variantes (micro 16 px, mini 20 px). */
function pair(micro: Svg, mini: Svg): Icon {
  // biome-ignore lint/correctness/noComponentHookFactories: appelée une seule fois par icône, au chargement du module
  function PairIcon({ size = 16, className, ...rest }: IconProps) {
    const Variant = size <= 16 ? micro : mini;
    return <Variant width={size} height={size} className={className} aria-hidden {...rest} />;
  }
  return PairIcon;
}

/** Icône dessinée à la main : une seule forme, mise à l'échelle. */
function single(glyph: Svg): Icon {
  return pair(glyph, glyph);
}

// --- Heroicons -----------------------------------------------------------------------------
export const AdjustIcon = pair(Micro.AdjustmentsHorizontalIcon, Mini.AdjustmentsHorizontalIcon);
export const AlertIcon = pair(Micro.ExclamationTriangleIcon, Mini.ExclamationTriangleIcon);
export const ChatIcon = pair(
  Micro.ChatBubbleBottomCenterTextIcon,
  Mini.ChatBubbleBottomCenterTextIcon,
);
export const CheckIcon = pair(Micro.CheckIcon, Mini.CheckIcon);
export const CheckCircleIcon = pair(Micro.CheckCircleIcon, Mini.CheckCircleIcon);
export const ChevronDownIcon = pair(Micro.ChevronDownIcon, Mini.ChevronDownIcon);
export const ChevronLeftIcon = pair(Micro.ChevronLeftIcon, Mini.ChevronLeftIcon);
export const ChevronRightIcon = pair(Micro.ChevronRightIcon, Mini.ChevronRightIcon);
export const ClockIcon = pair(Micro.ClockIcon, Mini.ClockIcon);
export const CloseIcon = pair(Micro.XMarkIcon, Mini.XMarkIcon);
export const CommandIcon = pair(Micro.CommandLineIcon, Mini.CommandLineIcon);
export const CopyIcon = pair(Micro.DocumentDuplicateIcon, Mini.DocumentDuplicateIcon);
export const PasteIcon = pair(Micro.ClipboardDocumentIcon, Mini.ClipboardDocumentIcon);
export const AttachIcon = pair(Micro.ArrowsPointingInIcon, Mini.ArrowsPointingInIcon);
export const CrosshairIcon = pair(Micro.ViewfinderCircleIcon, Mini.ViewfinderCircleIcon);
export const CursorIcon = pair(Micro.CursorArrowRaysIcon, Mini.CursorArrowRaysIcon);
export const DetachIcon = pair(Micro.ArrowTopRightOnSquareIcon, Mini.ArrowTopRightOnSquareIcon);
export const DocumentIcon = pair(Micro.DocumentTextIcon, Mini.DocumentTextIcon);
export const DownloadIcon = pair(Micro.ArrowDownTrayIcon, Mini.ArrowDownTrayIcon);
export const EyeIcon = pair(Micro.EyeIcon, Mini.EyeIcon);
export const EyeOffIcon = pair(Micro.EyeSlashIcon, Mini.EyeSlashIcon);
export const FilmIcon = pair(Micro.FilmIcon, Mini.FilmIcon);
export const FolderOpenIcon = pair(Micro.FolderOpenIcon, Mini.FolderOpenIcon);
// Panneau Fichiers (0.3) : dossiers, disques, filtres, étiquettes, tri.
export const FolderIcon = pair(Micro.FolderIcon, Mini.FolderIcon);
export const FolderAddIcon = pair(Micro.FolderPlusIcon, Mini.FolderPlusIcon);
export const DriveIcon = pair(Micro.ServerIcon, Mini.ServerIcon);
export const DesktopIcon = pair(Micro.ComputerDesktopIcon, Mini.ComputerDesktopIcon);
export const CloudIcon = pair(Micro.CloudIcon, Mini.CloudIcon);
export const FilterIcon = pair(Micro.FunnelIcon, Mini.FunnelIcon);
export const TagIcon = pair(Micro.TagIcon, Mini.TagIcon);
export const SortIcon = pair(Micro.BarsArrowUpIcon, Mini.BarsArrowUpIcon);
export const VideoIcon = pair(Micro.VideoCameraIcon, Mini.VideoCameraIcon);
export const ChevronUpIcon = pair(Micro.ChevronUpIcon, Mini.ChevronUpIcon);
export const GridIcon = pair(Micro.Squares2X2Icon, Mini.Squares2X2Icon);
// Extensions (plugins) : origine « plugin » de l'historique.
export const PluginIcon = pair(Micro.PuzzlePieceIcon, Mini.PuzzlePieceIcon);
// Onglet Extensions de la bibliothèque (marketplace).
export const StoreIcon = pair(Micro.BuildingStorefrontIcon, Mini.BuildingStorefrontIcon);
export const HomeIcon = pair(Micro.HomeIcon, Mini.HomeIcon);
export const InsertIcon = pair(Micro.BarsArrowDownIcon, Mini.BarsArrowDownIcon);
export const AppendIcon = pair(
  Micro.ArrowRightEndOnRectangleIcon,
  Mini.ArrowRightEndOnRectangleIcon,
);
export const HistoryIcon = pair(Micro.ClockIcon, Mini.ClockIcon);
export const ImageIcon = pair(Micro.PhotoIcon, Mini.PhotoIcon);
export const InfoIcon = pair(Micro.InformationCircleIcon, Mini.InformationCircleIcon);
export const KeyIcon = pair(Micro.KeyIcon, Mini.KeyIcon);
export const LanguageIcon = pair(Micro.LanguageIcon, Mini.LanguageIcon);
export const ListIcon = pair(Micro.ListBulletIcon, Mini.ListBulletIcon);
export const LockIcon = pair(Micro.LockClosedIcon, Mini.LockClosedIcon);
export const LockOpenIcon = pair(Micro.LockOpenIcon, Mini.LockOpenIcon);
export const MicIcon = pair(Micro.MicrophoneIcon, Mini.MicrophoneIcon);
export const MoonIcon = pair(Micro.MoonIcon, Mini.MoonIcon);
export const MoreIcon = pair(Micro.EllipsisHorizontalIcon, Mini.EllipsisHorizontalIcon);
export const MusicIcon = pair(Micro.MusicalNoteIcon, Mini.MusicalNoteIcon);
export const NewChatIcon = pair(Micro.PencilSquareIcon, Mini.PencilSquareIcon);
export const PauseIcon = pair(Micro.PauseIcon, Mini.PauseIcon);
export const PlayIcon = pair(Micro.PlayIcon, Mini.PlayIcon);
export const PlusIcon = pair(Micro.PlusIcon, Mini.PlusIcon);
export const RefreshIcon = pair(Micro.ArrowPathIcon, Mini.ArrowPathIcon);
export const RejectIcon = pair(Micro.NoSymbolIcon, Mini.NoSymbolIcon);
export const ResetIcon = pair(Micro.ArrowUturnLeftIcon, Mini.ArrowUturnLeftIcon);
export const SaveIcon = pair(Micro.ArrowDownOnSquareIcon, Mini.ArrowDownOnSquareIcon);
export const ScissorsIcon = pair(Micro.ScissorsIcon, Mini.ScissorsIcon);
export const SearchIcon = pair(Micro.MagnifyingGlassIcon, Mini.MagnifyingGlassIcon);
export const SkipBackIcon = pair(Micro.BackwardIcon, Mini.BackwardIcon);
export const SkipForwardIcon = pair(Micro.ForwardIcon, Mini.ForwardIcon);
/** Réservé à l'IA (knowledge/11) : bouton agent, propositions, réflexion. */
/** Bob et les actions de l'IA : le signe de la bobine, jamais des étincelles (Scène, 2026-11-27). */
export const BobIcon = single(Custom.BobGlyph);
export const StarIcon = pair(Micro.StarIcon, Mini.StarIcon);
export const StatsIcon = pair(Micro.ChartBarIcon, Mini.ChartBarIcon);
export const StopIcon = pair(Micro.StopIcon, Mini.StopIcon);
export const SunIcon = pair(Micro.SunIcon, Mini.SunIcon);
export const SwapIcon = pair(Micro.ArrowsRightLeftIcon, Mini.ArrowsRightLeftIcon);
/** Thèmes de couleurs (sélecteur de thème, palette). */
export const SwatchIcon = pair(Micro.SwatchIcon, Mini.SwatchIcon);
export const TrashIcon = pair(Micro.TrashIcon, Mini.TrashIcon);
export const LinkIcon = pair(Micro.LinkIcon, Mini.LinkIcon);
export const LinkSlashIcon = pair(Micro.LinkSlashIcon, Mini.LinkSlashIcon);
export const UndoIcon = pair(Micro.ArrowUturnLeftIcon, Mini.ArrowUturnLeftIcon);
export const UserIcon = pair(Micro.UserIcon, Mini.UserIcon);
export const MailIcon = pair(Micro.EnvelopeIcon, Mini.EnvelopeIcon);
export const CardIcon = pair(Micro.CreditCardIcon, Mini.CreditCardIcon);
export const GiftIcon = pair(Micro.GiftIcon, Mini.GiftIcon);
export const SignOutIcon = pair(
  Micro.ArrowRightStartOnRectangleIcon,
  Mini.ArrowRightStartOnRectangleIcon,
);
export const ExternalIcon = pair(Micro.ArrowTopRightOnSquareIcon, Mini.ArrowTopRightOnSquareIcon);
export const EyedropperIcon = pair(Micro.EyeDropperIcon, Mini.EyeDropperIcon);
export const VolumeIcon = pair(Micro.SpeakerWaveIcon, Mini.SpeakerWaveIcon);
export const VolumeOffIcon = pair(Micro.SpeakerXMarkIcon, Mini.SpeakerXMarkIcon);
export const ZoomInIcon = pair(Micro.MagnifyingGlassPlusIcon, Mini.MagnifyingGlassPlusIcon);
export const ZoomOutIcon = pair(Micro.MagnifyingGlassMinusIcon, Mini.MagnifyingGlassMinusIcon);

// --- Dessinées à la main (custom.tsx) ------------------------------------------------------
export const BladeIcon = single(Custom.BladeGlyph);
export const TranscriptIcon = single(Custom.TranscriptGlyph);
export const HeadphonesIcon = single(Custom.HeadphonesGlyph);
export const KeyframeIcon = single(Custom.KeyframeGlyph);
export const KeyframeOutlineIcon = single(Custom.KeyframeOutlineGlyph);
export const LibraryIcon = single(Custom.LibraryGlyph);
export const MagnetIcon = single(Custom.MagnetGlyph);
export const MaskRectIcon = single(Custom.MaskRectGlyph);
export const MaskEllipseIcon = single(Custom.MaskEllipseGlyph);
export const PenIcon = single(Custom.PenGlyph);
export const MaskPolygonIcon = single(Custom.MaskPolygonGlyph);
export const MaskStarIcon = single(Custom.MaskStarGlyph);
export const SelectArrowIcon = single(Custom.SelectArrowGlyph);
export const MarkInIcon = single(Custom.MarkInGlyph);
export const MarkOutIcon = single(Custom.MarkOutGlyph);
export const ReelIcon = single(Custom.ReelGlyph);
export const RollIcon = single(Custom.RollGlyph);
export const ShapesIcon = single(Custom.ShapesGlyph);
export const SidebarIcon = single(Custom.SidebarGlyph);
export const SlideIcon = single(Custom.SlideGlyph);
export const SlipIcon = single(Custom.SlipGlyph);
export const TextIcon = single(Custom.TextGlyph);
export const TimelineIcon = single(Custom.TimelineGlyph);
export const TransitionIcon = single(Custom.TransitionGlyph);
export const ViewerIcon = single(Custom.ViewerGlyph);
export const WaveformIcon = single(Custom.WaveformGlyph);
export const WindowMinimizeIcon = single(Custom.WindowMinimizeGlyph);
export const WindowMaximizeIcon = single(Custom.WindowMaximizeGlyph);
export const WindowRestoreIcon = single(Custom.WindowRestoreGlyph);
export const WindowCloseIcon = single(Custom.WindowCloseGlyph);
