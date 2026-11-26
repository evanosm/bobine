//! Polices : le jeu OFL embarqué, les polices du système et celles importées dans le projet.
//!
//! Les polices embarquées sont compilées dans le binaire (`include_bytes!`) : le rendu d'un
//! projet qui les utilise est le même sur toutes les machines. Les fichiers et leurs licences
//! OFL sont dans `crates/graphics/fonts/` (source : github.com/google/fonts).

use parley::FontContext;
use std::collections::BTreeSet;
use std::path::Path;

/// Une police embarquée : nom de famille affiché et fichiers (variable ou statiques).
struct Embedded {
    family: &'static str,
    files: &'static [&'static [u8]],
}

// `include_bytes!` lit le fichier À LA COMPILATION et le range dans le binaire.
const EMBEDDED: &[Embedded] = &[
    Embedded {
        family: "Montserrat",
        files: &[include_bytes!("../fonts/montserrat/Montserrat[wght].ttf")],
    },
    Embedded {
        family: "Anton",
        files: &[include_bytes!("../fonts/anton/Anton-Regular.ttf")],
    },
    Embedded {
        family: "Bebas Neue",
        files: &[include_bytes!("../fonts/bebas-neue/BebasNeue-Regular.ttf")],
    },
    Embedded {
        family: "Archivo Black",
        files: &[include_bytes!(
            "../fonts/archivo-black/ArchivoBlack-Regular.ttf"
        )],
    },
    Embedded {
        family: "Poppins",
        files: &[
            include_bytes!("../fonts/poppins/Poppins-Regular.ttf"),
            include_bytes!("../fonts/poppins/Poppins-Medium.ttf"),
            include_bytes!("../fonts/poppins/Poppins-SemiBold.ttf"),
            include_bytes!("../fonts/poppins/Poppins-Bold.ttf"),
            include_bytes!("../fonts/poppins/Poppins-ExtraBold.ttf"),
            include_bytes!("../fonts/poppins/Poppins-Black.ttf"),
        ],
    },
    Embedded {
        family: "Inter",
        files: &[include_bytes!("../fonts/inter/Inter[opsz,wght].ttf")],
    },
    Embedded {
        family: "Bangers",
        files: &[include_bytes!("../fonts/bangers/Bangers-Regular.ttf")],
    },
    Embedded {
        family: "Rubik",
        files: &[include_bytes!("../fonts/rubik/Rubik[wght].ttf")],
    },
    Embedded {
        family: "Nunito",
        files: &[include_bytes!("../fonts/nunito/Nunito[wght].ttf")],
    },
    Embedded {
        family: "DM Serif Display",
        files: &[include_bytes!(
            "../fonts/dm-serif-display/DMSerifDisplay-Regular.ttf"
        )],
    },
];

/// Familles embarquées, dans l'ordre du sélecteur de police.
pub fn embedded_families() -> Vec<&'static str> {
    EMBEDDED.iter().map(|e| e.family).collect()
}

/// Poids total des polices embarquées, en octets (budget de knowledge/12 : moins de 8 Mo).
pub fn embedded_bytes() -> usize {
    EMBEDDED
        .iter()
        .flat_map(|e| e.files.iter())
        .map(|f| f.len())
        .sum()
}

/// Les polices connues du moteur de texte. Une par fil de rendu (viewer, export) : la base
/// des polices du système est lue une fois, à la création.
pub struct FontLibrary {
    pub(crate) context: FontContext,
    /// Familles des fichiers importés dans le projet.
    project: BTreeSet<String>,
    /// Fichiers déjà enregistrés (on ne relit pas un fichier à chaque modification du projet).
    registered: BTreeSet<String>,
}

impl Default for FontLibrary {
    fn default() -> Self {
        FontLibrary::new()
    }
}

/// Taille maximale d'une police importée (les plus grosses polices CJK font ~20 Mo).
const MAX_FONT_BYTES: u64 = 50 * 1024 * 1024;
/// Extensions acceptées pour une police importée.
const FONT_EXTENSIONS: &[&str] = &["ttf", "otf", "ttc", "otc"];

impl FontLibrary {
    pub fn new() -> FontLibrary {
        let mut context = FontContext::new();
        for embedded in EMBEDDED {
            for file in embedded.files {
                // `to_vec()` : copie des octets dans un tampon partagé par la base de polices.
                context
                    .collection
                    .register_fonts(file.to_vec().into(), None);
            }
        }
        FontLibrary {
            context,
            project: BTreeSet::new(),
            registered: BTreeSet::new(),
        }
    }

    /// Enregistre une police importée dans le projet (TTF, OTF). Renvoie ses familles.
    /// Un fichier illisible est ignoré (journalisé) : le texte retombe sur une autre police.
    pub fn register_file(&mut self, path: &Path) -> Vec<String> {
        let key = path.to_string_lossy().into_owned();
        if !self.registered.insert(key) {
            return Vec::new();
        }
        // Le chemin vient du projet (peut-être partagé) : fichier de police ordinaire et de
        // taille raisonnable seulement (ni `/dev/zero`, ni dossier, ni fichier énorme).
        let bytes = match editor_core::persist::read_limited(path, MAX_FONT_BYTES, FONT_EXTENSIONS)
        {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "police illisible");
                return Vec::new();
            }
        };
        let families = family_names(&mut self.context, bytes);
        self.project.extend(families.iter().cloned());
        families
    }

    /// Familles des polices importées dans le projet.
    pub fn project_families(&self) -> Vec<String> {
        self.project.iter().cloned().collect()
    }

    /// Familles des polices installées sur le système (triées, sans doublon).
    pub fn system_families(&mut self) -> Vec<String> {
        let embedded = embedded_families();
        let names: BTreeSet<String> = self
            .context
            .collection
            .family_names()
            .filter(|name| !embedded.contains(name) && !name.starts_with('@'))
            .map(str::to_owned)
            .collect();
        names
            .into_iter()
            .filter(|name| !self.project.contains(name))
            .collect()
    }

    /// Vrai si la famille est connue (embarquée, système ou importée).
    pub fn has_family(&mut self, name: &str) -> bool {
        self.context.collection.family_id(name).is_some()
    }
}

/// Familles d'un fichier de police (lit le fichier, l'enregistre dans `context`).
pub fn family_names(context: &mut FontContext, bytes: Vec<u8>) -> Vec<String> {
    let registered = context.collection.register_fonts(bytes.into(), None);
    let mut names: Vec<String> = registered
        .iter()
        .filter_map(|(id, _)| context.collection.family_name(*id).map(str::to_owned))
        .collect();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_fonts_fit_the_8_mb_budget() {
        assert!(embedded_bytes() < 8 * 1024 * 1024, "{}", embedded_bytes());
    }

    #[test]
    fn every_embedded_family_is_found_by_its_name() {
        let mut library = FontLibrary::new();
        for family in embedded_families() {
            assert!(library.has_family(family), "{family}");
        }
    }
}
