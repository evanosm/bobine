import * as Popover from "@radix-ui/react-popover";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, SearchIcon } from "../ui/icons";
import { languageName, searchLanguages } from "./languages";

/**
 * Liste déroulante de langues avec recherche (code, nom français ou anglais, sans accents).
 * `null` = « Automatique », toujours en tête quand la recherche est vide. Clavier : flèches,
 * Entrée pour choisir, Échap pour fermer la liste (la fenêtre reste ouverte).
 */
export function LanguageCombobox({
  value,
  onChange,
  disabled = false,
}: {
  value: string | null;
  onChange: (language: string | null) => void;
  disabled?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const listId = useId();
  const input = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);

  const options: (string | null)[] = query.trim()
    ? searchLanguages(query)
    : [null, ...searchLanguages("")];
  const label = (code: string | null) =>
    code === null ? t("transcribeDialog.auto") : languageName(code, i18n.language);

  const show = (next: boolean) => {
    setOpen(next);
    if (next) {
      setQuery("");
      setActive(Math.max(0, [null, ...searchLanguages("")].indexOf(value)));
    }
  };
  const choose = (code: string | null) => {
    onChange(code);
    setOpen(false);
    setQuery("");
  };

  // La ligne active reste visible quand on la déplace au clavier.
  useEffect(() => {
    if (open) document.getElementById(`${listId}-${active}`)?.scrollIntoView({ block: "nearest" });
  }, [open, active, listId]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) return show(true);
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((i) => Math.min(Math.max(i + step, 0), options.length - 1));
    } else if (e.key === "Enter" && open) {
      e.preventDefault();
      if (options.length > 0) choose(options[active] ?? null);
    } else if (e.key === "Tab") {
      setOpen(false);
    }
  };

  return (
    <Popover.Root open={open && !disabled} onOpenChange={(next) => !next && setOpen(false)}>
      <Popover.Anchor asChild>
        <label className="flex h-field min-w-0 items-center gap-2 field px-3 has-[:disabled]:opacity-50">
          <SearchIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
          <input
            ref={input}
            data-capture-language
            role="combobox"
            aria-expanded={open}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={open ? `${listId}-${active}` : undefined}
            aria-label={t("transcribeDialog.language")}
            placeholder={t("transcribeDialog.search")}
            disabled={disabled}
            className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg-subtle"
            value={open ? query : label(value)}
            onFocus={() => !open && show(true)}
            onClick={() => !open && show(true)}
            onChange={(e) => {
              setQuery(e.target.value);
              setActive(0);
              setOpen(true);
            }}
            onKeyDown={onKeyDown}
          />
          <ChevronDownIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
        </label>
      </Popover.Anchor>
      <Popover.Portal>
        <Popover.Content
          align="start"
          sideOffset={4}
          collisionPadding={8}
          // Le focus reste dans le champ : on tape pendant que la liste est ouverte.
          onOpenAutoFocus={(e) => e.preventDefault()}
          onCloseAutoFocus={(e) => e.preventDefault()}
          onInteractOutside={(e) => {
            if (e.target === input.current) e.preventDefault();
          }}
          className="float-in z-[60] w-[var(--radix-popover-trigger-width)] rounded-lg bg-overlay p-1 text-sm text-fg shadow-[var(--shadow-float)] outline-none"
        >
          <div
            id={listId}
            role="listbox"
            aria-label={t("transcribeDialog.language")}
            className="max-h-56 overflow-y-auto"
          >
            {options.length === 0 && (
              <div className="flex h-8 items-center px-2.5 text-fg-subtle">
                {t("transcribeDialog.noLanguage")}
              </div>
            )}
            {options.map((code, i) => (
              <div
                key={code ?? "auto"}
                id={`${listId}-${i}`}
                role="option"
                aria-selected={code === value}
                tabIndex={-1}
                className={`flex h-8 cursor-default select-none items-center gap-2 rounded-md px-2.5 ${
                  i === active ? "bg-pressed" : ""
                } ${code === value ? "font-medium" : ""}`}
                // `mousedown` : le champ garde le focus, la liste ne se ferme pas avant le choix.
                onMouseDown={(e) => {
                  e.preventDefault();
                  choose(code);
                }}
                onMouseMove={() => setActive(i)}
              >
                <span className="min-w-0 flex-1 truncate">{label(code)}</span>
                {code && <span className="text-2xs text-fg-subtle">{code}</span>}
              </div>
            ))}
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
