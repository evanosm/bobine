import type { Command_Deserialize, Flicks, Project, PropPath, PropValue } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { mediaOf } from "../../project/clipSource";
import { easingName } from "../../project/easings";
import { propLabel } from "../../project/props";
import { activeSequence } from "../../project/useProject";
import { flicksToSeconds } from "../../time";

/**
 * Les commandes d'une transaction proposée, en langage clair (knowledge/06 : « l'utilisateur
 * voit la liste des commandes en langage clair »). Une phrase par commande, dans la langue
 * de l'interface. Fonction pure, testée.
 */
export function describeCommands(
  commands: Command_Deserialize[],
  project: Project | null,
): string[] {
  const sequence = project ? activeSequence(project) : null;
  const clips = new Map(sequence?.tracks.flatMap((t) => t.clips.map((c) => [c.id, c])) ?? []);
  const media = new Map(project?.media.map((m) => [m.id, m]) ?? []);
  const tracks = new Map(sequence?.tracks.map((t) => [t.id, t.name]) ?? []);

  const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
  /** Début d'un texte, sur une ligne. */
  const text = (s: string) => {
    const flat = s.trim().replace(/\s+/g, " ");
    return `« ${flat.length > 24 ? `${flat.slice(0, 24)}…` : flat} »`;
  };
  /** Nom lisible d'un clip : le fichier source, le début d'un texte, sinon « un clip » (jamais
   * un identifiant, qui ne parle à personne). */
  const clip = (id: string) => {
    const found = clips.get(id);
    const mediaId = found ? mediaOf(found) : null;
    const asset = mediaId ? media.get(mediaId) : undefined;
    if (asset) return fileName(asset.path);
    if (found?.source.type === "text" && found.source.text.trim()) return text(found.source.text);
    return tk("agentSummary.aClip");
  };
  const clipList = (ids: string[]) =>
    ids.length === 1 ? clip(ids[0] ?? "") : tk("agentSummary.clipCount", { count: ids.length });
  const trackList = (ids: string[]) =>
    ids.map((id) => tracks.get(id) ?? tk("agentSummary.aTrack")).join(", ");
  const number = (value: number, digits = 2) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(value);
  const time = (t: Flicks) => `${number(flicksToSeconds(t))} s`;
  const signed = (t: Flicks) => `${t >= 0 ? "+" : "−"}${number(Math.abs(flicksToSeconds(t)))} s`;
  const value = (prop: PropPath, v: PropValue | null) => {
    if (v === null) return "";
    if (typeof v !== "number") return `(${number(v.x ?? 0, 0)}, ${number(v.y ?? 0, 0)}) px`;
    if (prop === "volume_db") return `${v < 0 ? "−" : ""}${number(Math.abs(v), 1)} dB`;
    if (prop === "opacity" || prop === "scale") return `${number(v * 100, 0)} %`;
    if (prop === "rotation") return `${number(v, 1)}°`;
    return number(v);
  };
  const prop = (p: PropPath) => propLabel(p);

  return commands.map((c) => {
    switch (c.type) {
      case "AddClip":
        return tk("agentSummary.AddClip", {
          media: fileName(media.get(c.media)?.path ?? c.media),
          at: time(c.at),
        });
      case "DuplicateClip":
        return tk("agentSummary.DuplicateClip", { clip: clip(c.clip), at: time(c.at) });
      case "MoveClip":
        return tk("agentSummary.MoveClip", { clip: clip(c.clip), at: time(c.at) });
      case "TrimClip":
        return tk(`agentSummary.TrimClip.${c.edge}`, {
          clip: clip(c.clip),
          delta: signed(c.delta),
        });
      case "RollEdit":
      case "SlipClip":
      case "SlideClip":
        return tk(`agentSummary.${c.type}`, { clip: clip(c.clip), delta: signed(c.delta) });
      case "SplitClip":
        return tk("agentSummary.SplitClip", { clip: clip(c.clip), at: time(c.at) });
      case "DeleteClips":
        return tk(c.ripple ? "agentSummary.DeleteClipsRipple" : "agentSummary.DeleteClips", {
          clips: clipList(c.clips),
        });
      case "RippleDeleteRange":
      case "LiftRange":
        return tk(`agentSummary.${c.type}`, {
          start: time(c.start),
          end: time(c.end),
          tracks: trackList(c.tracks),
        });
      case "SetClipEnabled":
        return tk(c.enabled ? "agentSummary.Enable" : "agentSummary.Disable", {
          clips: clipList(c.clips),
        });
      case "SetClipProp":
        return tk("agentSummary.SetClipProp", {
          clip: clip(c.clip),
          prop: prop(c.prop),
          value: value(c.prop, c.value),
        });
      case "SetKeyframe":
        return tk("agentSummary.SetKeyframe", {
          clip: clip(c.clip),
          prop: prop(c.prop),
          value: value(c.prop, c.value),
          at: time(c.time),
        });
      case "RemoveKeyframe":
        return tk("agentSummary.RemoveKeyframe", {
          clip: clip(c.clip),
          prop: prop(c.prop),
          at: time(c.time),
        });
      case "AddTrack":
        return tk(`agentSummary.AddTrack.${c.kind}`, { name: c.name ?? "" });
      case "RemoveTrack":
        return tk("agentSummary.RemoveTrack", { track: tracks.get(c.track) ?? c.track });
      case "SetTrackState": {
        const track = tracks.get(c.track) ?? c.track;
        // Ducking (2026-11-25) : réglage de la piste, dit en clair dans la proposition.
        if (c.ducking?.enabled === true) return tk("agentSummary.SetTrackDucking", { track });
        if (c.ducking?.enabled === false) return tk("agentSummary.StopTrackDucking", { track });
        return tk("agentSummary.SetTrackState", { track });
      }
      case "SetSequenceSettings":
        if (c.width != null && c.height != null)
          return tk("agentSummary.SetSequenceFormat", {
            width: c.width,
            height: c.height,
            conform: tk(`composition.strategies.${c.conform ?? "fit"}`),
          });
        if (c.fps)
          return tk("agentSummary.SetSequenceRate", { fps: number(c.fps.num / c.fps.den, 3) });
        return tk("agentSummary.SetSequenceSettings");
      case "CreateSequence":
        return tk("agentSummary.CreateSequence", { name: c.name });
      case "DuplicateSequence":
        return tk("agentSummary.DuplicateSequence", {
          name: project?.sequences.find((s) => s.id === c.sequence)?.name ?? c.sequence,
        });
      case "RenameSequence":
        return tk("agentSummary.RenameSequence", { name: c.name });
      case "SetActiveSequence":
        return tk("agentSummary.SetActiveSequence", {
          name: project?.sequences.find((s) => s.id === c.sequence)?.name ?? c.sequence,
        });
      case "DeleteSequence":
        return tk("agentSummary.DeleteSequence", {
          name: project?.sequences.find((s) => s.id === c.sequence)?.name ?? c.sequence,
        });
      case "SetMediaRange":
        return tk(`agentSummary.SetMediaRange.${c.kind}`, {
          media: fileName(media.get(c.media)?.path ?? c.media),
          start: time(c.start),
          end: time(c.end),
        });
      case "RemoveMediaRange":
        return tk("agentSummary.RemoveMediaRange", {
          media: fileName(media.get(c.media)?.path ?? c.media),
        });
      case "AddMarker":
        return tk("agentSummary.AddMarker", { at: time(c.marker.time), label: c.marker.label });
      case "RemoveMarker":
        return tk("agentSummary.RemoveMarker");
      case "UpdateMarker":
        return tk("agentSummary.UpdateMarker");
      case "LinkClips":
        return tk("agentSummary.LinkClips", { clips: clipList(c.clips) });
      case "UnlinkClips":
        return tk("agentSummary.UnlinkClips", { clips: clipList(c.clips) });
      // V4 : fondus, transitions, vitesse, recadrage.
      case "SetBlendMode":
        return tk("agentSummary.SetBlendMode", {
          clips: clipList(c.clips),
          mode: tk(`blend.${c.mode}`),
        });
      case "SetClipFade": {
        const parts = [
          c.fade_in ? tk("agentSummary.fadeIn", { duration: time(c.fade_in.duration) }) : null,
          c.fade_out ? tk("agentSummary.fadeOut", { duration: time(c.fade_out.duration) }) : null,
        ].filter((p): p is string => p !== null);
        return tk("agentSummary.SetClipFade", {
          clips: clipList(c.clips),
          fades: parts.join(", "),
        });
      }
      case "AddTransition":
        return tk("agentSummary.AddTransition", {
          kind: tk(`transitions.kinds.${c.kind}`),
          clip: clip(c.clip),
          duration: c.duration != null ? time(c.duration) : "0,5 s",
        });
      case "RemoveTransition":
        return tk("agentSummary.RemoveTransition", { count: c.transitions.length });
      case "SetTransitionParams":
        return tk("agentSummary.SetTransitionParams", {
          kind: c.kind ? tk(`transitions.kinds.${c.kind}`) : "",
        });
      case "SetClipSpeed":
        return tk("agentSummary.SetClipSpeed", {
          clips: clipList(c.clips),
          percent: number((c.rate ?? 1) * 100, 0),
        });
      case "SetCrop":
        return tk("agentSummary.SetCrop", { clips: clipList(c.clips) });
      // Lot P5 des plugins : rendu de Scaline posé à la place du média.
      case "ReplaceClipMedia":
        return tk("agentSummary.ReplaceClipMedia", {
          clip: clip(c.clip),
          media: fileName(media.get(c.media)?.path ?? c.media),
        });
      // 0.5 (lot E2) : pile d'effets et zoom d'impact.
      case "AddEffect":
        return tk("agentSummary.AddEffect", {
          kind: tk(`effects.kinds.${c.kind}`),
          clips: clipList(c.clips),
        });
      case "RemoveEffect":
        return tk("agentSummary.RemoveEffect", { clips: clipList(c.clips) });
      case "SetEffect":
        return tk("agentSummary.SetEffect", { clips: clipList(c.clips) });
      case "ApplyEffectPreset":
        return tk("agentSummary.ApplyEffectPreset", { clips: clipList(c.clips) });
      case "MoveEffect":
        return tk("agentSummary.MoveEffect", { clip: clip(c.clip) });
      case "DuplicateEffect":
        return tk("agentSummary.DuplicateEffect", { clip: clip(c.clip) });
      case "PunchIn":
        return tk("agentSummary.PunchIn", { clip: clip(c.clip) });
      // V6 : nettoyage de la voix.
      case "SetCleanVoice":
        return tk(
          (c.amount ?? 0) > 0 ? "agentSummary.SetCleanVoice" : "agentSummary.ClearCleanVoice",
          {
            clips: clipList(c.clips),
          },
        );
      // 0.3 : texte animé.
      case "SetTextAnimators":
        return c.animators.length > 0
          ? tk("agentSummary.SetTextAnimators", { clip: clip(c.clip), count: c.animators.length })
          : tk("agentSummary.ClearTextAnimators", { clip: clip(c.clip) });
      case "SetTextPath":
        return tk(c.path ? "agentSummary.SetTextPath" : "agentSummary.ClearTextPath", {
          clip: clip(c.clip),
        });
      // V5 : keyframes et easing.
      case "SetKeyframeTangents":
        return tk("agentSummary.SetKeyframeTangents");
      case "SetKeyframeEasing":
        return tk("agentSummary.SetKeyframeEasing", {
          count: c.keys.length,
          easing: tk(`easings.names.${easingName(c.easing)}`),
        });
      case "MoveKeyframes":
        return tk("agentSummary.MoveKeyframes", { count: c.keys.length, delta: time(c.delta) });
      case "ScaleKeyframes":
        return tk("agentSummary.ScaleKeyframes", {
          count: c.keys.length,
          percent: Math.round((c.num / c.den) * 100),
        });
      case "PasteKeyframes":
        return tk("agentSummary.PasteKeyframes", {
          count: c.keys.length,
          clip: clip(c.clip),
          at: time(c.at),
        });
      case "ReverseKeyframes":
        return tk("agentSummary.ReverseKeyframes", { count: c.keys.length });
      case "StaggerKeyframes":
        return tk("agentSummary.StaggerKeyframes", { count: c.clips.length, delta: time(c.step) });
      case "ClearAnimation":
        return tk(c.prop ? "agentSummary.ClearAnimation" : "agentSummary.ClearAllAnimation", {
          clip: clip(c.clip),
          prop: c.prop ? prop(c.prop) : "",
        });
      // Motion design (0.6) : ce que posent `apply_preset` et le skill motion design.
      case "AddTextClip":
        return tk("agentSummary.AddTextClip", { text: text(c.text), at: time(c.at) });
      case "SetTextStyle":
        return tk("agentSummary.SetTextStyle", { clips: clipList(c.clips) });
      case "AddShape":
        return tk("agentSummary.AddShape", { at: time(c.at) });
      case "SetShape":
      case "SetShapePath":
        return tk("agentSummary.SetShape");
      case "AddBehavior":
        return tk("agentSummary.AddBehavior", {
          kind: tk(`behaviors.kinds.${c.kind}`),
          clips: clipList(c.clips),
        });
      case "SetBehavior":
        return tk("agentSummary.SetBehavior", { clips: clipList(c.clips) });
      case "RemoveBehavior":
        return tk("agentSummary.RemoveBehavior", { clips: clipList(c.clips) });
      case "AddNull":
        return tk("agentSummary.AddNull", { at: time(c.at) });
      case "SetParent":
        return tk("agentSummary.SetParent", {
          clips: clipList(c.clips),
          parent: clip(c.parent),
        });
      case "ClearParent":
        return tk("agentSummary.ClearParent", { clips: clipList(c.clips) });
      case "AddCamera":
        return tk("agentSummary.AddCamera", { at: time(c.at) });
      case "SetCameraLink":
        return tk(
          c.screen_fixed ? "agentSummary.SetCameraLinkFixed" : "agentSummary.SetCameraLink",
          { clips: clipList(c.clips) },
        );
      case "AddAdjustmentLayer":
        return tk("agentSummary.AddAdjustmentLayer", { at: time(c.at) });
      case "AddTrackEffect":
        return tk("agentSummary.AddTrackEffect", {
          kind: tk(`effects.kinds.${c.kind}`),
          track: trackList([c.track]),
        });
      case "SetTrackEffect":
      case "MoveTrackEffect":
        return tk("agentSummary.SetTrackEffect", { track: trackList([c.track]) });
      case "RemoveTrackEffect":
        return tk("agentSummary.RemoveTrackEffect", { track: trackList([c.track]) });
      case "AddGroup":
        return tk(c.layout ? "agentSummary.AddLayoutGroup" : "agentSummary.AddGroup", {
          clips: clipList(c.clips),
        });
      case "SetAutoLayout":
        return tk(c.layout ? "agentSummary.SetAutoLayout" : "agentSummary.ClearAutoLayout");
      case "SetGroupBackground":
        return tk("agentSummary.SetGroupBackground");
      case "SetLayoutItem":
      case "ReorderLayoutItem":
        return tk("agentSummary.SetLayoutItem", { clip: clip(c.clip) });
      case "Ungroup":
        return tk("agentSummary.Ungroup");
      case "SetTextContent":
        return tk("agentSummary.SetTextContent", { clip: clip(c.clip), text: text(c.text) });
      case "ReverseClip":
        return tk(c.reversed ? "agentSummary.ReverseClip" : "agentSummary.UnreverseClip", {
          clips: clipList(c.clips),
        });
      case "FreezeFrame":
        return tk("agentSummary.FreezeFrame", { clip: clip(c.clip), at: time(c.at) });
      case "PinSpeedFrame":
        return tk("agentSummary.PinSpeedFrame", { clip: clip(c.clip), at: time(c.to) });
      case "UnpinSpeedFrame":
        return tk("agentSummary.UnpinSpeedFrame", { clip: clip(c.clip) });
      case "StretchClip":
        return tk("agentSummary.StretchClip", { clip: clip(c.clip), duration: time(c.duration) });
      case "SetSpeedCurve":
      case "SetSpeedSound":
        return tk("agentSummary.SetSpeedCurve", { clips: clipList(c.clips) });
      case "PasteClips":
        return tk("agentSummary.PasteClips", { at: time(c.at) });
      case "AddMask":
      case "SetMask":
      case "SetMaskPath":
      case "SetMaskParent":
      case "RemoveMask":
        return tk(`agentSummary.${c.type}`, { clip: clip(c.clip) });
      case "PasteAttributes":
        return tk("agentSummary.PasteAttributes", {
          clip: clip(c.source),
          clips: clipList(c.clips),
        });
      case "SetRetime":
        return tk("agentSummary.SetRetime", { clips: clipList(c.clips) });
      case "SetCompositionValues":
        return tk("agentSummary.SetCompositionValues", { clip: clip(c.clip) });
      case "SetSvgLayer":
        return tk("agentSummary.SetSvgLayer", { clip: clip(c.clip) });
      case "ImportMedia":
      case "ImportFonts":
      case "RemoveMedia":
      case "RelinkMedia":
      case "SetMediaInfo":
      case "SetMediaVector":
      case "SetMediaComposition":
        return tk("agentSummary.media");
      default:
        return tk("agentSummary.other");
    }
  });
}
