//! LUT `.cube` (refonte des effets, FX-3) : lecture et vérification d'un fichier choisi par
//! l'utilisateur pour l'effet `lut`.
//!
//! Le chemin vient d'un projet, donc peut-être d'ailleurs : il n'est lu que par
//! `persist::read_limited` (fichier local ordinaire, taille plafonnée, extension `.cube`), et
//! le texte est vérifié ligne à ligne (taille de la grille bornée, nombre de valeurs exact,
//! nombres finis). Jamais un chemin venu de Bob ou du MCP : seule la commande `SetEffectLut`,
//! réservée à l'app, le pose.

use std::path::Path;

/// Plus grand fichier `.cube` lu (une grille 65 × 65 × 65 en texte tient dans ~8 Mo).
pub const MAX_LUT_BYTES: u64 = 16 * 1024 * 1024;
/// Côtés de grille acceptés.
pub const MIN_LUT_SIZE: u32 = 2;
pub const MAX_LUT_SIZE: u32 = 65;
/// Chemin le plus long accepté dans l'option `file`.
pub const MAX_LUT_PATH_LEN: usize = 4096;

/// Une LUT 3D : `size`³ couleurs (r, g, b de 0 à 1), le rouge varie le plus vite, puis le vert,
/// puis le bleu (ordre du format `.cube`).
#[derive(Debug, Clone, PartialEq)]
pub struct CubeLut {
    pub size: u32,
    pub values: Vec<[f32; 3]>,
}

/// Lit le texte d'un fichier `.cube` (3D seulement, domaine 0 à 1).
pub fn parse_cube(text: &str) -> Result<CubeLut, String> {
    let mut size: Option<u32> = None;
    let mut values: Vec<[f32; 3]> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or_default();
        match first {
            "TITLE" => continue,
            "LUT_1D_SIZE" => return Err("1D LUTs are not supported".into()),
            "LUT_3D_SIZE" => {
                let n: u32 = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or("LUT_3D_SIZE needs a number")?;
                if !(MIN_LUT_SIZE..=MAX_LUT_SIZE).contains(&n) {
                    return Err(format!(
                        "LUT_3D_SIZE {n} is out of range ({MIN_LUT_SIZE} to {MAX_LUT_SIZE})"
                    ));
                }
                size = Some(n);
            }
            "DOMAIN_MIN" | "DOMAIN_MAX" => {
                let expected = if first == "DOMAIN_MIN" { 0.0 } else { 1.0 };
                let triple: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
                if triple.len() != 3 || triple.iter().any(|v| *v != expected) {
                    return Err(format!("{first} other than {expected} is not supported"));
                }
            }
            _ => {
                let Some(n) = size else {
                    return Err("values before LUT_3D_SIZE".into());
                };
                let numbers: Vec<f32> = line
                    .split_whitespace()
                    .map(|w| w.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("unreadable line: {line:.40}"))?;
                let [r, g, b] = numbers[..] else {
                    return Err(format!("a color needs three numbers: {line:.40}"));
                };
                if ![r, g, b].iter().all(|v| v.is_finite()) {
                    return Err("a color is not a finite number".into());
                }
                if values.len() as u64 >= u64::from(n).pow(3) {
                    return Err("more colors than LUT_3D_SIZE³".into());
                }
                values.push([r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]);
            }
        }
    }
    let size = size.ok_or("no LUT_3D_SIZE")?;
    if values.len() as u64 != u64::from(size).pow(3) {
        return Err(format!(
            "{} colors for a {size}³ grid ({} expected)",
            values.len(),
            u64::from(size).pow(3)
        ));
    }
    Ok(CubeLut { size, values })
}

/// Lit un fichier `.cube` désigné par un projet (voir le haut du module).
pub fn load_cube(path: &Path) -> Result<CubeLut, String> {
    let bytes =
        crate::persist::read_limited(path, MAX_LUT_BYTES, &["cube"]).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_owned())?;
    parse_cube(&text)
}

/// Problème du chemin d'une LUT dans un projet (vide = pas de LUT), `None` s'il est acceptable.
/// Aucun accès au disque : seulement la forme (absolu, local, `.cube`, longueur bornée).
pub fn path_problem(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let as_path = Path::new(path);
    let cube = as_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cube"));
    if path.len() > MAX_LUT_PATH_LEN
        || path.contains('\0')
        || !as_path.is_absolute()
        || crate::persist::is_remote_path(as_path)
        || !cube
    {
        return Some("a LUT file must be a local absolute path to a .cube file".into());
    }
    None
}

/// Clé d'une LUT pour le rendu (FNV-1a 64 bits du chemin) : stable d'une version de Rust à
/// l'autre, la même au lecteur et à l'export.
pub fn lut_key(path: &str) -> u64 {
    path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(n: u32) -> String {
        let mut text = format!("TITLE \"x\"\n# commentaire\nLUT_3D_SIZE {n}\n");
        let step = 1.0 / (n - 1) as f32;
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    text += &format!(
                        "{} {} {}\n",
                        r as f32 * step,
                        g as f32 * step,
                        b as f32 * step
                    );
                }
            }
        }
        text
    }

    #[test]
    fn an_identity_cube_is_read_with_red_varying_fastest() {
        let lut = parse_cube(&identity(3)).unwrap();
        assert_eq!(lut.size, 3);
        assert_eq!(lut.values.len(), 27);
        assert_eq!(lut.values[1], [0.5, 0.0, 0.0]);
        assert_eq!(lut.values[3], [0.0, 0.5, 0.0]);
        assert_eq!(lut.values[26], [1.0, 1.0, 1.0]);
    }

    #[test]
    fn a_hostile_cube_is_refused() {
        assert!(parse_cube("LUT_3D_SIZE 1000\n").is_err());
        assert!(parse_cube("LUT_1D_SIZE 16\n").is_err());
        assert!(parse_cube("0 0 0\n").is_err());
        assert!(parse_cube("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(parse_cube("LUT_3D_SIZE 2\nNaN 0 0\n").is_err());
        assert!(parse_cube("DOMAIN_MIN -1 0 0\n").is_err());
        let too_many = identity(2) + "0 0 0\n";
        assert!(parse_cube(&too_many).is_err());
    }

    #[test]
    fn only_a_local_absolute_cube_path_is_accepted() {
        assert_eq!(path_problem(""), None);
        assert!(path_problem("relative.cube").is_some());
        assert!(path_problem("/tmp/look.png").is_some());
        assert!(path_problem("http://example.com/x.cube").is_some());
        assert!(path_problem("//server/share/x.cube").is_some());
        #[cfg(unix)]
        assert_eq!(path_problem("/Users/me/Looks/Film.CUBE"), None);
    }

    #[test]
    fn a_missing_or_wrongly_named_file_is_refused_when_loaded() {
        assert!(load_cube(Path::new("/nonexistent/x.cube")).is_err());
        assert!(load_cube(Path::new("/etc/hosts")).is_err());
    }
}
