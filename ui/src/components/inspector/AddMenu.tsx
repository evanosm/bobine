import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Sequence } from "../../bindings";
import { tk } from "../../i18n";
import { cleanVoice, defaultVoiceIntensity } from "../../project/audioClean";
import { run } from "../../project/dispatch";
import {
  DEFAULT_ANIMATION,
  isCascade,
  TEXT_ANIMATIONS,
  type TextAnimation,
} from "../../project/textPresets";
import { pref } from "../../settings/prefs";
import { Button } from "../ui/Button";
import { PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuTrigger, SubMenu } from "../ui/Menu";
import { endAnimationPreview, showAnimationPreview } from "./animationPreview";
import type { PinKind } from "./appliedRows";
import { previewWindow, replaceAnimationCommands } from "./entryExit";
import type { SelectionGroups } from "./inspectorSections";
import type { Selected } from "./PropField";

/**
 * « Ajouter… » au pied de la pile : un menu groupé (Son, Vitesse, Animation) qui
 * réutilise les fonctions existantes. Au survol (ou au clavier) d'une animation, le viewer montre
 * l'aperçu sans rien écrire (`showAnimationPreview`). Les réglages sans valeur évidente (vitesse,
 * fondus) font apparaître leur ligne ouverte, sans rien appliquer (`onPin`).
 * apparaître leur ligne ouverte, sans rien appliquer (`onPin`).
 */
export function AddMenu({
  selected,
  groups,
  sequence,
  open,
  onOpenChange,
  onPin,
}: {
  selected: Selected[];
  groups: SelectionGroups;
  sequence: Sequence;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPin: (kind: PinKind) => void;
}) {
  const { t } = useTranslation();
  const ids = selected.map((s) => s.clip.id);
  const key = ids.join("|");
  // Menu fermé ou nouvelle sélection : le viewer revient au projet.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume la sélection
  useEffect(() => {
    if (open) return;

    endAnimationPreview();
  }, [open, key]);

  const media = selected.filter((s) => s.clip.source.type === "media");
  const audioClips = groups.audios.map((s) => s.clip);

  // Entrées et sorties : remplacent celle déjà posée de ce côté (`entryExit.ts`).
  // Une caméra (0.6-C) n'a ni entrée ni sortie : ses mouvements sont dans son Inspector.
  const animated = groups.videos.map((s) => s.clip).filter((c) => c.source.type !== "camera");
  const isText = animated.some((c) => c.source.type === "text");
  const animations = TEXT_ANIMATIONS.filter((a) => a !== "none" && (isText || !isCascade(a)));
  const animationOptions = () => ({
    ...DEFAULT_ANIMATION,
    duration: pref<number>("animation.presetDuration"),
  });
  const animationCommands = (animation: TextAnimation, side: "in" | "out") =>
    animated.flatMap((clip) =>
      replaceAnimationCommands(clip, animation, side, sequence.fps, animationOptions()),
    );
  const animationItems = (side: "in" | "out") =>
    animations.map((animation) => (
      <MenuItem
        key={animation}
        onSelect={() => void run("history.animateText", animationCommands(animation, side))}
        onHighlight={(on) => {
          const first = animated[0];
          if (!on || !first) return endAnimationPreview();
          showAnimationPreview(
            animationCommands(animation, side),
            previewWindow(first, animation, side, animationOptions()),
          );
        }}
      >
        {tk(`text.animations.${animation}`)}
      </MenuItem>
    ));

  if (audioClips.length === 0 && media.length === 0 && animated.length === 0) return null;
  return (
    <Menu open={open} onOpenChange={onOpenChange}>
      <MenuTrigger asChild>
        <Button variant="ghost" icon={PlusIcon} className="mt-1 self-start" data-add-menu>
          {t("inspector.stack.add")}
        </Button>
      </MenuTrigger>
      <MenuContent>
        {audioClips.length > 0 && (
          <SubMenu label={t("inspector.add.sound")}>
            <MenuItem onSelect={() => void cleanVoice(audioClips, defaultVoiceIntensity())}>
              {t("mixer.cleanVoice")}
            </MenuItem>
            <MenuItem onSelect={() => onPin("fade")}>{t("inspector.add.fades")}</MenuItem>
          </SubMenu>
        )}
        {media.length > 0 && (
          <MenuItem onSelect={() => onPin("speed")}>{t("inspector.add.setSpeed")}</MenuItem>
        )}
        {animated.length > 0 && (
          <SubMenu label={t("inspector.add.animation")}>
            <MenuLabel>{t("text.animations.entry")}</MenuLabel>
            {animationItems("in")}
            <MenuLabel>{t("text.animations.exit")}</MenuLabel>
            {animationItems("out")}
            <MenuItem onSelect={() => onPin("fade")}>{t("inspector.add.fades")}</MenuItem>
          </SubMenu>
        )}
      </MenuContent>
    </Menu>
  );
}
