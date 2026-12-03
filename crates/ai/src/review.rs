//! Autocritique (décision de l'utilisateur du 2026-11-27) : avant que l'utilisateur voie une
//! proposition, Bob relit ce qu'elle produit. Ce module calcule en local, sans appel au modèle,
//! un rapport du résultat : durée, chaque raccord de coupe avec les mots de part et d'autre
//! (coupe dans un mot, au milieu d'une phrase) et les textes ajoutés. Bob le compare à la
//! demande, puis confirme avec un message pour l'utilisateur ou corrige une fois.

use crate::transcript::{Transcript, Word, ends_sentence};
use editor_core::Flicks;
use editor_core::graphics::TextSource;
use editor_core::keyframes;
use editor_core::model::{Clip, ClipSource, Project, PropPath, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;

/// Raccords listés au plus (les suspects d'abord).
const MAX_JOINS: usize = 15;
/// Mots montés de part et d'autre d'un raccord.
const CONTEXT_WORDS: usize = 6;
/// Tolérance d'un bord de coupe dans un mot, en secondes (imprécision de Whisper).
const WORD_MARGIN: f64 = 0.04;

fn seconds(t: Flicks) -> f64 {
    t.0 as f64 / FLICKS_PER_SECOND as f64
}

/// `m:ss` (ou `h:mm:ss`) : ce que lit un humain.
pub fn clock(t: Flicks) -> String {
    let total = seconds(t).max(0.0).round() as i64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn joined(words: &[&Word]) -> String {
    words
        .iter()
        .map(|w| w.text.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Un bord de clip à `at` (secondes dans le média) : mot coupé, phrase interrompue.
struct Edge<'a> {
    before: Vec<&'a Word>,
    after: Vec<&'a Word>,
    inside: Option<&'a Word>,
}

fn edge(words: &[Word], at: f64) -> Edge<'_> {
    let inside = words
        .iter()
        .find(|w| w.start + WORD_MARGIN < at && at < w.end - WORD_MARGIN);
    let split = words.partition_point(|w| w.start < at);
    let from = split.saturating_sub(CONTEXT_WORDS);
    Edge {
        before: words[from..split].iter().collect(),
        after: words[split..].iter().take(CONTEXT_WORDS).collect(),
        inside,
    }
}

/// Une ligne du rapport : position sur la timeline, ce qu'on entend, ce qui cloche.
struct Line {
    at: Flicks,
    text: String,
    flags: Vec<String>,
}

/// Clips média de la séquence active, un par groupe lié, dans l'ordre de la timeline.
fn media_clips(project: &Project) -> Vec<&Clip> {
    let mut clips: Vec<&Clip> = Vec::new();
    if let Some(sequence) = project.active() {
        for track in &sequence.tracks {
            for clip in &track.clips {
                let linked_known = clip.link.is_some() && clips.iter().any(|c| c.link == clip.link);
                if clip.media().is_some() && clip.enabled && !linked_known {
                    clips.push(clip);
                }
            }
        }
    }
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

/// Matière retirée au plus entre deux clips du même média pour que leur raccord soit un
/// resserrement DANS la phrase (hésitation, blanc), pas un saut (secondes).
const TIGHTENED_S: f64 = 2.5;
/// Un clip monté plus court que ça passe en un éclair (secondes).
const MIN_CLIP_S: f64 = 0.3;

/// La phrase (au sens de `transcript::sentences`) qui contient le mot `index`.
fn sentence_of(words: &[Word], index: usize) -> &[Word] {
    let mut first = 0;
    for sentence in crate::transcript::sentences(words) {
        if index < first + sentence.len() {
            return sentence;
        }
        first += sentence.len();
    }
    &[]
}

/// Ce qui manque à un clip qui commence au milieu d'une phrase : où elle commence dans le média.
/// Bob prétendait la phrase « impossible à récupérer » alors qu'elle était entière une seconde
/// plus tôt (essai du 2026-12-02).
fn opening_hint(words: &[Word], at: f64) -> String {
    let split = words.partition_point(|w| w.start < at);
    let sentence = sentence_of(words, split.min(words.len().saturating_sub(1)));
    let missing: Vec<&Word> = sentence.iter().filter(|w| w.start < at).collect();
    let media_clock = |s: f64| clock(Flicks((s * FLICKS_PER_SECOND as f64) as i64));
    match (missing.first(), missing.last()) {
        (Some(first), Some(last)) => format!(
            "starts mid-sentence: the sentence opens {:.1} s earlier in the media with «{}» \
            (media {}); the word just before the cut is «{}» (media {}): start at one of them \
            or pick another take",
            at - first.start,
            joined(&missing),
            media_clock(first.start),
            last.text.trim(),
            media_clock(last.start),
        ),
        _ => "starts mid-sentence".into(),
    }
}

/// Pareil pour une fin : où la phrase se termine dans le média.
fn ending_hint(words: &[Word], at: f64, who: &str) -> String {
    let split = words.partition_point(|w| w.start < at);
    let sentence = sentence_of(words, split.saturating_sub(1));
    let missing: Vec<&Word> = sentence.iter().filter(|w| w.start >= at).collect();
    match missing.last() {
        Some(last) => format!(
            "{who} mid-sentence: the sentence goes on with «{}» until media {}: end there or \
            pick another take",
            joined(&missing),
            clock(Flicks((last.end * FLICKS_PER_SECOND as f64) as i64)),
        ),
        None => format!("{who} mid-sentence"),
    }
}

fn joins(project: &Project, transcript: &dyn Fn(&str) -> Option<Transcript>) -> Vec<Line> {
    let clips = media_clips(project);
    let mut lines = Vec::new();
    for (i, clip) in clips.iter().enumerate() {
        let Some(media) = clip.media() else { continue };
        let Some(text) = transcript(&media.0) else {
            continue;
        };
        let words = text.words();
        let (from, to) = clip.material_range();
        let previous = i.checked_sub(1).map(|p| clips[p]);
        // Raccord : ce clip suit directement le précédent sur la timeline.
        let follows = previous.is_some_and(|p| p.end() == clip.timeline_start);
        // Même média, un peu plus loin : seule une hésitation ou un blanc est retiré, la phrase
        // continue (« la maison, | l'arrivée des enfants » n'est pas un défaut).
        // Seulement si la phrase CONTINUE à travers le raccord (le clip d'avant ne finit pas
        // sa phrase) : « …l'IA. | vrai courtier augmenté » a perdu son « Un » (2026-12-02).
        let tightened = follows
            && previous.is_some_and(|p| {
                let p_to = seconds(p.material_range().1);
                let p_ends_sentence = edge(&words, p_to)
                    .before
                    .last()
                    .is_some_and(|w| ends_sentence(&w.text));
                p.media() == clip.media()
                    && !p_ends_sentence
                    && p_to <= seconds(from) + WORD_MARGIN
                    && seconds(from) - p_to <= TIGHTENED_S
            });
        // Un clip si court qu'il passe en un éclair (« ? » seul, 0,18 s, 2026-12-02).
        let flash = clip.duration < Flicks((MIN_CLIP_S * FLICKS_PER_SECOND as f64) as i64);
        let start = edge(&words, seconds(from));
        let mut flags = Vec::new();
        if flash {
            flags.push(format!(
                "a {:.1} s clip flashes by: remove it or make it longer",
                seconds(clip.duration)
            ));
        }
        if let Some(w) = start.inside {
            flags.push(format!("starts inside the word «{}»", w.text.trim()));
        }
        if !tightened && start.before.last().is_some_and(|w| !ends_sentence(&w.text)) {
            flags.push(opening_hint(&words, seconds(from)));
        }
        if follows && let Some(p) = previous {
            let (_, p_to) = p.material_range();
            let p_words = p.media().and_then(|m| transcript(&m.0)).map(|t| t.words());
            if let Some(p_words) = &p_words {
                let end = edge(p_words, seconds(p_to));
                if let Some(w) = end.inside {
                    flags.push(format!(
                        "previous clip ends inside the word «{}»",
                        w.text.trim()
                    ));
                }
                if !tightened && end.before.last().is_some_and(|w| !ends_sentence(&w.text)) {
                    flags.push(ending_hint(p_words, seconds(p_to), "previous clip ends"));
                }
                lines.push(Line {
                    at: clip.timeline_start,
                    text: format!("«…{}» | «{}…»", joined(&end.before), joined(&start.after)),
                    flags,
                });
                continue;
            }
        }
        lines.push(Line {
            at: clip.timeline_start,
            text: format!("opens on «{}…»", joined(&start.after)),
            flags,
        });
        // Fin du dernier clip, ou avant un trou : ce qu'on entend en dernier.
        let next_follows = clips
            .get(i + 1)
            .is_some_and(|n| n.timeline_start == clip.end());
        if !next_follows {
            let end = edge(&words, seconds(to));
            let mut flags = Vec::new();
            if let Some(w) = end.inside {
                flags.push(format!("ends inside the word «{}»", w.text.trim()));
            }
            if end.before.last().is_some_and(|w| !ends_sentence(&w.text)) {
                flags.push(ending_hint(&words, seconds(to), "ends"));
            } else if let Some(next) = end.after.first()
                && crate::assemble::continues(&next.text)
                && end.before.last().is_some_and(|w| next.start - w.end < 0.6)
            {
                flags.push(format!(
                    "ends mid-thought: the speaker goes on with «{}…»",
                    joined(&end.after)
                ));
            }
            lines.push(Line {
                at: clip.end(),
                text: format!("ends on «…{}»", joined(&end.before)),
                flags,
            });
        }
    }
    lines
}

/// Textes ajoutés ou changés par la proposition.
fn texts(before: &Project, after: &Project) -> Vec<String> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let old = before.active();
    sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter_map(|clip| {
            let ClipSource::Text(text) = &clip.source else {
                return None;
            };
            let TextSource { text, .. } = text.as_ref();
            let unchanged = old.is_some_and(|s| {
                s.tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .any(|c| c == clip)
            });
            (!unchanged).then(|| {
                format!(
                    "- text «{}» from {} to {} ({:.1} s)",
                    text.replace('\n', " / "),
                    clock(clip.timeline_start),
                    clock(clip.end()),
                    seconds(clip.duration)
                )
            })
        })
        .collect()
}

/// Lignes d'animation listées au plus.
const MAX_MOTION: usize = 12;

/// Nom court d'une propriété (`"position"`, `{"effect": …}` → `effect`).
fn prop_name(prop: &PropPath) -> String {
    match serde_json::to_value(prop) {
        Ok(serde_json::Value::String(name)) => name,
        Ok(serde_json::Value::Object(map)) => map.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

/// Le genre d'un calque ajouté (les médias et les textes sont décrits ailleurs).
fn layer_kind(clip: &Clip) -> Option<&'static str> {
    match clip.source {
        ClipSource::Camera => Some("camera"),
        ClipSource::Null => Some("null"),
        ClipSource::Shape(_) => Some("shape"),
        ClipSource::Adjustment => Some("effect layer"),
        ClipSource::Group(_) => Some("group"),
        _ => None,
    }
}

/// Motion design (0.6-E) : calques ajoutés, et pour chaque clip dont l'animation change, les
/// propriétés animées, le nombre de keyframes et leur étendue en temps de la séquence (ce que
/// Bob ne voit pas sans `look_sequence` : un mouvement trop court, trop long ou décalé).
fn motion(before: &Project, after: &Project) -> Vec<String> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let old: Vec<&Clip> = before
        .active()
        .map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()).collect())
        .unwrap_or_default();
    let mut lines = Vec::new();
    for clip in sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
        let previous = old.iter().find(|c| c.id == clip.id);
        if previous.is_none()
            && let Some(kind) = layer_kind(clip)
        {
            lines.push(format!(
                "- new {kind} «{}» from {} to {}",
                clip.id,
                clock(clip.timeline_start),
                clock(clip.end())
            ));
        }
        let mut props = Vec::new();
        let mut times: Vec<Flicks> = Vec::new();
        for prop in keyframes::animatable_props(clip) {
            let now = keyframes::anim_json(clip, &prop);
            if previous.is_some_and(|p| keyframes::anim_json(p, &prop) == now) {
                continue;
            }
            let keys = now
                .as_ref()
                .filter(|a| a["type"] == "keyframed")
                .and_then(|a| a["value"].as_array().cloned())
                .unwrap_or_default();
            if keys.is_empty() {
                continue;
            }
            props.push(prop_name(&prop));
            times.extend(
                keys.iter()
                    .filter_map(|k| k["time"].as_i64())
                    .map(|t| Flicks(clip.timeline_start.0 + t)),
            );
        }
        if let (Some(first), Some(last)) = (times.iter().min(), times.iter().max()) {
            props.dedup();
            lines.push(format!(
                "- «{}» {}: {} keyframes, {:.2} s to {:.2} s ({:.2} s)",
                clip.id,
                props.join(", "),
                times.len(),
                seconds(*first),
                seconds(*last),
                seconds(*last) - seconds(*first)
            ));
        }
    }
    if lines.len() > MAX_MOTION {
        let more = lines.len() - MAX_MOTION;
        lines.truncate(MAX_MOTION);
        lines.push(format!("- … {more} more"));
    }
    lines
}
/// Images regardées au plus pendant l'autocritique : assez pour juger, peu de tokens.
pub const MAX_LOOKS: usize = 4;

/// Les clips visibles que la proposition ajoute ou dont l'apparence change (source, effets,
/// transformation, keyframes). Une coupe ou un déplacement ne change pas `props` : il n'est pas
/// regardé, le rapport textuel suffit.
fn visual_changes<'a>(before: &Project, after: &'a Project) -> Vec<&'a Clip> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let old: Vec<&Clip> = before
        .active()
        .map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()).collect())
        .unwrap_or_default();
    let mut clips: Vec<&Clip> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|clip| clip.enabled)
        .filter(|clip| match old.iter().find(|c| c.id == clip.id) {
            None => true,
            Some(previous) => previous.props != clip.props || previous.source != clip.source,
        })
        .collect();
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

/// Instants à regarder pour juger le rendu d'une proposition visuelle (titres, effets,
/// animations), au plus `MAX_LOOKS`, alignés sur les images de la séquence. Un seul clip :
/// pendant l'entrée, au milieu, avant la sortie. Deux : l'entrée et le milieu de chacun.
/// Davantage : le milieu des premiers. Vide si la proposition ne change rien à l'image.
pub fn look_times(before: &Project, after: &Project) -> Vec<Flicks> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let clips = visual_changes(before, after);
    let fps = sequence.fps;
    // Un quart de seconde : le milieu d'une entrée typique (0,3 à 0,8 s).
    let entry = Flicks(FLICKS_PER_SECOND / 4);
    let mut times = Vec::new();
    for clip in clips.iter().take(MAX_LOOKS) {
        let (start, end) = (clip.timeline_start, clip.end());
        let middle = Flicks(start.0 + clip.duration.0 / 2);
        let early = Flicks(start.0 + entry.0.min(clip.duration.0 / 4));
        let late = Flicks(end.0 - entry.0.min(clip.duration.0 / 4));
        match clips.len() {
            1 => times.extend([early, middle, late]),
            2 => times.extend([early, middle]),
            _ => times.push(middle),
        }
    }
    let last = sequence.duration() - Flicks(1);
    let mut frames: Vec<i64> = times
        .into_iter()
        .filter(|t| *t <= last)
        .map(|t| t.to_frame_floor(fps))
        .collect();
    frames.dedup();
    frames.truncate(MAX_LOOKS);
    frames
        .into_iter()
        .map(|f| Flicks::from_frame(f, fps))
        .collect()
}

/// Plateformes et noms de l'app : cités dans une demande sans devoir être écrits à l'image.
pub(crate) const NOT_NAMES: [&str; 9] = [
    "tiktok",
    "youtube",
    "instagram",
    "reels",
    "shorts",
    "bob",
    "bobine",
    "linkedin",
    "snapchat",
];

/// Noms propres de la demande (une majuscule hors début de phrase, ou une majuscule au milieu
/// du mot : « WeSur ») qu'aucun texte de la proposition n'écrit alors qu'elle en a : le
/// transcript les écrit sans doute autrement (« oui sûr »). Ligne d'avertissement pour Bob, vide
/// sinon (2026-12-01 : marque mal écrite dans les sous-titres de la pub).
pub fn missing_names(prompt: &str, after: &Project) -> String {
    // La séquence montée seulement : une autre séquence du projet qui écrit déjà le nom
    // cachait la faute (« Wissure » laissé le 2026-12-02).
    let texts: Vec<String> = after
        .active()
        .into_iter()
        .flat_map(|s| s.tracks.iter())
        .flat_map(|t| t.clips.iter())
        .filter_map(|c| match &c.source {
            ClipSource::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect();
    if texts.is_empty() {
        return String::new();
    }
    let written_texts = texts.join(" ");
    let all = written_texts.to_lowercase();
    let mut missing: Vec<String> = Vec::new();
    let mut sentence_start = true;
    // Les mots d'un nom de séquence (« TikTok - 8.8 w/ Gemini ») ne sont pas des noms à sous-titrer.
    let sequence_words: String = after
        .sequences
        .iter()
        .map(|s| s.name.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    for raw in prompt.split_whitespace() {
        let word: String = raw.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        let upper_inside = word.chars().skip(1).any(char::is_uppercase);
        let capital = word.chars().next().is_some_and(char::is_uppercase);
        if word.chars().count() >= 3
            && (upper_inside || (capital && !sentence_start))
            && !NOT_NAMES.contains(&word.to_lowercase().as_str())
            && !all.contains(&word.to_lowercase())
            && !missing.contains(&word)
            && !sequence_words.contains(&word.to_lowercase())
        {
            missing.push(word);
        }
        // « & », « - » : une nouvelle consigne commence (« oublie tout & Fait 1 tiktok »).
        sentence_start = raw.ends_with(['.', '!', '?', ':', '&', '-']);
    }
    let mut out = String::new();
    if !missing.is_empty() {
        out += &format!(
            "⚠ The request names {} but no text of the proposal writes it: the transcript may spell \
            it otherwise; fix the captions with `style.spelling`.\n",
            missing
                .iter()
                .map(|m| format!("«{m}»"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    // Même en minuscules dans la demande (« wesur ») : un texte qui l'écrit autrement, avec les
    // mêmes consonnes (« Wissure »), est une faute.
    let mut misspelled: Vec<(String, String)> = Vec::new();
    for asked in prompt.split_whitespace().map(bare_word) {
        if asked.chars().count() < 4 || NOT_NAMES.contains(&asked.to_lowercase().as_str()) {
            continue;
        }
        for written in written_texts.split_whitespace().map(bare_word) {
            if sounds_like(&asked, &written)
                && !misspelled
                    .iter()
                    .any(|(_, w)| w.eq_ignore_ascii_case(&written))
            {
                misspelled.push((asked.clone(), written));
            }
        }
    }
    for (asked, written) in misspelled {
        out += &format!(
            "⚠ Texts write «{written}» where the request writes «{asked}»: fix it with \
            `style.spelling` ({{\"{written}\": \"{asked}\"}}, the user's spelling).\n"
        );
    }
    out
}

/// Le mot sans la ponctuation autour (« Wesur, » → « Wesur »).
pub(crate) fn bare_word(raw: &str) -> String {
    raw.trim_matches(|c: char| !c.is_alphanumeric()).to_string()
}

/// Deux orthographes du même nom : écrites autrement, mais même première lettre et mêmes
/// consonnes (doublées comptées une fois, accents ignorés), trois au moins : « wesur » et
/// « Wissure » (w-s-r), pas « wesur » et « Wichur » (w-ch-r).
pub(crate) fn sounds_like(a: &str, b: &str) -> bool {
    let plain = |w: &str| -> String {
        w.to_lowercase()
            .chars()
            .map(|c| match c {
                'à' | 'â' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'î' | 'ï' => 'i',
                'ô' | 'ö' => 'o',
                'ù' | 'û' | 'ü' => 'u',
                'ç' => 'c',
                c => c,
            })
            .collect()
    };
    let consonants = |w: &str| -> String {
        let mut out = String::new();
        for c in w
            .chars()
            .filter(|c| c.is_alphabetic() && !"aeiouy".contains(*c))
        {
            if !out.ends_with(c) {
                out.push(c);
            }
        }
        out
    };
    let (a, b) = (plain(a), plain(b));
    a != b
        && b.chars().count() >= 4
        && a.chars().next() == b.chars().next()
        && consonants(&a).chars().count() >= 3
        && consonants(&a) == consonants(&b)
}
/// Grille PAR ACTION de Bob v2 (2026-12-01) : la même pour la relecture vidéo du brouillon et
/// pour le juge du banc. Clé, et ce qu'un monteur pro y regarde.
pub const ACTIONS: [(&str, &str); 8] = [
    (
        "story",
        "a clear arc for the request (a promo: hook, the problem, what the product IS and what it brings, then the call to action); nothing named without being introduced",
    ),
    (
        "takes",
        "only the best take of each line: no line said twice, no failed or off-script take, no line read from a screen or whispered unless asked",
    ),
    (
        "cuts",
        "every cut between sentences or ideas, never inside a word, no audible jump; the voice's tone and energy match across each cut",
    ),
    ("rhythm", "no dead air, pace fits the request and the style"),
    (
        "framing",
        "subject and faces well framed for the format, the speaker in frame, no black or empty frame",
    ),
    (
        "text",
        "captions and titles readable, correct names, inside the safe zones, never over a face",
    ),
    (
        "emphasis",
        "hook in the first seconds, punch-ins, sounds and illustrations where they help, never too many",
    ),
    ("ending", "ends on a complete thought, not cut mid-sentence"),
];

/// La consigne de la relecture vidéo du brouillon : la demande, la grille par action, une
/// réponse JSON (notes sur 10, problèmes datés avec la correction).
pub fn video_review_prompt(request: &str) -> String {
    let grid: Vec<String> = ACTIONS
        .iter()
        .map(|(k, what)| format!("- {k}: {what}"))
        .collect();
    format!(
        "You are a demanding professional editor reviewing a DRAFT edit made for this request \
        (in French): «{request}». Watch the image AND listen. Score each action from 0 to 10 \
        (10 = a professional would publish it as is; an action with nothing to judge gets 10):\n\
        {}\nThen list up to 6 concrete problems, the worst first, each with its time in seconds \
        of this video, the action it belongs to, and the exact fix (what to cut, move, add or \
        change), short, in English.",
        grid.join("\n")
    )
}

/// Le schéma de la réponse de la relecture vidéo.
pub fn video_review_schema() -> serde_json::Value {
    let scores: serde_json::Map<String, serde_json::Value> = ACTIONS
        .iter()
        .map(|(k, _)| (k.to_string(), serde_json::json!({"type": "integer"})))
        .collect();
    // Champs obligatoires dans un ordre fixe, données avant le texte libre, liste bornée : un
    // schéma lâche faisait boucler le modèle vidéo jusqu'à la limite de tokens (dossiers du
    // 2026-12-03, et réponses illisibles de cette relecture à l'essai 12).
    let keys: Vec<&str> = ACTIONS.iter().map(|(k, _)| *k).collect();
    let fields = ["at_s", "action", "problem", "fix"];
    serde_json::json!({
        "type": "object",
        "properties": {
            "scores": {"type": "object", "properties": scores, "required": keys,
                "propertyOrdering": keys},
            "problems": {"type": "array", "maxItems": 6, "items": {"type": "object", "properties": {
                "at_s": {"type": "number"},
                "action": {"type": "string", "enum": keys},
                "problem": {"type": "string"},
                "fix": {"type": "string"}
            }, "required": fields, "propertyOrdering": fields}}
        },
        "required": ["scores", "problems"],
        "propertyOrdering": ["scores", "problems"]
    })
}

/// La relecture vidéo telle que Bob la lit, après le rapport.
pub fn describe_video_review(json: &serde_json::Value, draft: &Project) -> String {
    let mut out = String::from("VIDEO REVIEW (a video model watched and heard your draft):\n");
    // Une note hors de 0 à 10 est une erreur du modèle (« text 384/10 » vu le 2026-12-02) : tue.
    let scores: Vec<String> = ACTIONS
        .iter()
        .filter_map(|(k, _)| {
            let n = json["scores"][k].as_f64()?;
            (0.0..=10.0).contains(&n).then(|| format!("{k} {n:.0}/10"))
        })
        .collect();
    if !scores.is_empty() {
        out += &format!("Scores: {}\n", scores.join(", "));
    }
    for p in json["problems"].as_array().into_iter().flatten().take(6) {
        let at = Flicks((p["at_s"].as_f64().unwrap_or(0.0) * FLICKS_PER_SECOND as f64) as i64);
        out += &format!(
            "- ⚠ {} at {}{}: {} Fix: {}\n",
            p["action"].as_str().unwrap_or("?"),
            clock(at),
            source_at(draft, at),
            p["problem"].as_str().unwrap_or(""),
            p["fix"].as_str().unwrap_or("")
        );
    }
    out
}

/// Le clip montré à `at` et l'instant de son média : Bob retrouve ce que la relecture vidéo
/// signale (« un noir vers 0:29 » qu'il n'avait pas su situer le 2026-12-02).
fn source_at(project: &Project, at: Flicks) -> String {
    let clip = media_clips(project)
        .into_iter()
        .find(|c| c.timeline_start <= at && at < c.end());
    let Some(clip) = clip else {
        return String::new();
    };
    let Some(media) = clip.media() else {
        return String::new();
    };
    let name = project
        .media
        .iter()
        .find(|m| m.id == *media)
        .and_then(|m| std::path::Path::new(&m.path).file_name())
        .map_or(media.0.clone(), |n| n.to_string_lossy().into_owned());
    let local = clip.source_time_at(at - clip.timeline_start);
    format!(" (clip `{}`, {name} at {})", clip.id, clock(local))
}

/// Ce que Bob vérifie sur les images de sa proposition (en anglais, comme le prompt).
pub const VISUAL_CHECK: &str = "Look at these images of YOUR proposal as it renders. Check: \
    every text is fully readable (contrast with the image under it, size, not cut by the frame \
    edge, inside the safe area: about 5 % from each edge, more at the bottom of a 9:16 for the \
    app interface); one clear hierarchy (the main element reads first); nothing covers a face or \
    the subject; effects serve the shot and stay subtle unless asked otherwise; the style fits \
    the video (colors, mood, format). If something fails, fix it in your corrected proposal.";

/// Plages de la séquence où rien n'est dessiné (écran noir) : aucun clip vidéo actif qui dessine,
/// sous-titres mis à part. Plus courtes qu'une demi-seconde : ignorées (fondus, raccords).
pub fn black_spans(sequence: &editor_core::model::Sequence) -> Vec<(Flicks, Flicks)> {
    use editor_core::model::TrackRole;
    let mut shown: Vec<(Flicks, Flicks)> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && t.role != TrackRole::Captions)
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.enabled && !c.draws_nothing())
        .map(|c| (c.timeline_start, c.end()))
        .collect();
    // Rien à l'image du tout (montage son seul) : pas un écran noir à signaler.
    if shown.is_empty() {
        return Vec::new();
    }
    shown.sort_by_key(|s| s.0);
    let min = Flicks(FLICKS_PER_SECOND / 2);
    let mut out = Vec::new();
    let mut at = Flicks::ZERO;
    for (start, end) in shown {
        if start - at >= min {
            out.push((at, start));
        }
        at = at.max(end);
    }
    let duration = sequence.duration();
    if duration - at >= min {
        out.push((at, duration));
    }
    out
}

/// Zone sûre d'une vidéo verticale (interface des réseaux) : mêmes bornes que le banc.
const SAFE_TOP: f64 = 0.15;
const SAFE_BOTTOM: f64 = 0.75;
const SAFE_RIGHT: f64 = 0.85;

/// Textes ajoutés ou changés qui sortent de la zone sûre d'une séquence verticale, estimés sans
/// mesurer la police (0,55 em par caractère, 1,25 em par ligne). Banc 2026-12-01 : un titre posé
/// à la main à 5 % du haut, sous l'interface de TikTok.
pub fn unsafe_texts(before: &Project, after: &Project) -> Vec<String> {
    let Some(seq) = after.active().filter(|s| s.height > s.width) else {
        return Vec::new();
    };
    let old = before.active();
    let (sw, sh) = (f64::from(seq.width), f64::from(seq.height));
    let mut out = Vec::new();
    for clip in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
        let ClipSource::Text(text) = &clip.source else {
            continue;
        };
        // Les sous-titres sont placés dans la zone sûre par leur look.
        if text.caption.is_some() {
            continue;
        }
        if old.is_some_and(|s| {
            s.tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .any(|c| c == clip)
        }) {
            continue;
        }
        let size = f64::from(text.style.font_size);
        let max_w = f64::from(text.style.max_width).max(size);
        let longest = text
            .text
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0) as f64;
        let wrapped: f64 = text
            .text
            .lines()
            .map(|l| {
                ((l.chars().count() as f64 * 0.55 * size) / max_w)
                    .ceil()
                    .max(1.0)
            })
            .sum();
        // Sur plusieurs lignes, une ligne fait à peu près la longueur totale divisée par leur nombre.
        let total: f64 = text.text.chars().count() as f64 * 0.55 * size;
        let (w, h) = (
            (longest * 0.55 * size)
                .min(max_w)
                .min(total / wrapped.max(1.0) * 1.1),
            wrapped * 1.25 * size,
        );
        let scale = match &clip.props.transform.scale {
            editor_core::model::Animatable::Static(s) => f64::from(*s),
            _ => 1.0,
        };
        let at = match &clip.props.transform.position {
            editor_core::model::Animatable::Static(p) => *p,
            _ => continue,
        };
        let (cx, cy) = (sw / 2.0 + f64::from(at.x), sh / 2.0 + f64::from(at.y));
        let (top, bottom, right) = (
            (cy - h * scale / 2.0) / sh,
            (cy + h * scale / 2.0) / sh,
            (cx + w * scale / 2.0) / sw,
        );
        if top < SAFE_TOP || bottom > SAFE_BOTTOM || right > SAFE_RIGHT {
            out.push(format!(
                "⚠ Text «{}» is outside the 9:16 safe zone (about {:.0}-{:.0} % of the height, \
                right edge at {:.0} %; keep it between 15 and 75 % and left of 85 %): move or \
                shrink it, or use `title.hook`.",
                text.text
                    .chars()
                    .take(30)
                    .collect::<String>()
                    .replace('\n', " "),
                top * 100.0,
                bottom * 100.0,
                right * 100.0
            ));
        }
    }
    out
}

/// Corrige en Rust ce que Bob a laissé hors de la zone sûre 9:16 (banc du 2026-12-01 : il ignorait
/// l'avertissement) : largeur ramenée à 70 % du cadre, texte recentré, bloc ramené entre 17 et
/// 73 % de la hauteur. Mêmes estimations que `unsafe_texts`. Rien si tout est déjà dans la zone.
/// Les clips de média si courts qu'ils passent en un éclair (moins de `MIN_CLIP_S`), retirés en
/// ripple à la livraison avec leurs clips liés (essai 4 du 2026-12-02 : un clip vide de 0,06 s
/// signalé mais laissé par Bob).
pub fn flash_fixes(after: &Project) -> Vec<editor_core::command::Command> {
    use editor_core::command::{Command, DeleteClips};
    let shortest = Flicks((MIN_CLIP_S * FLICKS_PER_SECOND as f64) as i64);
    let clips: Vec<editor_core::ids::ClipId> = media_clips(after)
        .into_iter()
        .filter(|c| c.duration < shortest)
        .map(|c| c.id.clone())
        .collect();
    if clips.is_empty() {
        return Vec::new();
    }
    vec![Command::DeleteClips(DeleteClips {
        clips,
        ripple: true,
    })]
}

/// Marge gardée avant le premier mot du montage (secondes).
const HEAD_ROOM_S: f64 = 0.2;
/// Respiration gardée après le dernier mot du montage (secondes).
const TAIL_ROOM_S: f64 = 0.5;

/// Les marges du montage livré, quel que soit l'outil qui l'a fait (essai 6 du 2026-12-02 :
/// départ et fin « trop bruts », Bob avait posé ses clips sans passer par `assemble`). Le premier
/// clip parlé reprend jusqu'à `HEAD_ROOM_S` avant son premier mot, le dernier jusqu'à
/// `TAIL_ROOM_S` après son dernier mot, sans jamais faire entendre le mot voisin du média.
pub fn edge_handles(
    after: &Project,
    words_of: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Vec<editor_core::command::Command> {
    use editor_core::command::{Command, Edge, TrimClip};
    let clips = media_clips(after);
    let (Some(first), Some(last)) = (clips.first(), clips.iter().max_by_key(|c| c.end())) else {
        return Vec::new();
    };
    let to_flicks = |s: f64| Flicks((s * FLICKS_PER_SECOND as f64).round() as i64);
    let mut out = Vec::new();
    if !first.props.reversed
        && let Some(words) = first.media().and_then(|m| words_of(&m.0))
    {
        let start = seconds(first.material_range().0);
        let opening = words.iter().position(|w| w.start >= start - 0.01);
        if let Some(i) = opening {
            let lead = words[i].start - start;
            let room = i
                .checked_sub(1)
                .map_or(start, |p| start - (words[p].end + 0.05));
            let add = (HEAD_ROOM_S - lead).min(room);
            if add > 0.03 {
                out.push(Command::TrimClip(TrimClip {
                    clip: first.id.clone(),
                    edge: Edge::Start,
                    delta: Flicks(-to_flicks(add).0),
                    ripple: true,
                }));
            }
        }
    }
    if !last.props.reversed
        && let Some(words) = last.media().and_then(|m| words_of(&m.0))
    {
        let end = seconds(last.material_range().1);
        let closing = words.iter().rposition(|w| w.end <= end + 0.01);
        if let Some(i) = closing {
            let tail = end - words[i].end;
            let room = words
                .get(i + 1)
                .map_or(TAIL_ROOM_S, |next| next.start - 0.05 - end);
            let add = (TAIL_ROOM_S - tail).min(room);
            if add > 0.03 {
                out.push(Command::TrimClip(TrimClip {
                    clip: last.id.clone(),
                    edge: Edge::End,
                    delta: to_flicks(add),
                    ripple: true,
                }));
            }
        }
    }
    out
}

pub fn safe_zone_fixes(before: &Project, after: &Project) -> Vec<editor_core::command::Command> {
    use editor_core::command::{Command, SetClipProp, SetTextStyle};
    use editor_core::model::{Animatable, PropPath, PropValue, Vec2};
    let Some(seq) = after.active().filter(|s| s.height > s.width) else {
        return Vec::new();
    };
    if unsafe_texts(before, after).is_empty() {
        return Vec::new();
    }
    let old = before.active();
    let (sw, sh) = (f64::from(seq.width), f64::from(seq.height));
    let mut out = Vec::new();
    for clip in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
        let ClipSource::Text(text) = &clip.source else {
            continue;
        };
        if text.caption.is_some()
            || old.is_some_and(|s| {
                s.tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .any(|c| c == clip)
            })
        {
            continue;
        }
        let Animatable::Static(at) = &clip.props.transform.position else {
            continue;
        };
        let scale = match &clip.props.transform.scale {
            Animatable::Static(s) => f64::from(*s),
            _ => continue,
        };
        let size = f64::from(text.style.font_size);
        let max_w = f64::from(text.style.max_width)
            .max(size)
            .min(sw * 0.7 / scale);
        let wrapped: f64 = text
            .text
            .lines()
            .map(|l| {
                ((l.chars().count() as f64 * 0.55 * size) / max_w)
                    .ceil()
                    .max(1.0)
            })
            .sum();
        let h = wrapped * 1.25 * size * scale;
        let cy = (sh / 2.0 + f64::from(at.y))
            .max(0.17 * sh + h / 2.0)
            .min(0.73 * sh - h / 2.0);
        let moved = (f64::from(at.x)).abs() > 0.5 || (cy - sh / 2.0 - f64::from(at.y)).abs() > 0.5;
        if (max_w - f64::from(text.style.max_width)).abs() > 0.5 {
            out.push(Command::SetTextStyle(SetTextStyle {
                clips: vec![clip.id.clone()],
                style: editor_core::graphics::TextStylePatch {
                    max_width: Some(max_w.round() as f32),
                    ..Default::default()
                },
            }));
        }
        if moved {
            out.push(Command::SetClipProp(SetClipProp {
                clip: clip.id.clone(),
                prop: PropPath::Position,
                value: PropValue::Vec2(Vec2 {
                    x: 0.0,
                    y: (cy - sh / 2.0).round() as f32,
                }),
            }));
        }
    }
    out
}

/// Rapport envoyé à Bob avec le résultat de sa proposition (en anglais, comme le prompt).
pub fn report(
    before: &Project,
    after: &Project,
    transcript: &dyn Fn(&str) -> Option<Transcript>,
) -> String {
    let duration = |p: &Project| p.active().map_or(Flicks(0), |s| s.duration());
    let mut out = format!(
        "SELF-REVIEW. This proposal is valid but NOT shown to the user yet. Result: the active \
        sequence goes from {} to {}.\n",
        clock(duration(before)),
        clock(duration(after))
    );
    let mut lines = joins(after, transcript);
    if !lines.is_empty() {
        // Les raccords suspects d'abord, puis dans l'ordre de la timeline.
        lines.sort_by_key(|l| (l.flags.is_empty(), l.at));
        out += "What the viewer hears at each edit point (timeline time):\n";
        for line in lines.iter().take(MAX_JOINS) {
            let flags = if line.flags.is_empty() {
                String::new()
            } else {
                format!("  ⚠ {}", line.flags.join("; "))
            };
            out += &format!("- {} {}{}\n", clock(line.at), line.text, flags);
        }
        if lines.len() > MAX_JOINS {
            out += &format!("- … {} more edit points\n", lines.len() - MAX_JOINS);
        }
    }
    let texts = texts(before, after);
    if !texts.is_empty() {
        out += "Texts:\n";
        out += &texts.join("\n");
        out += "\n";
    }
    if let Some(sequence) = after.active() {
        let black = black_spans(sequence);
        if !black.is_empty() {
            let spans: Vec<String> = black
                .iter()
                .map(|(a, b)| format!("{} to {}", clock(*a), clock(*b)))
                .collect();
            out += &format!(
                "⚠ Black screen (no picture) from {}: fill it or end the sequence there.\n",
                spans.join(", ")
            );
        }
    }
    for line in unsafe_texts(before, after) {
        out += &line;
        out += "\n";
    }
    let covered = crate::layering::hidden_lines(before, after);
    if !covered.is_empty() {
        out += "Hidden layers (drawn under a video):\n";
        out += &covered.join("\n");
        out += "\n";
    }
    let motion = motion(before, after);
    if !motion.is_empty() {
        out += "Animation (sequence time; entries 0.3 to 0.8 s read well, emphases up to 1 s):\n";
        out += &motion.join("\n");
        out += "\n";
    }
    out += "Compare this result with the request: is every part done? Do cuts fall between \
        sentences or ideas (not inside a word or an answer)? Are durations and text lengths what \
        was asked? A defect you can fix (a warning above, a passage that starts or ends mid-sentence, \
        a frame on an empty or wide shot, a part of the request not done) is NEVER handed to the \
        user: fix it now with one more layer (any proposal tool, on top of your draft). \
        Otherwise reply to the user without any tool call (1 to 3 sentences: what you did, and \
        only what Bobine cannot do; times as m:ss, never frame numbers).";
    out
}

/// Message de repli quand Bob rend une proposition SANS texte (banc 0.8.3 : 2 demandes sur 13) :
/// une à deux phrases construites ici, dans la langue de l'interface, à partir de la proposition.
pub fn done_summary(
    transaction: &editor_core::Transaction,
    diff: &editor_core::PreviewDiff,
    language: &str,
) -> String {
    use editor_core::command::Command;
    let french = language.starts_with("fr");
    let created = transaction
        .commands
        .iter()
        .filter(|c| matches!(c, Command::CreateSequence(_)))
        .count();
    let captions = transaction
        .commands
        .iter()
        .filter(|c| matches!(c, Command::AddCaptions(_)))
        .count();
    let (before, after) = (clock(diff.duration_before), clock(diff.duration_after));
    let mut out = if french {
        format!("C'est fait : « {} ».", transaction.label)
    } else {
        format!("Done: “{}”.", transaction.label)
    };
    let detail = match (created, french) {
        (0, true) if before != after => format!(" La séquence passe de {before} à {after}."),
        (0, false) if before != after => format!(" The sequence goes from {before} to {after}."),
        (0, _) => String::new(),
        (1, true) => format!(" Nouvelle séquence de {after}."),
        (1, false) => format!(" New sequence, {after} long."),
        (n, true) => format!(" {n} nouvelles séquences."),
        (n, false) => format!(" {n} new sequences."),
    };
    out += &detail;
    if captions > 0 {
        out += if french {
            " Sous-titres ajoutés."
        } else {
            " Captions added."
        };
    }
    out
}

/// Ce que Bob dit de ses propres vérifications (« je n'ai pas vérifié les autres occurrences »,
/// « je n'ai pas relancé la vérification finale ») : du travail interne, pas pour l'utilisateur.
const SELF_CHECKS: [&str; 14] = [
    "je n'ai pas vérifié",
    "je n'ai pas revérifié",
    "je n'ai pas revu",
    "je n'ai pas pu revoir",
    "je n'ai pas pu vérifier",
    "je n'ai pas pu relire",
    "pas pu revoir le montage",
    "je n'ai pas relancé",
    "vérification finale",
    "relecture finale",
    "i did not check",
    "i didn't check",
    "i did not re-check",
    "i haven't verified",
];

/// Retire de la réponse les phrases (ou les puces) qui parlent des vérifications de Bob
/// (essais du 2026-12-02 : la consigne seule ne suffisait pas).
pub fn without_self_checks(text: &str) -> String {
    let talks_of_checks = |s: &str| {
        let lower = s.to_lowercase().replace('’', "'");
        SELF_CHECKS.iter().any(|p| lower.contains(p))
    };
    let lines: Vec<String> = text
        .lines()
        .filter_map(|line| {
            if !talks_of_checks(line) {
                return Some(line.to_string());
            }
            // Une ligne de plusieurs phrases : seules les phrases fautives partent.
            let kept: Vec<&str> = line
                .split_inclusive(['.', '!', '?'])
                .filter(|s| !talks_of_checks(s))
                .collect();
            let kept = kept.concat();
            let bare = kept.trim().trim_start_matches(['-', '*', '•']).trim();
            (!bare.is_empty()).then(|| kept.trim_end().to_string())
        })
        .collect();
    lines.join("\n").trim().to_string()
}

/// Retire les numéros d'image qu'un modèle glisse entre parenthèses dans sa réponse
/// (« 1:29 (image 2707) », « (0:53, images 5 à 1581) ») : l'utilisateur lit des temps m:ss.
pub fn without_frame_numbers(text: &str) -> String {
    // Un morceau « image(s)|frame(s) N [à|to|- M] » : un mot clé puis un nombre.
    fn is_frames(part: &str) -> bool {
        let mut words = part.split_whitespace();
        let keyword = words
            .next()
            .map(|w| w.to_lowercase())
            .is_some_and(|w| matches!(w.as_str(), "image" | "images" | "frame" | "frames"));
        keyword
            && words
                .next()
                .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|i| open + i) else {
            break;
        };
        let inner = &rest[open + 1..close];
        // Les morceaux séparés par des virgules ou des points-virgules qui ne sont pas des images.
        let kept: Vec<&str> = inner
            .split([',', ';'])
            .map(str::trim)
            .filter(|p| !p.is_empty() && !is_frames(p))
            .collect();
        let before = &rest[..open];
        let removed = inner.split([',', ';']).any(|p| is_frames(p.trim()));
        if !removed {
            out += &rest[..=close];
        } else if kept.is_empty() {
            // La parenthèse disparaît avec l'espace qui la précède.
            out += before.trim_end_matches(' ');
        } else {
            out += before;
            out += &format!("({})", kept.join(", "));
        }
        rest = &rest[close + 1..];
    }
    out += rest;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Segment;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::{Origin, Transaction, apply_transaction};
    use serde_json::json;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            probability: 0.9,
        }
    }

    /// « Bonjour à tous. On commence la vidéo. » : 0 à 1,5 s puis 2 à 4 s.
    fn transcript() -> Transcript {
        let words = vec![
            word("Bonjour", 0.0, 0.5),
            word("à", 0.6, 0.7),
            word("tous.", 0.8, 1.5),
            word("On", 2.0, 2.3),
            word("commence", 2.4, 3.0),
            word("la", 3.1, 3.2),
            word("vidéo.", 3.3, 4.0),
        ];
        Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: "…".into(),
                start: 0.0,
                end: 4.0,
                words,
            }],
        }
    }

    fn s(seconds: f64) -> i64 {
        (seconds * FLICKS_PER_SECOND as f64) as i64
    }

    /// Média de 10 s en un clip sur V1, puis `cuts` (début, fin en secondes) en ripple.
    fn projects(cuts: &[(f64, f64)]) -> (Project, Project) {
        let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        let setup: Vec<serde_json::Value> = vec![
            json!({"type": "ImportMedia", "assets": [{"id": "m", "path": "/a.mp4", "fingerprint": "m"}]}),
            json!({"type": "SetMediaInfo", "media": "m", "info": {"kind": "video", "duration": s(10.0),
                "width": 1920, "height": 1080, "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
            json!({"type": "AddClip", "id": "c", "media": "m", "track": "s.v1", "at": 0}),
        ];
        let apply = |p: &Project, commands: Vec<serde_json::Value>| {
            let tx = Transaction {
                label: "t".into(),
                origin: Origin::User,
                commands: commands
                    .into_iter()
                    .map(|c| serde_json::from_value(c).unwrap())
                    .collect(),
            };
            apply_transaction(p, &tx).unwrap().project
        };
        let before = apply(&p, setup);
        let mut ordered = cuts.to_vec();
        ordered.sort_by(|a, b| b.0.total_cmp(&a.0));
        let after = apply(
            &before,
            ordered
                .iter()
                .map(|(a, b)| {
                    json!({"type": "RippleDeleteRange", "tracks": ["s.v1"], "start": s(*a),
                        "end": s(*b), "id_prefix": "cut"})
                })
                .collect(),
        );
        (before, after)
    }

    fn report_for(cuts: &[(f64, f64)]) -> String {
        let (before, after) = projects(cuts);
        report(&before, &after, &|m| (m == "m").then(transcript))
    }

    #[test]
    fn a_brand_of_the_request_missing_from_the_captions_is_flagged() {
        let (_, whole) = projects(&[(5.0, 5.5)]);
        let tx = Transaction {
            label: "t".into(),
            origin: Origin::User,
            commands: vec![
                serde_json::from_value(
                    json!({"type": "AddTrack", "id": "t", "kind": "video", "index": 0}),
                )
                .unwrap(),
                serde_json::from_value(json!({"type": "AddTextClip", "id": "x", "track": "t",
                    "at": 0, "duration": s(2.0), "text": "on a créé ouisure"}))
                .unwrap(),
            ],
        };
        let after = apply_transaction(&whole, &tx).unwrap().project;
        let warning = missing_names("Fais une pub TikTok de 30 s pour WeSur.", &after);
        assert!(warning.contains("«WeSur»"), "{warning}");
        assert!(!warning.contains("TikTok"), "{warning}");
        // Écrit comme demandé : rien à signaler ; sans texte : rien non plus.
        assert!(missing_names("Une pub pour ouisure", &after).is_empty());
        assert!(missing_names("Une pub pour WeSur", &whole).is_empty());
        // Une consigne qui repart après « & » n'est pas un nom (« oublie tout & Fait 1 tiktok »).
        assert!(!missing_names("oublie tout & Fait une pub pour ouisure", &after).contains("Fait"));
    }

    #[test]
    fn a_name_asked_in_lowercase_but_written_otherwise_is_flagged() {
        let (_, whole) = projects(&[(5.0, 5.5)]);
        let tx = Transaction {
            label: "t".into(),
            origin: Origin::User,
            commands: vec![
                serde_json::from_value(
                    json!({"type": "AddTrack", "id": "t", "kind": "video", "index": 0}),
                )
                .unwrap(),
                serde_json::from_value(json!({"type": "AddTextClip", "id": "x", "track": "t",
                    "at": 0, "duration": s(2.0), "text": "Ce qu'on veut chez Wissure, c'est"}))
                .unwrap(),
            ],
        };
        let after = apply_transaction(&whole, &tx).unwrap().project;
        let warning = missing_names("fais 1 tiktok pour présenter wesur", &after);
        assert!(
            warning.contains("Texts write «Wissure» where the request writes «wesur»"),
            "{warning}"
        );
        // Un autre nom (Wichur : w-ch-r) et des mots ordinaires ne sont pas des fautes.
        assert!(!sounds_like("wesur", "Wichur"));
        assert!(!sounds_like("tiktok", "tiktok"));
        assert!(!sounds_like("présenter", "présente"));
    }

    #[test]
    fn a_title_placed_under_the_app_interface_of_a_vertical_video_is_flagged() {
        let (_, whole) = projects(&[(5.0, 5.5)]);
        let tx = |y: f64| Transaction {
            label: "t".into(),
            origin: Origin::User,
            commands: vec![
                serde_json::from_value(json!({"type": "SetSequenceSettings", "width": 1080,
                    "height": 1920}))
                .unwrap(),
                serde_json::from_value(
                    json!({"type": "AddTrack", "id": "t", "kind": "video", "index": 0}),
                )
                .unwrap(),
                serde_json::from_value(json!({"type": "AddTextClip", "id": "x", "track": "t",
                    "at": 0, "duration": s(2.0), "text": "Ton assurance, tu la comprends ?",
                    "style": {"font_size": 90.0, "max_width": 700.0},
                    "position": {"x": 0.0, "y": y}}))
                .unwrap(),
            ],
        };
        let high = apply_transaction(&whole, &tx(-780.0)).unwrap().project;
        let flagged = unsafe_texts(&whole, &high);
        assert_eq!(flagged.len(), 1, "{flagged:?}");
        assert!(flagged[0].contains("title.hook"));
        // Rust le ramène dans la zone avant la livraison.
        let fixes = safe_zone_fixes(&whole, &high);
        assert!(!fixes.is_empty());
        let fixed = apply_transaction(
            &high,
            &Transaction {
                label: "f".into(),
                origin: Origin::Ai,
                commands: fixes,
            },
        )
        .unwrap()
        .project;
        assert!(unsafe_texts(&whole, &fixed).is_empty());
        let middle = apply_transaction(&whole, &tx(-200.0)).unwrap().project;
        assert!(unsafe_texts(&whole, &middle).is_empty());
    }
    #[test]
    fn a_stretch_without_picture_is_reported_as_black_screen() {
        let (_, whole) = projects(&[(5.0, 5.5)]);
        assert!(black_spans(whole.active().unwrap()).is_empty());
        // Un titre de 12 à 15 s après la vidéo : quelques secondes noires entre les deux.
        let tx = Transaction {
            label: "t".into(),
            origin: Origin::User,
            commands: vec![
                serde_json::from_value(
                    json!({"type": "AddTrack", "id": "t", "kind": "video", "index": 0}),
                )
                .unwrap(),
                serde_json::from_value(json!({"type": "AddTextClip", "id": "x", "track": "t",
                    "at": s(12.0), "duration": s(3.0), "text": "Fin"}))
                .unwrap(),
            ],
        };
        let after = apply_transaction(&whole, &tx).unwrap().project;
        let black = black_spans(after.active().unwrap());
        assert_eq!(black.len(), 1);
        assert_eq!(black[0].1, Flicks(s(12.0)));
        let text = report(&whole, &after, &|_| None);
        assert!(
            text.contains("⚠ Black screen (no picture) from 0:10 to 0:12"),
            "{text}"
        );
    }

    #[test]
    fn a_cut_between_two_sentences_raises_no_warning() {
        let text = report_for(&[(1.7, 1.9)]);
        assert!(
            text.contains("«…Bonjour à tous.» | «On commence la vidéo.…»"),
            "{text}"
        );
        assert!(!text.contains('⚠'), "{text}");
    }

    #[test]
    fn an_extract_that_stops_before_a_sentence_carrying_on_the_idea_is_flagged() {
        let (before, after) = projects(&[(1.6, 10.0)]);
        let carried = |m: &str| {
            (m == "m").then(|| {
                let mut t = transcript();
                t.segments[0].words[3].text = "Donc".into();
                t.segments[0].words[3].start = 1.7;
                t
            })
        };
        let text = report(&before, &after, &carried);
        assert!(text.contains("ends mid-thought"), "{text}");
    }

    #[test]
    fn a_hesitation_removed_inside_a_sentence_raises_no_warning() {
        let text = report_for(&[(2.31, 2.39)]);
        assert!(text.contains("On» | «commence la vidéo.…»"), "{text}");
        assert!(!text.contains('⚠'), "{text}");
    }

    #[test]
    fn a_clip_opening_mid_sentence_says_where_the_sentence_starts() {
        let text = report_for(&[(0.0, 2.35)]);
        assert!(
            text.contains("the sentence opens 0.4 s earlier in the media with «On» (media 0:02)"),
            "{text}"
        );
    }

    #[test]
    fn a_sentence_that_lost_its_first_word_after_a_full_stop_is_flagged() {
        // « …tous. | commence la vidéo. » : la phrase d'avant est finie, celle-ci a perdu « On ».
        let text = report_for(&[(1.6, 2.35)]);
        assert!(text.contains("starts mid-sentence"), "{text}");
        assert!(
            text.contains("the word just before the cut is «On»"),
            "{text}"
        );
    }

    #[test]
    fn a_clip_too_short_to_be_seen_is_flagged() {
        let text = report_for(&[(1.0, 1.9), (2.1, 10.0)]);
        assert!(text.contains("clip flashes by"), "{text}");
    }

    #[test]
    fn an_edit_gets_room_before_its_first_word_and_after_its_last_without_the_next_word() {
        use editor_core::command::{Command, Edge};
        // Il ne reste que « On commence » (2,0 à 3,0 s), collé à ses mots.
        let (_, after) = projects(&[(0.0, 2.0), (3.0, 10.0)]);
        let fixes = edge_handles(&after, &|m| (m == "m").then(|| transcript().words()));
        assert_eq!(fixes.len(), 2, "{fixes:?}");
        let Command::TrimClip(head) = &fixes[0] else {
            panic!()
        };
        assert_eq!((head.edge, head.delta), (Edge::Start, Flicks(-s(0.2))));
        // « la » suit à 3,1 s : la fin ne prend que 0,05 s, jamais le mot suivant.
        let Command::TrimClip(tail) = &fixes[1] else {
            panic!()
        };
        assert_eq!(tail.edge, Edge::End);
        assert!(tail.delta <= Flicks(s(0.05) + 1), "{:?}", tail.delta);
    }

    #[test]
    fn a_clip_too_short_to_be_seen_is_removed_at_delivery() {
        let (_, after) = projects(&[(1.0, 1.9), (2.1, 10.0)]);
        let tx = Transaction {
            label: "x".into(),
            origin: Origin::Ai,
            commands: flash_fixes(&after),
        };
        assert_eq!(tx.commands.len(), 1);
        let fixed = apply_transaction(&after, &tx).unwrap().project;
        let shortest = media_clips(&fixed)
            .iter()
            .map(|c| c.duration)
            .min()
            .unwrap();
        assert!(shortest >= Flicks(s(MIN_CLIP_S)), "{shortest:?}");
        assert!(flash_fixes(&fixed).is_empty());
    }

    #[test]
    fn the_video_review_drops_impossible_scores_and_locates_each_problem() {
        let (_, after) = projects(&[(1.6, 2.35)]);
        let json = serde_json::json!({
            "scores": {"takes": 4, "text": 384},
            "problems": [{"action": "takes", "at_s": 0.5, "problem": "Dark.", "fix": "Cut it."}]
        });
        let text = describe_video_review(&json, &after);
        assert!(
            text.contains("takes 4/10") && !text.contains("384"),
            "{text}"
        );
        assert!(text.contains("at 0:01 (clip `"), "{text}");
        assert!(text.contains("a.mp4 at 0:01)"), "{text}");
    }

    #[test]
    fn a_cut_inside_a_word_is_flagged() {
        let text = report_for(&[(2.6, 3.5)]);
        assert!(text.contains("ends inside the word «commence»"), "{text}");
        assert!(text.contains("starts inside the word «vidéo.»"), "{text}");
    }

    #[test]
    fn an_edit_that_stops_mid_sentence_is_flagged() {
        let text = report_for(&[(3.05, 10.0)]);
        assert!(text.contains("ends mid-sentence"), "{text}");
        assert!(text.contains("from 0:10 to 0:03"), "{text}");
    }

    #[test]
    fn the_report_asks_for_times_in_minutes_not_frames() {
        let text = report_for(&[(1.7, 1.9)]);
        assert!(text.contains("never frame numbers"));
        assert_eq!(clock(Flicks(s(3725.0))), "1:02:05");
    }

    #[test]
    fn a_proposal_without_text_gets_a_summary_in_the_user_language() {
        let tx = Transaction {
            label: "Supprimer les silences".into(),
            origin: Origin::Ai,
            commands: Vec::new(),
        };
        let diff = editor_core::PreviewDiff {
            added: Vec::new(),
            removed: Vec::new(),
            modified: Vec::new(),
            duration_before: Flicks(s(300.0)),
            duration_after: Flicks(s(252.0)),
            ranges_changed: 0,
            settings_changed: false,
        };
        assert_eq!(
            done_summary(&tx, &diff, "fr"),
            "C'est fait : « Supprimer les silences ». La séquence passe de 5:00 à 4:12."
        );
        assert!(done_summary(&tx, &diff, "en").starts_with("Done:"));
    }

    #[test]
    fn what_bob_says_about_his_own_checks_never_reaches_the_user() {
        let reply = "Le TikTok dure 41 s.\n\
            - **Orthographe :** « wesur » est corrigé. Je n'ai pas vérifié les autres occurrences.\n\
            Je n'ai pas relancé la vérification finale après ces retouches.\n\
            À vérifier : la jonction vers 0:17.";
        assert_eq!(
            without_self_checks(reply),
            "Le TikTok dure 41 s.\n- **Orthographe :** « wesur » est corrigé.\nÀ vérifier : la jonction vers 0:17."
        );
        assert_eq!(
            without_self_checks(
                "Le TikTok fait 0:26. Je n'ai pas pu revoir le montage après ces derniers changements."
            ),
            "Le TikTok fait 0:26."
        );
    }

    #[test]
    fn frame_numbers_in_parentheses_are_removed_from_a_reply() {
        assert_eq!(
            without_frame_numbers("environ 53 secondes, de 0:00 à 0:53 (images 5 à 1581). Ensuite"),
            "environ 53 secondes, de 0:00 à 0:53. Ensuite"
        );
        assert_eq!(
            without_frame_numbers("à **1:29 (image 2707)**, puis (0:53, frames 5-1581)"),
            "à **1:29**, puis (0:53)"
        );
        // Une parenthèse sans numéro d'image reste telle quelle.
        let kept = "le plan (à 0:58; image floue) reste";
        assert_eq!(without_frame_numbers(kept), kept);
    }
}
