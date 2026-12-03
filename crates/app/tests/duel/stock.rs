//! Médias libres pour le banc (`find_media` de Bob) SANS l'API du site : Openverse (photos,
//! sons) et Wikimedia Commons (vidéos, photos), interrogés directement, sans clé. Les résultats
//! prennent la forme de `GET /api/media/search` puis passent par `found::parse_results`, la MÊME
//! revérification que dans l'app (licence, hôtes, id). Pexels et Pixabay demandent une clé : absents.

use editor_ai::found::{self, FindRequest, FoundKind, FoundMedia};
use serde_json::{Value, json};
use std::time::Duration;

/// Résultats gardés par source (Bob en voit au plus une douzaine).
const PER_SOURCE: usize = 8;

fn get_json(url: &str) -> Result<Value, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent();
    agent
        .get(url)
        .header("User-Agent", "BobineBench/0.1 (banc interne)")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json::<Value>()
        .map_err(|e| e.to_string())
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Code de licence de l'API du site depuis celui d'Openverse ou le nom court de Wikimedia.
fn license(code: &str) -> Option<&'static str> {
    let c = code.trim().to_lowercase();
    if c == "cc0" || c.starts_with("cc0") || c.starts_with("cc-zero") {
        Some("cc0")
    } else if c == "pdm" || c.contains("public domain") {
        Some("pdm")
    } else if c == "by-sa" || c.starts_with("cc by-sa") {
        Some("cc-by-sa")
    } else if c == "by" || (c.starts_with("cc by") && !c.contains("nc") && !c.contains("nd")) {
        Some("cc-by")
    } else {
        None
    }
}

fn safe_id(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(60)
        .collect()
}

/// Openverse : photos (`images`) ou sons (`audio`).
fn openverse(request: &FindRequest) -> Vec<Value> {
    let (path, kind) = match request.kind {
        FoundKind::Photo => ("images", "photo"),
        FoundKind::Audio => ("audio", "audio"),
        FoundKind::Video => return Vec::new(),
    };
    let mut url = format!(
        "https://api.openverse.org/v1/{path}/?q={}&license=by,by-sa,cc0,pdm&page_size=20",
        encode(&request.query)
    );
    if let (FoundKind::Photo, Some(o)) = (request.kind, &request.orientation) {
        let aspect = match o.as_str() {
            "portrait" => "tall",
            "square" => "square",
            _ => "wide",
        };
        url += &format!("&aspect_ratio={aspect}");
    }
    let Ok(body) = get_json(&url) else {
        return Vec::new();
    };
    body["results"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            let license = license(r["license"].as_str()?)?;
            let file = r["url"].as_str()?;
            let preview = r["thumbnail"].as_str().unwrap_or(file);
            Some(json!({
                "id": format!("openverse-{kind}-{}", safe_id(r["id"].as_str()?)),
                "kind": kind,
                "source": "openverse",
                "title": r["title"].as_str().unwrap_or(""),
                "preview_url": if kind == "audio" { file } else { preview },
                "file_url": file,
                "width": r["width"].as_u64().unwrap_or(0),
                "height": r["height"].as_u64().unwrap_or(0),
                "duration_s": r["duration"].as_f64().map(|ms| ms / 1000.0),
                "license": license,
                "license_url": r["license_url"].as_str(),
                "author": r["creator"].as_str().unwrap_or(""),
                "page_url": r["foreign_landing_url"].as_str().unwrap_or(""),
            }))
        })
        .collect()
}

/// Wikimedia Commons : vidéos et photos (recherche de fichiers, licence dans les métadonnées).
fn wikimedia(request: &FindRequest) -> Vec<Value> {
    let (filter, kind, mime) = match request.kind {
        FoundKind::Video => ("filetype:video", "video", "video/"),
        FoundKind::Photo => ("filetype:bitmap", "photo", "image/"),
        FoundKind::Audio => ("filetype:audio", "audio", "audio/"),
    };
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&format=json&generator=search\
         &gsrnamespace=6&gsrlimit=20&gsrsearch={}+{filter}&prop=imageinfo\
         &iiprop=url|size|mime|extmetadata&iiurlwidth=480\
         &iiextmetadatafilter=LicenseShortName|Artist|ObjectName",
        encode(&request.query)
    );
    let Ok(body) = get_json(&url) else {
        return Vec::new();
    };
    let pages = body["query"]["pages"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    pages
        .values()
        .filter_map(|p| {
            let info = p["imageinfo"].get(0)?;
            if !info["mime"].as_str()?.starts_with(mime) {
                return None;
            }
            let meta = &info["extmetadata"];
            let license = license(meta["LicenseShortName"]["value"].as_str()?)?;
            // Pas plus de 300 Mo : le téléchargement est plafonné de toute façon.
            if info["size"].as_u64().unwrap_or(0) > 300 * 1024 * 1024 {
                return None;
            }
            let file = info["url"].as_str()?;
            let author = meta["Artist"]["value"].as_str().unwrap_or("");
            // L'auteur de Commons est du HTML : seulement le texte.
            let author: String = {
                let mut inside = false;
                author
                    .chars()
                    .filter(|c| {
                        if *c == '<' {
                            inside = true;
                        } else if *c == '>' {
                            inside = false;
                            return false;
                        }
                        !inside
                    })
                    .collect()
            };
            Some(json!({
                "id": format!("wikimedia-{kind}-{}", p["pageid"].as_u64()?),
                "kind": kind,
                "source": "wikimedia",
                "title": p["title"].as_str().unwrap_or("").trim_start_matches("File:"),
                "preview_url": info["thumburl"].as_str().unwrap_or(file),
                "file_url": file,
                "width": info["width"].as_u64().unwrap_or(0),
                "height": info["height"].as_u64().unwrap_or(0),
                "duration_s": info["duration"].as_f64(),
                "license": license,
                "author": author.trim(),
                "page_url": info["descriptionurl"].as_str().unwrap_or(""),
            }))
        })
        .collect()
}

/// La recherche du banc : les deux sources, tour à tour, revérifiées comme dans l'app.
pub fn search(request: &FindRequest) -> Result<Vec<FoundMedia>, String> {
    let a = openverse(request);
    let b = wikimedia(request);
    let mut results = Vec::new();
    for i in 0..PER_SOURCE {
        results.extend(a.get(i).cloned());
        results.extend(b.get(i).cloned());
    }
    let found = found::parse_results(&json!({ "results": results }), request.kind);
    if found.is_empty() {
        return Err(format!(
            "no free {} found for « {} »",
            request.kind.as_str(),
            request.query
        ));
    }
    Ok(found)
}
