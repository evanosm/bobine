# editor-ai

**Rôle** : transcription locale (`whisper-rs`, whisper.cpp), VAD Silero (exécutée par whisper.cpp), détection des silences et hésitations, agent LLM (appelé via le service de crédits de Bobine), dictée à l'agent.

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
| `llm.rs` | Client des API de modèles de langage (réglage du niveau d'effort par modèle), API compatibles OpenAI (Ollama, LM Studio) ; trait `Transport` ; estimation du coût en euros |
| `queries.rs` | Requêtes en lecture seule, JSON compact et temps en images de la séquence (`*_f`) : résumé de séquence sans valeurs par défaut (compositions, plages des médias), clips d'un intervalle, recherche, transcript par phrases placé sur la timeline (mots sur demande), **recherche d'une phrase dans tous les transcripts** — fonctions pures, testées |
| `context.rs` | `ContextRef` : élément pointé par l'utilisateur (clip, piste, keyframe, marqueur, plage, calque du viewer, propriété, média, transition), décrit par les requêtes ; cibles du curseur pendant une lecture (`query_targets`) |
| `dictation.rs` | Dictée : modèle whisper chargé au début de l'écoute, transcription d'une phrase avec une fenêtre d'encodeur réduite à sa durée (`audio_ctx`), 16 kHz mono, vumètre |
| `agent.rs` | Conversation suivie (`history`, `pending`), puces (`references`), étapes en streaming (`AgentProgress`) ; outils du LLM (requêtes, `cut_list`, `describe_commands`, `propose_transaction` avec le catalogue des commandes), prompt système stable d'une demande à l'autre (préfixe des ids dans l'état de l'éditeur), boucle avec validation en dry-run et 3 tentatives au plus |
| `bob_tools.rs` | Bob v1 (2026-12-03) : la liste des outils que Bob reçoit (lecture, `ask_user`, `watch` si permis) et ses trois outils `derush` (`derush::run`), `make_selection` (`derush::selection`), `style_selection` (`effects::propose`), chacun une couche du brouillon rendue sans relecture. Les outils de montage complet restent dans `tool_definitions` pour le MCP |
| `commands.rs` | Les commandes à la demande : catalogue d'une ligne par commande, `describe_commands` (schéma exact des commandes nommées, ou complet avec `all`), décodage une par une (erreur avec le schéma de la commande fautive, `"125f"` converti en flicks) |
| `cut_list.rs` | `cut_list` : plages à garder ou retirer par clip, en images ou timecodes → coupes en ripple construites en Rust (clips liés ensemble, de la fin vers le début), bord de coupe dans un mot recalé sur le bord du mot (`propose_cuts_on_words`) |
| `look.rs` | `look_sequence`  : lecture de la demande (numéros d'image, timecodes `HH:MM:SS:FF` comme l'affichage, 6 instants au plus, taille), texte qui accompagne les images. Le rendu est fait par l'hôte (`AgentHost::render_sequence`) : ce crate ne produit aucun pixel. Seules les images du dernier tour partent au modèle ; journaux sans les octets (`llm::without_image_data`) |
| `mcp.rs` | Les mêmes outils en JSON-RPC (MCP) : `initialize`, `tools/list`, `tools/call`, `get_proposal_status` ; `apply_transaction`, `cut_list` et `apply_preset` appliqués directement ; les images de `look_sequence` en contenus `image` (PNG) après le texte. Le transport est dans l'app |
| `outline.rs` | Sommaire d'un média , fait une fois par le modèle de Bob sur le transcript ; parties recalées sur leurs premiers mots, moments sur leurs citations (`anchor`) |
| `speakers.rs` | Qui parle sans modèle (un micro par personne) : tours de parole depuis les volumes (`Signals.levels`), outil `cut_to_speaker` qui coupe les caméras |
| `signals.rs` | Signaux mesurés sans modèle sur des images 64×36 à 4 i/s et le son 16 kHz : plans, mouvement, volume (moments forts au seuil adaptatif), rythme et attaques fortes (flux spectral, `realfft`) ; lus dans `get_outline`, attaques en images de la timeline par `get_hits` |
| `captions.rs` | `add_captions` : sous-titres sur les mots dits, calés à l'image, coupés aux phrases et aux pauses (aussi `captions: true` ou un look dans `cut_list` et `assemble`) |
| `layouts.rs` | `layout.*` d'`apply_preset` : écran partagé (2 ou 3 cases), facecam en haut, chaque clip remplit sa case (échelle, recadrage, position), ligne de séparation |
| `brand.rs` | `brand.*` d'`apply_preset` et geste « Appliquer le kit » : filigrane, carte de fin, police et couleurs des titres et sous-titres depuis le kit de marque (`editor_core::brand`) ; import du logo DU KIT construit ici (`BrandPlan::trusted`), jamais par Bob |
| `draw.rs` | `draw` : le SVG écrit par Bob, lu par `editor_media::parse_svg` (seul usage d'`editor-media` ici, aucun décodage), devient des formes et des textes natifs dans UN groupe sur des pistes en `index: 0` ; images, filtres, masques et tracés à trous laissés et dits à Bob |
| `faces.rs` | Visages : YuNet (`models/yunet/`, MIT, embarqué) exécuté par `tract` (Rust pur) sur des images BGR de 320 px à 5 i/s, mouvement de la bouche (qui parle), personnes suivies d'une image à l'autre, visage à suivre (`follow`). Lancé par l'app dans un processus enfant ; ce crate ne décode aucun média |
| `reframe.rs` | `layout.reframe` d'`apply_preset` (et IPC `plan_reframe` de l'app) : un clip large couvre une séquence verticale et suit le visage, keyframes de position (zone morte, `ease_out`, coupe franche au changement de personne), yeux à 27 % |
| `track.rs` | Suivi d'une zone SANS modèle : corrélation normalisée multi-échelle sur des images grises de 320 px à 10 i/s, motif appris lentement, lancée sur deux images, fins (bord du clip, sortie du champ, décrochage). Calcul pur ; l'app décode dans un processus enfant |
| `track_null.rs` | `apply_preset` `track` (et IPC `plan_track`) : zone du cadre → image du média, puis zone suivie → objet nul animé (position, échelle, keyframes linéaires simplifiées) |
| `caption_looks.rs` | looks des sous-titres (`presets/captions.json`, partagé avec les styles prêts de l'UI) et retouches de Bob (`style` d'`add_captions`) |
| `assemble.rs` | `assemble` : passages d'un média recalés sur des phrases entières, montés avant la vidéo ou dans une nouvelle séquence |
| `review.rs` | Autocritique : rapport local d'une proposition (durée, raccords, coupes dans un mot ou une phrase, textes ajoutés, calques ajoutés et étendue des animations) |
| `found.rs` | `find_media` et `use_media` : médias libres de droits trouvés en ligne (Openverse, Wikimedia Commons, Pexels, Pixabay, par l'API du site), résultats revérifiés (licence réutilisable, hôtes des sources), téléchargement plafonné et vérifié aux premiers octets (`download`, transport fourni par l'app), import et pose construits ici, crédit gardé à côté du fichier (`<empreinte>.credit.json`) |
| `presets.rs` | `apply_preset` : préréglages de `presets/*.json` (animation, caméra, groupe) plus `draw` et `cascade_*`, construits en Rust avec les calculs du TS (valeurs de référence `presets/reference.json`) ; une caméra ou un groupe ajoutés au besoin |
| `effects/` | Effets sur la sélection (lots E2 à E4) : `propose` (clips sélectionnés + style décrit → UN appel au modèle, outil `choose_effect`, un seul retour d'erreur) choisit et règle un gabarit de `presets/effects/*.json` (données : nom fr/en, paramètres bornés, recette de briques), construit en Rust avec `presets`, `draw`, `sfx`, `track_null` ; `rebase` rejoue la proposition sur le projet modifié entre-temps ; `estimate` en dollars. Le modèle cite des NUMÉROS (repères mesurés `w12`/`h2`/`b3`, personnes `p1`, zones `r5`, bibliothèque `L3`), jamais un instant, des coordonnées ou un chemin. Seuls imports : banque de bruitages et fichiers de `AgentHost::library` ; tout le reste passe `validate_proposal`. Ne regarde aucune image (zones décrites en mots) |
| `watch.rs` | `watch` : demande à un modèle vidéo hébergé sur une plage, exécutée par l'hôte |

## Tester

```sh
cargo test -p editor-ai                     # logique pure, agent et MCP avec un LLM simulé (aucun réseau)
cargo test -p editor-ai --test request_size -- --nocapture   # taille de la requête de Bob par composant, plafond testé
ANTHROPIC_API_KEY=… cargo test -p editor-ai --test live_requests -- --ignored --nocapture   # demandes réelles envoyées à un vrai modèle (payant)
cargo test -p editor-ai --release --test local_models -- --ignored --nocapture   # modèles (téléchargés dans .deps/models)
```

Compiler whisper.cpp demande `cmake` (installé par `just setup`).
