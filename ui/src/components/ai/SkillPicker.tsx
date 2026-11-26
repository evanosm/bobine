import { useTranslation } from "react-i18next";
import { ChevronDownIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { Tooltip } from "../ui/Tooltip";
import type { AgentAction, AgentView } from "./agentView";
import { effectiveSkills, MAX_SKILLS, skillsSummary } from "./skills";

/**
 * Sélecteur de skills près du champ de Bob : le bouton dit le style en cours, le menu coche les
 * skills installés et activés (5 au plus). Sans skill, il mène au catalogue (découverte).
 */
export function SkillPicker({
  skills,
  act,
  disabled,
}: {
  skills: AgentView["skills"];
  act: (a: AgentAction) => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const chosen = effectiveSkills(skills.chosen, skills.available);
  const summary = skillsSummary(chosen);
  const label =
    summary.kind === "none"
      ? t("agentSidebar.skills.none")
      : summary.kind === "one"
        ? t("agentSidebar.skills.one", { name: summary.name })
        : t("agentSidebar.skills.many", { n: summary.count });
  const full = chosen.length >= MAX_SKILLS;
  return (
    <Menu>
      <Tooltip label={t("agentSidebar.skills.title")}>
        <MenuTrigger asChild>
          <button
            type="button"
            data-skill-picker
            disabled={disabled}
            className={`press inline-flex h-7 max-w-36 min-w-0 shrink items-center gap-0.5 rounded-md px-1.5 text-2xs hover:bg-surface-raised hover:text-fg disabled:opacity-40 ${
              summary.kind === "none" ? "text-fg-subtle" : "text-fg-muted"
            }`}
          >
            <span className="truncate">{label}</span>
            <ChevronDownIcon size={12} aria-hidden className="shrink-0" />
          </button>
        </MenuTrigger>
      </Tooltip>
      <MenuContent align="start">
        <MenuLabel>{t("extensions.kinds.skill")}</MenuLabel>
        {skills.available.length === 0 ? (
          <p className="max-w-60 px-2 pb-1.5 text-2xs text-fg-muted">
            {t("agentSidebar.skills.empty")}
          </p>
        ) : (
          skills.available.map((skill) => {
            const on = chosen.some((s) => s.id === skill.id);
            return (
              <MenuItem
                key={skill.id}
                checked={on}
                toggle
                disabled={!on && full}
                onSelect={() => act({ type: "toggleSkill", id: skill.id })}
              >
                <span className="block max-w-56 truncate">{skill.name}</span>
              </MenuItem>
            );
          })
        )}
        {full && skills.available.length > MAX_SKILLS && (
          <p className="px-2 pb-1 text-2xs text-fg-subtle">{t("agentSidebar.skills.max")}</p>
        )}
        <MenuSeparator />
        <MenuItem onSelect={() => act({ type: "findSkills" })}>
          {t("agentSidebar.skills.find")}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
