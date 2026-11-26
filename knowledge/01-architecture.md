# 01. Architecture

## Vue d'ensemble

```
┌────────────── Frontend (webview : React + TypeScript) ──────────────┐
│  Médias · Viewer (zone transparente) · Timeline · Inspector          │
│  Palette de commandes · Historique · Export                          │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ dispatch(Transaction)  ▲ events (état, progression)
┌───────────────────────────────▼──────────────────────────────────────┐
│  core (Rust) : état du projet, Command API, transactions, undo       │
├───────────────┬────────────────┬────────────────┬────────────────────┤
│  media        │  render        │  audio         │  ai                │
│  FFmpeg, HW   │  wgpu          │  cpal, mixage  │  whisper, VAD, LLM │
└───────────────┴────────────────┴────────────────┴────────────────────┘
```

L'UI, l'agent IA et, plus tard, les plugins passent tous par la même entrée : `dispatch`. Aucune API privée.

## Stack

| Couche | Choix | Pourquoi |
| --- | --- | --- |
| Shell applicatif | Tauri 2 | Binaire léger, webview système, pas de Chromium embarqué |
| UI | React + TypeScript + Vite + Tailwind | Vitesse d'itération sur le design |
| Rendu du viewer et compositing | `wgpu` | Metal, DX12 et Vulkan depuis un seul code |
| Décodage et encodage | FFmpeg (libav*) via `ffmpeg-next` / `ffmpeg-sys-next` | Couverture codecs, accélération matérielle |
| Sortie audio | `cpal` | Cross-platform |
| Bindings Rust → TS | `specta` + `tauri-specta` | Types et commandes IPC générés |
| État et undo | Structures persistantes (`im`) | Snapshots à partage structurel, undo en O(1) |
| Schémas JSON des commandes | `schemars` | Sert à l'IA (outils) et aux futurs plugins |
| IA locale | `whisper-rs` (whisper.cpp), `ort` (ONNX Runtime) pour la VAD Silero | Local, gratuit, hors ligne |
| LLM | Client HTTP maison : Anthropic, OpenAI, API compatibles OpenAI (Ollama, LM Studio) | BYOK |
| Stockage des clés API | `keyring` (trousseau système) | Jamais de clé en clair sur disque |
| Traductions UI | `i18next` + `react-i18next` (ou équivalent plus léger) | FR/EN dès le POC |
| Logs | `tracing` + fichiers de log locaux tournants | Debug sans télémétrie |

Les versions exactes des crates sont à figer au démarrage (vérifier la compatibilité `ffmpeg-next` avec la version de FFmpeg choisie).

## Question ouverte n°1 : le viewer (à trancher au M0)

La vidéo ne doit **pas** passer par une balise `<video>` ni par des images envoyées à la webview : trop lent en 4K, et WebKitGTK est faible sur Linux. Options à tester dans le spike M0 :

- **A (préférée)** : surface wgpu sur la fenêtre native, webview transparente par-dessus avec une zone vide à l'emplacement du viewer. Le frontend envoie le rectangle du viewer au backend à chaque resize. À vérifier : transparence de la webview sur chaque OS (sur macOS, Tauri l'expose via une API privée à activer).
- **B** : viewer dans une fenêtre enfant native, positionnée et synchronisée sur la zone du viewer.
- **C (repli)** : UI entièrement native (egui, Slint ou GPUI) si A et B échouent sur macOS ou Windows.

Critère de choix : 4K H.264 lue à 60 fps sans frame perdue sur macOS Apple Silicon et Windows, pas d'artefact au resize ni au déplacement de fenêtre, pas de décalage visible entre le viewer et l'UI autour.

## Découpage en crates (workspace Cargo)

```
crates/
  core/     modèle de projet, temps, Command API, transactions, undo, sérialisation
  media/    probe, décodage, proxys, cache de frames, encodage, mux
  render/   compositing wgpu, transform et opacité, surface du viewer
  audio/    décodage audio, resampling, mixage, horloge maître, sortie cpal, waveforms, loudness
  ai/       transcription, VAD, détection des silences, agent LLM
  app/      binaire Tauri, commandes IPC, orchestration des tâches de fond
ui/         frontend React
bench/      scripts de mesure et RESULTS.md
schema/     commands.json généré (schéma de toutes les commandes)
```

Règle : `core` ne dépend d'aucune autre crate du projet et d'aucune lib média. Tout le reste dépend de `core`. `core` doit pouvoir être testé sans GPU ni FFmpeg.

## Flux de données

1. L'utilisateur agit dans l'UI. Le frontend appelle `dispatch(transaction)`.
2. `core` valide et applique la transaction : nouvel état + entrée d'historique, ou erreur typée.
3. `app` émet un événement `state:changed` vers le frontend (état de la séquence active, ou diff).
4. `render` et `audio` lisent le dernier snapshot pour la lecture.
5. Les tâches longues (proxy, waveform, transcription, export) tournent en arrière-plan et publient leur progression par événements. Elles ne bloquent jamais l'UI.

L'agent IA suit exactement le même chemin à l'étape 1.

## Budgets de légèreté

Mesurés à chaque milestone sur les machines de référence, listées avec leur configuration exacte dans `bench/RESULTS.md` : le Mac Apple Silicon de dev, le PC Windows avec GPU NVIDIA, et le PC Linux prêté (aux milestones M0, M2 et M7 seulement).

Ces machines sont plutôt puissantes. Pour tenir la promesse « léger », ajouter dès que possible une machine modeste (Mac M1 8 Go ou laptop à GPU intégré, même empruntée) pour la démo M7.

| Mesure | Budget | Méthode |
| --- | --- | --- |
| Taille de l'installeur | < 150 Mo, hors modèles IA | Taille du .dmg / .msi |
| Lancement à froid → UI interactive | < 2 s | Horodatage du démarrage → événement `ui:ready` |
| RAM au repos, projet vide | < 300 Mo | RSS total (processus + webview) |
| Lecture 4K H.264, 1 piste | 0 frame perdue sur 60 s | Compteur interne de frames perdues |
| Scrubbing sur proxys | Frame affichée < 50 ms après le déplacement | Horodatage interne |

Les modèles IA se téléchargent à la demande, jamais dans l'installeur.

## Traductions (FR/EN)

- Frontend : toutes les chaînes passent par des clés de traduction, fichiers `ui/locales/fr.json` et `ui/locales/en.json`. Une clé manquante fait échouer les tests.
- Langue par défaut : celle du système, modifiable dans les réglages sans redémarrer.
- Backend : les erreurs (`CommandError`, erreurs d'import, d'export) portent un `code` stable et des paramètres. L'UI traduit à partir du code. Le message anglais intégré sert aux logs et au LLM.
- Formats localisés : nombres (virgule décimale en français), dates, tailles de fichiers. Les champs numériques acceptent la virgule et le point.

## Logs et diagnostic

- `tracing` côté Rust, fichiers de log locaux tournants dans le dossier de données de l'app.
- Pas de télémétrie ni de rapport de crash envoyé pendant le POC.
- Un menu « Ouvrir le dossier des logs » pour que les testeurs puissent les envoyer.

## Licences (logiciel propriétaire)

- FFmpeg compilé **sans** `--enable-gpl` ni `--enable-nonfree`, en liaison dynamique (LGPL). Donc pas de libx264 ni libx265.
- Encodage H.264 / HEVC via les encodeurs matériels : `h264_videotoolbox` / `hevc_videotoolbox` (macOS), `h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_mf` (Windows), `h264_vaapi` (Linux).
- Repli logiciel H.264 : à décider (piste : OpenH264, dont Cisco distribue le binaire).
- Brevets H.264, HEVC et AAC : à faire vérifier par un juriste avant toute vente. Pas bloquant pour le POC.
