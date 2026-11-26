//! Intégration native macOS (refonte UI, lot 6) : menu de la barre des menus généré depuis le
//! registre d'actions de l'UI, thème et fond de la fenêtre, retour haptique du trackpad.
//! Sous Windows et Linux, toutes ces commandes ne font rien.
//!
//! Le menu est DÉCRIT par l'UI (`ui/src/actions/nativeMenu.ts`) : libellés traduits, raccourcis,
//! états. Un clic renvoie l'id de l'action à la fenêtre principale (`NativeMenuAction`), qui
//! l'exécute comme le clavier ou la palette. Le Rust ne connaît aucune action.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu, SubmenuBuilder,
};
use tauri::{AppHandle, Manager, Wry};

/// Préfixe des ids des entrées qui portent une action de l'UI (`action:edit.undo`).
const ACTION_PREFIX: &str = "action:";
/// « Placer dans le Dock » : entrée maison, sans raccourci (⌘M est l'export de Bobine).
const MINIMIZE_ID: &str = "native:minimize";

/// Le menu complet : les menus de la barre, dans l'ordre (le premier est le menu de l'app).
#[derive(Debug, Clone, PartialEq, Deserialize, Type)]
pub struct NativeMenu {
    pub menus: Vec<NativeTopMenu>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Type)]
pub struct NativeTopMenu {
    pub label: String,
    /// Menu Fenêtre (liste des fenêtres ouvertes) ou Aide (champ de recherche) du système.
    pub role: Option<TopMenuRole>,
    pub items: Vec<NativeMenuItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TopMenuRole {
    Window,
    Help,
}

/// Une entrée. « Tagué en interne » : côté TS, `{ kind: "action", id, … }`.
#[derive(Debug, Clone, PartialEq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NativeMenuItem {
    /// Action du registre de l'UI. `checked` présent = case à cocher.
    Action {
        id: String,
        label: String,
        /// Format Tauri (`CmdOrCtrl+Shift+Z`) ; seulement pour les raccourcis avec ⌘.
        accelerator: Option<String>,
        enabled: bool,
        checked: Option<bool>,
    },
    /// Entrée fournie par macOS (Masquer, Quitter, Copier…), libellé traduit par l'UI.
    Native {
        role: NativeRole,
        label: String,
    },
    Separator,
    Submenu {
        label: String,
        items: Vec<NativeMenuItem>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NativeRole {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Minimize,
    Zoom,
    Fullscreen,
    CloseWindow,
    BringAllToFront,
}

/// Clic sur une entrée du menu natif : l'UI exécute l'action `id` du registre.
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct NativeMenuAction {
    pub id: String,
}

/// Entrée d'action déjà construite, pour changer son état sans reconstruire le menu.
enum ActionHandle {
    Item(MenuItem<Wry>),
    Check(CheckMenuItem<Wry>),
}

/// Dernier menu posé : sa forme (sans les états) et ses entrées d'action par id.
#[derive(Default)]
pub struct NativeMenuState(Mutex<Option<(NativeMenu, HashMap<String, ActionHandle>)>>);

/// La forme du menu : tout sauf les états (grisé, coché). Deux menus de même forme ne
/// diffèrent que par l'état de leurs entrées, qu'on met à jour sur place (pas de clignotement
/// de la barre des menus).
fn shape(menu: &NativeMenu) -> NativeMenu {
    fn items(list: &[NativeMenuItem]) -> Vec<NativeMenuItem> {
        list.iter()
            .map(|item| match item {
                NativeMenuItem::Action {
                    id,
                    label,
                    accelerator,
                    checked,
                    ..
                } => NativeMenuItem::Action {
                    id: id.clone(),
                    label: label.clone(),
                    accelerator: accelerator.clone(),
                    enabled: true,
                    checked: checked.map(|_| false),
                },
                NativeMenuItem::Submenu { label, items: sub } => NativeMenuItem::Submenu {
                    label: label.clone(),
                    items: items(sub),
                },
                other => other.clone(),
            })
            .collect()
    }
    NativeMenu {
        menus: menu
            .menus
            .iter()
            .map(|top| NativeTopMenu {
                label: top.label.clone(),
                role: top.role,
                items: items(&top.items),
            })
            .collect(),
    }
}

/// États des entrées d'action, à plat : id → (actif, coché).
fn states(menu: &NativeMenu) -> Vec<(String, bool, Option<bool>)> {
    fn walk(list: &[NativeMenuItem], out: &mut Vec<(String, bool, Option<bool>)>) {
        for item in list {
            match item {
                NativeMenuItem::Action {
                    id,
                    enabled,
                    checked,
                    ..
                } => out.push((id.clone(), *enabled, *checked)),
                NativeMenuItem::Submenu { items, .. } => walk(items, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for top in &menu.menus {
        walk(&top.items, &mut out);
    }
    out
}

/// Pose le menu natif de l'app (macOS seulement). Reconstruit le menu si sa forme a changé
/// (langue, raccourcis, actions enregistrées), sinon met à jour l'état des entrées.
#[tauri::command]
#[specta::specta]
pub fn set_native_menu(
    app: AppHandle,
    state: tauri::State<'_, NativeMenuState>,
    menu: NativeMenu,
) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let mut current = state.0.lock().map_err(|e| e.to_string())?;
    if let Some((previous, handles)) = current.as_mut()
        && shape(previous) == shape(&menu)
    {
        for (id, enabled, checked) in states(&menu) {
            match handles.get(&id) {
                Some(ActionHandle::Item(item)) => item.set_enabled(enabled),
                Some(ActionHandle::Check(item)) => item
                    .set_enabled(enabled)
                    .and_then(|()| item.set_checked(checked.unwrap_or(false))),
                None => Ok(()),
            }
            .map_err(|e| e.to_string())?;
        }
        *previous = menu;
        return Ok(());
    }
    let (built, handles) = build_menu(&app, &menu).map_err(|e| e.to_string())?;
    app.set_menu(built).map_err(|e| e.to_string())?;
    *current = Some((menu, handles));
    Ok(())
}

fn build_menu(
    app: &AppHandle,
    menu: &NativeMenu,
) -> tauri::Result<(Menu<Wry>, HashMap<String, ActionHandle>)> {
    let mut handles = HashMap::new();
    let bar = Menu::new(app)?;
    for top in &menu.menus {
        let submenu = build_submenu(app, &top.label, &top.items, &mut handles)?;
        // Rôles Fenêtre et Aide : propres à NSApp, ces méthodes n'existent que sous macOS.
        #[cfg(target_os = "macos")]
        match top.role {
            Some(TopMenuRole::Window) => submenu.set_as_windows_menu_for_nsapp()?,
            Some(TopMenuRole::Help) => submenu.set_as_help_menu_for_nsapp()?,
            None => {}
        }
        bar.append(&submenu)?;
    }
    Ok((bar, handles))
}

fn build_submenu(
    app: &AppHandle,
    label: &str,
    items: &[NativeMenuItem],
    handles: &mut HashMap<String, ActionHandle>,
) -> tauri::Result<Submenu<Wry>> {
    // `Box<dyn IsMenuItem>` : entrées de types différents dans une même liste.
    let mut built: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::new();
    for item in items {
        match item {
            NativeMenuItem::Action {
                id,
                label,
                accelerator,
                enabled,
                checked,
            } => {
                let menu_id = format!("{ACTION_PREFIX}{id}");
                // Un raccourci que Tauri ne sait pas lire est ignoré (l'entrée reste).
                let accelerator = accelerator.as_deref();
                if let Some(checked) = checked {
                    let entry = CheckMenuItem::with_id(
                        app,
                        menu_id,
                        label,
                        *enabled,
                        *checked,
                        accelerator,
                    )?;
                    handles.insert(id.clone(), ActionHandle::Check(entry.clone()));
                    built.push(Box::new(entry));
                } else {
                    let entry = MenuItem::with_id(app, menu_id, label, *enabled, accelerator)?;
                    handles.insert(id.clone(), ActionHandle::Item(entry.clone()));
                    built.push(Box::new(entry));
                }
            }
            NativeMenuItem::Native { role, label } => built.push(native_item(app, *role, label)?),
            NativeMenuItem::Separator => built.push(Box::new(PredefinedMenuItem::separator(app)?)),
            NativeMenuItem::Submenu { label, items } => {
                built.push(Box::new(build_submenu(app, label, items, handles)?));
            }
        }
    }
    let refs: Vec<&dyn IsMenuItem<Wry>> = built.iter().map(|item| item.as_ref()).collect();
    SubmenuBuilder::new(app, label).items(&refs).build()
}

fn native_item(
    app: &AppHandle,
    role: NativeRole,
    label: &str,
) -> tauri::Result<Box<dyn IsMenuItem<Wry>>> {
    let text = Some(label);
    Ok(match role {
        NativeRole::About => Box::new(PredefinedMenuItem::about(app, text, None)?),
        NativeRole::Services => Box::new(PredefinedMenuItem::services(app, text)?),
        NativeRole::Hide => Box::new(PredefinedMenuItem::hide(app, text)?),
        NativeRole::HideOthers => Box::new(PredefinedMenuItem::hide_others(app, text)?),
        NativeRole::ShowAll => Box::new(PredefinedMenuItem::show_all(app, text)?),
        NativeRole::Quit => Box::new(PredefinedMenuItem::quit(app, text)?),
        // Couper, copier, coller et tout sélectionner vont au premier répondant : un champ de
        // texte les traite lui-même ; hors champ, le clavier de l'UI les a déjà traités.
        NativeRole::Cut => Box::new(PredefinedMenuItem::cut(app, text)?),
        NativeRole::Copy => Box::new(PredefinedMenuItem::copy(app, text)?),
        NativeRole::Paste => Box::new(PredefinedMenuItem::paste(app, text)?),
        NativeRole::SelectAll => Box::new(PredefinedMenuItem::select_all(app, text)?),
        NativeRole::Minimize => Box::new(MenuItem::with_id(
            app,
            MINIMIZE_ID,
            label,
            true,
            None::<&str>,
        )?),
        NativeRole::Zoom => Box::new(PredefinedMenuItem::maximize(app, text)?),
        NativeRole::Fullscreen => Box::new(PredefinedMenuItem::fullscreen(app, text)?),
        NativeRole::CloseWindow => Box::new(PredefinedMenuItem::close_window(app, text)?),
        NativeRole::BringAllToFront => Box::new(PredefinedMenuItem::bring_all_to_front(app, text)?),
    })
}

/// Clic dans le menu natif (branché par `lib.rs`). Les actions vont TOUJOURS à la fenêtre
/// principale, même si la fenêtre de l'agent détachée a le focus : c'est elle qui a l'état.
pub fn on_menu_event(app: &AppHandle, id: &str) {
    if let Some(action) = id.strip_prefix(ACTION_PREFIX) {
        let event = NativeMenuAction {
            id: action.to_string(),
        };
        if let Err(e) = tauri_specta::Event::emit_to(&event, app, "main") {
            tracing::warn!(error = %e, "action du menu natif non transmise");
        }
    } else if id == MINIMIZE_ID {
        let focused = app
            .webview_windows()
            .into_values()
            .find(|window| window.is_focused().unwrap_or(false));
        if let Some(window) = focused.or_else(|| app.get_webview_window("main"))
            && let Err(e) = window.minimize()
        {
            tracing::warn!(error = %e, "fenêtre non placée dans le Dock");
        }
    }
}

/// Fond de la fenêtre (ce qu'on voit avant le premier rendu et pendant un redimensionnement),
/// en sRGB : `--color-bg` de `ui/src/styles/tokens.css`, sombre puis clair.
const BACKGROUND_DARK: (u8, u8, u8) = (14, 12, 11);
const BACKGROUND_LIGHT: (u8, u8, u8) = (231, 227, 222);

/// Suit le thème de l'UI (macOS) : apparence de la fenêtre (feux, menus, barres de
/// défilement) et couleur de fond. Ne touche pas aux autres fenêtres.
#[tauri::command]
#[specta::specta]
pub fn set_window_theme(window: tauri::WebviewWindow, dark: bool) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let (r, g, b) = if dark {
        BACKGROUND_DARK
    } else {
        BACKGROUND_LIGHT
    };
    let theme = if dark {
        tauri::Theme::Dark
    } else {
        tauri::Theme::Light
    };
    window.set_theme(Some(theme)).map_err(|e| e.to_string())?;
    window
        .set_background_color(Some(tauri::window::Color(r, g, b, 255)))
        .map_err(|e| e.to_string())
}

/// Montre la fenêtre principale, cachée au lancement sous macOS (`tauri.macos.conf.json`) pour
/// ne jamais montrer de fenêtre vide : appelée par l'UI dès son premier rendu.
#[tauri::command]
#[specta::specta]
pub fn show_main_window(app: AppHandle) {
    show_main(&app);
}

pub fn show_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_visible().unwrap_or(true) {
        return;
    }
    if let Err(e) = window.show().and_then(|()| window.set_focus()) {
        tracing::warn!(error = %e, "fenêtre principale non affichée");
    }
}

/// Retour du trackpad quand un glisser s'aimante (motif « alignement » de macOS). L'UI limite
/// déjà la fréquence (`ui/src/lib/haptics.ts`). Rien hors macOS, ni sans trackpad Force Touch.
#[tauri::command]
#[specta::specta]
pub fn snap_feedback() {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{
            NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
            NSHapticFeedbackPerformer,
        };
        NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
            NSHapticFeedbackPattern::Alignment,
            NSHapticFeedbackPerformanceTime::Now,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(id: &str, enabled: bool, checked: Option<bool>) -> NativeMenuItem {
        NativeMenuItem::Action {
            id: id.into(),
            label: id.into(),
            accelerator: None,
            enabled,
            checked,
        }
    }

    fn menu(items: Vec<NativeMenuItem>) -> NativeMenu {
        NativeMenu {
            menus: vec![NativeTopMenu {
                label: "Édition".into(),
                role: None,
                items,
            }],
        }
    }

    #[test]
    fn a_state_change_keeps_the_same_shape_so_the_menu_is_updated_in_place() {
        let before = menu(vec![
            action("edit.undo", false, None),
            action("timeline.snapping", true, Some(false)),
        ]);
        let after = menu(vec![
            action("edit.undo", true, None),
            action("timeline.snapping", true, Some(true)),
        ]);
        assert_eq!(shape(&before), shape(&after));
        assert_eq!(
            states(&after),
            vec![
                ("edit.undo".into(), true, None),
                ("timeline.snapping".into(), true, Some(true)),
            ]
        );
    }

    #[test]
    fn a_new_label_or_a_new_checkbox_rebuilds_the_menu() {
        let before = menu(vec![action("edit.undo", true, None)]);
        let mut renamed = before.clone();
        if let NativeMenuItem::Action { label, .. } = &mut renamed.menus[0].items[0] {
            *label = "Undo".into();
        }
        assert_ne!(shape(&before), shape(&renamed));
        let checkbox = menu(vec![action("edit.undo", true, Some(false))]);
        assert_ne!(shape(&before), shape(&checkbox));
    }

    #[test]
    fn states_are_read_inside_submenus() {
        let nested = menu(vec![NativeMenuItem::Submenu {
            label: "Timeline".into(),
            items: vec![action("timeline.cut", false, None)],
        }]);
        assert_eq!(states(&nested), vec![("timeline.cut".into(), false, None)]);
    }

    #[test]
    fn the_menu_description_is_read_from_the_ui_json() {
        let json = r#"{"menus":[{"label":"Bobine","role":null,"items":[
            {"kind":"native","role":"about","label":"À propos de Bobine"},
            {"kind":"separator"},
            {"kind":"action","id":"file.save","label":"Enregistrer","accelerator":"CmdOrCtrl+S","enabled":true,"checked":null},
            {"kind":"submenu","label":"Thème","items":[]}
        ]},{"label":"Aide","role":"help","items":[]}]}"#;
        let parsed: NativeMenu = serde_json::from_str(json).expect("description valide");
        assert_eq!(parsed.menus.len(), 2);
        assert_eq!(parsed.menus[1].role, Some(TopMenuRole::Help));
        assert_eq!(parsed.menus[0].items.len(), 4);
    }
}
