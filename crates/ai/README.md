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
| `llm.rs` | Requêtes et réponses Anthropic (Messages API, `fallbacks: "default"`), OpenAI et compatibles (Ollama, LM Studio) ; trait `Transport` ; estimation du coût en euros |
| `queries.rs` | Requêtes en lecture seule (résumé de séquence avec les compositions et les plages des médias, clips d'un intervalle, recherche, mots du transcript placés sur la timeline, **recherche d'une phrase dans tous les transcripts** (V1, dérush)) — fonctions pures, testées |
| `context.rs` | `ContextRef` (V2) : élément pointé par l'utilisateur (clip, piste, keyframe, marqueur, plage, calque du viewer, propriété, média, transition (V4)), décrit par les requêtes ; cibles du curseur pendant une lecture (`query_targets`) |
| `dictation.rs` | Dictée (V2) : modèle whisper chargé au début de l'écoute, transcription d'une phrase avec une fenêtre d'encodeur réduite à sa durée (`audio_ctx`), 16 kHz mono, vumètre |
| `agent.rs` | Conversation suivie (`history`, `pending`), puces (`references`), étapes en streaming (`AgentProgress`) ; outils du LLM (requêtes dont `search_transcripts` + `propose_transaction`, schéma généré depuis `schema/commands.json`), prompt système (dérush : favoris en `SetMediaRange` ; formats : `SetSequenceSettings` + `conform`), boucle avec validation en dry-run et 3 tentatives au plus |
| `look.rs` | `look_sequence` (0.5-C, perception PE-3) : lecture de la demande (numéros d'image, timecodes `HH:MM:SS:FF` comme l'affichage, 6 instants au plus, taille), texte qui accompagne les images. Le rendu est fait par l'hôte (`AgentHost::render_sequence`) : ce crate ne produit aucun pixel. Seules les images du dernier tour partent au modèle ; journaux sans les octets (`llm::without_image_data`) |
| `mcp.rs` | Les mêmes outils en JSON-RPC (MCP) : `initialize`, `tools/list`, `tools/call`, `get_proposal_status` ; les images de `look_sequence` en contenus `image` (PNG) après le texte. Le transport est dans l'app |

## Tester

```sh
cargo test -p editor-ai                     # logique pure, agent et MCP avec un LLM simulé (aucun réseau)
ANTHROPIC_API_KEY=… cargo test -p editor-ai --test live_requests -- --ignored --nocapture   # les 10 demandes de 06, les 9 de V2 avec un vrai modèle (payant)
cargo test -p editor-ai --release --test local_models -- --ignored --nocapture   # modèles (téléchargés dans .deps/models)
```

Compiler whisper.cpp demande `cmake` (installé par `just setup`).
