import {
  type BrandError,
  type BrandKit_Serialize as BrandKit,
  type BrandKitsView_Serialize as BrandKitsView,
  commands,
} from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore, newId } from "../../lib/store";
import { run } from "../../project/dispatch";
import { openSettings } from "../settings/settingsStore";

/**
 * Kit de marque (2026-11-30, docs/compte/kit-de-marque.md) : les kits vivent hors du projet
 * (fichier de l'app, synchronisé avec le compte par Rust). Ici : l'état de l'écran Réglages >
 * Marque et le geste « Appliquer le kit » (le même calcul que `apply_preset` `brand.*` de Bob).
 */
export const brandKitsStore = createStore<BrandKitsView | null>(null);

function isBrandError(error: unknown): error is BrandError {
  return typeof error === "object" && error !== null && "code" in error && "detail" in error;
}

/** Une erreur des kits : une phrase traduite d'après son code. */
export function reportBrandError(error: unknown): void {
  if (isBrandError(error)) notify("error", tk(`brandKit.errors.${error.code}`));
  else reportIpcError(error);
}

/** Kits de la machine tout de suite, puis ceux du compte quand l'API répond. */
export async function loadBrandKits(): Promise<void> {
  try {
    brandKitsStore.set(await commands.getBrandKits());
    brandKitsStore.set(await commands.syncBrandKits());
  } catch (error) {
    reportIpcError(error);
  }
}

/** Un kit neuf aux valeurs de Bobine (les mêmes que `BrandKit::new` côté Rust). */
export function newBrandKit(name: string): BrandKit {
  return {
    id: `kit-${newId()}`,
    name,
    logo: null,
    font: "Montserrat",
    colors: { primary: "#111111", accent: "#FFE600", text: "#FFFFFF" },
    watermark: {
      enabled: false,
      kind: "logo",
      text: "",
      corner: "top_right",
      size: 12,
      opacity: 0.85,
    },
    end_card: { enabled: false, text: "", duration_ms: 2000 },
    captions_look: null,
    updated_at: 0,
  };
}

export async function saveBrandKit(kit: BrandKit): Promise<boolean> {
  try {
    brandKitsStore.set(await commands.saveBrandKit(kit));
    return true;
  } catch (error) {
    reportBrandError(error);
    return false;
  }
}

/** « Appliquer le kit » : filigrane, carte de fin, police et couleurs des textes, en UNE transaction. */
export async function applyBrandKit(): Promise<void> {
  const kits = brandKitsStore.get() ?? (await commands.getBrandKits());
  if (kits.kits.length === 0) {
    notify("info", i18n.t("brandKit.noKit"), {
      label: i18n.t("brandKit.openSettings"),
      run: () => openSettings("brand"),
    });
    return;
  }
  try {
    const id = `brand-${newId()}`;
    const list = await commands.planBrandKit("apply", id);
    if (list.length === 0) return;
    if (await run("history.applyBrandKit", list)) notify("ok", i18n.t("brandKit.applied"));
  } catch (error) {
    if (isBrandError(error) && error.code === "apply") notify("info", i18n.t("brandKit.nothing"));
    else reportBrandError(error);
  }
}
