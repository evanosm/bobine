# editor-ai

**Rôle** : transcription locale (`whisper-rs`, whisper.cpp), VAD Silero (exécutée par whisper.cpp), détection des silences et hésitations, agent LLM (M6 ; via le proxy de crédits de l'app depuis le 2026-11-20, plus de BYOK), dictée à l'agent (V2). Brief : [knowledge/06-ia.md](../../knowledge/06-ia.md).

**Entrées** : de l'audio décodé (16 kHz mono, fourni par l'app), le transcript en cache, une séquence ; pour l'agent, une demande en langage naturel, le projet (via le trait `AgentHost`) et un `Transport` HTTP (simulé dans les tests).
**Sorties** : des transcripts et analyses pour le cache, des **`Transaction`** proposées (jamais appliquées ici).

**Ne doit pas** :
- lire des fichiers média, produire des pixels ou du son ;
- appliquer une transaction sans validation explicite de l'utilisateur ;
- donner aux outils du LLM un accès aux fichiers, au réseau ou au système ;
- stocker une clé API ailleurs que dans le trousseau système (`keyring`, côté app) ;
- donner à l'agent un droit de plus pour une puce de contexte : une référence est décrite par les requêtes en lecture seule existantes ;
- ouvrir un micro ou envoyer de l'audio sur le réseau (la dictée reçoit des échantillons de l'app).

## Modules

| Fichier | Contenu |
| --- | --- |
| `transcript.rs` | Transcription whisper.cpp, horodatage au mot, langue détectée |
| `vad.rs` | Parole détectée par Silero (modèle ggml, whisper.cpp) |
| `silences.rs` | Passages à couper (silences, hésitations, répétitions), transaction Ripple ou Désactiver, repli RMS — fonctions pures, testées |
| `models.rs` | Catalogue des modèles (tailles, URL), téléchargement `.part` puis renommage |
| `llm.rs` | Requêtes et réponses Anthropic (Messages API, `fallbacks: "default"`, `output_config.effort` : `medium` pour Bob, `low` pour `bobine-light`, jamais `thinking`), OpenAI et compatibles (Ollama, LM Studio) ; trait `Transport` ; estimation du coût en euros |
| `queries.rs` | Requêtes en lecture seule, JSON compact et temps en images de la séquence (`*_f`) : résumé de séquence sans valeurs par défaut (compositions, plages des médias), clips d'un intervalle, recherche, transcript par phrases placé sur la timeline (mots sur demande), **recherche d'une phrase dans tous les transcripts** (V1, dérush) — fonctions pures, testées |
| `context.rs` | `ContextRef` (V2) : élément pointé par l'utilisateur (clip, piste, keyframe, marqueur, plage, calque du viewer, propriété, média, transition (V4)), décrit par les requêtes ; cibles du curseur pendant une lecture (`query_targets`) |
| `dictation.rs` | Dictée (V2) : modèle whisper chargé au début de l'écoute, transcription d'une phrase avec une fenêtre d'encodeur réduite à sa durée (`audio_ctx`), 16 kHz mono, vumètre |
| `agent.rs` | Conversation suivie (`history`, `pending`), puces (`references`), étapes en streaming (`AgentProgress`) ; outils du LLM (requêtes, `cut_list`, `describe_commands`, `propose_transaction` avec le catalogue des commandes), prompt système stable d'une demande à l'autre (préfixe des ids dans l'état de l'éditeur), boucle avec validation en dry-run et 3 tentatives au plus |
| `commands.rs` | Les commandes à la demande : catalogue d'une ligne par commande, `describe_commands` (schéma exact des commandes nommées, ou complet avec `all`), décodage une par une (erreur avec le schéma de la commande fautive, `"125f"` converti en flicks) |
| `cut_list.rs` | `cut_list` (PE-1) : plages à garder ou retirer par clip, en images ou timecodes → coupes en ripple construites en Rust (clips liés ensemble, de la fin vers le début), bord de coupe dans un mot recalé sur le bord du mot (`propose_cuts_on_words`) |
| `look.rs` | `look_sequence` (0.5-C, perception PE-3) : lecture de la demande (numéros d'image, timecodes `HH:MM:SS:FF` comme l'affichage, 6 instants au plus, taille), texte qui accompagne les images. Le rendu est fait par l'hôte (`AgentHost::render_sequence`) : ce crate ne produit aucun pixel. Seules les images du dernier tour partent au modèle ; journaux sans les octets (`llm::without_image_data`) |
| `mcp.rs` | Les mêmes outils en JSON-RPC (MCP) : `initialize`, `tools/list`, `tools/call`, `get_proposal_status` ; `apply_transaction`, `cut_list` et `apply_preset` appliqués directement ; les images de `look_sequence` en contenus `image` (PNG) après le texte. Le transport est dans l'app |
| `outline.rs` | Sommaire d'un média (perception §8.1), fait une fois par le modèle de Bob sur le transcript ; parties recalées sur leurs premiers mots, moments sur leurs citations (`anchor`) |
| `signals.rs` | Signaux mesurés sans modèle sur des images 64×36 à 4 i/s et le son 16 kHz : plans, mouvement, volume (moments forts au seuil adaptatif), rythme (flux spectral, `realfft`) ; lus dans `get_outline` |
| `captions.rs` | `add_captions` : sous-titres sur les mots dits, calés à l'image, coupés aux phrases et aux pauses (aussi `captions: true` dans `cut_list` et `assemble`) |
| `assemble.rs` | `assemble` : passages d'un média recalés sur des phrases entières, montés avant la vidéo ou dans une nouvelle séquence |
| `review.rs` | Autocritique : rapport local d'une proposition (durée, raccords, coupes dans un mot ou une phrase, textes ajoutés, calques ajoutés et étendue des animations) |
| `presets.rs` | `apply_preset` (0.6-E) : préréglages de `presets/*.json` (animation, caméra, groupe) plus `draw` et `cascade_*`, construits en Rust avec les calculs du TS (valeurs de référence `presets/reference.json`) ; une caméra ou un groupe ajoutés au besoin |
| `watch.rs` | `watch` : demande à un modèle vidéo (Gemini) sur une plage, exécutée par l'hôte |

## Tester

```sh
cargo test -p editor-ai                     # logique pure, agent et MCP avec un LLM simulé (aucun réseau)
cargo test -p editor-ai --test request_size -- --nocapture   # taille de la requête de Bob par composant, plafond testé
ANTHROPIC_API_KEY=… cargo test -p editor-ai --test live_requests -- --ignored --nocapture   # les 10 demandes de 06, les 9 de V2 avec un vrai modèle (payant)
cargo test -p editor-ai --release --test local_models -- --ignored --nocapture   # modèles (téléchargés dans .deps/models)
```

Compiler whisper.cpp demande `cmake` (installé par `just setup`).
