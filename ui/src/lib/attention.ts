import { getCurrentWindow, UserAttentionType } from "@tauri-apps/api/window";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";

/**
 * Travail en fond (US-10.7) : quand un résultat attend (proposition de Bob, transcription, export)
 * et que Bobine n'est pas au premier plan, une notification du système le dit et l'icône de l'app
 * demande l'attention. Un clic sur la notification ramène Bobine, où le résultat est affiché.
 * Rien quand la fenêtre a le focus : l'utilisateur le voit déjà. Une erreur ne remonte jamais.
 */
export async function tellWhenAway(title: string, body: string): Promise<void> {
  try {
    const window = getCurrentWindow();
    if (await window.isFocused()) return;
    void window.requestUserAttention(UserAttentionType.Informational).catch(() => undefined);
    let granted = await isPermissionGranted();
    if (!granted) granted = (await requestPermission()) === "granted";
    if (granted) sendNotification({ title, body });
  } catch {
    // Pas de Tauri (tests, navigateur) ou notifications refusées : le résultat reste à l'écran.
  }
}
