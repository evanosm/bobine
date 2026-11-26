//! Les extensions maison du dépôt (`extensions/`) restent valides : un thème ou un skill qui ne passerait
//! plus la validation (token retiré, valeur refusée) échoue ici, pas chez l'utilisateur.
#![allow(clippy::unwrap_used)] // code de test

use editor_extensions::{ExtensionKind, Package, Theme};
use std::path::PathBuf;

fn house(kind: &str) -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../extensions")
        .join(kind);
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("bobine.json").exists())
        .collect();
    dirs.sort();
    dirs
}

#[test]
fn every_house_theme_is_a_valid_package_with_light_and_dark_tokens() {
    let themes = house("themes");
    assert!(themes.len() >= 3, "Rose, Sauge et Minuit au moins");
    for dir in themes {
        let package = Package::from_dir(&dir).unwrap();
        assert_eq!(
            package.manifest.kind,
            ExtensionKind::Theme,
            "{}",
            dir.display()
        );
        let file = package.manifest.theme.as_deref().unwrap();
        let theme = Theme::parse(&package.files[file]).unwrap();
        assert!(
            !theme.light.is_empty() && !theme.dark.is_empty(),
            "{}",
            dir.display()
        );
        // Le rouge d'erreur garde son sens dans tous les thèmes.
        assert!(
            theme.light.contains_key("--color-danger") && theme.dark.contains_key("--color-danger")
        );
    }
}

#[test]
fn every_house_skill_is_a_valid_package_with_readable_instructions() {
    let skills = house("skills");
    assert!(
        skills.len() >= 4,
        "podcast, TikTok, gaming et titres au moins"
    );
    for dir in skills {
        let package = Package::from_dir(&dir).unwrap();
        assert_eq!(
            package.manifest.kind,
            ExtensionKind::Skill,
            "{}",
            dir.display()
        );
        let file = package.manifest.skill.as_deref().unwrap();
        let text = editor_extensions::skill::parse_skill(&package.files[file]).unwrap();
        assert!(!text.trim().is_empty(), "{}", dir.display());
    }
}
