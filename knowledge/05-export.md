# 05. Export

## Principe

Trois clics pour un export standard, et tous les paramètres modifiables, jusqu'au bitrate et aux fps, pour qui le souhaite. Un préréglage n'est qu'un point de départ.

## Interface

- Écran d'export : préréglages à gauche, résumé à droite (résolution, fps, codec, débit, taille estimée, durée).
- Choisir un préréglage remplit tous les champs. Modifier un champ fait passer l'en-tête à « Personnalisé (basé sur YouTube 1080p) ».
- « Enregistrer comme préréglage » : les préréglages utilisateur sont stockés en JSON dans un format documenté, pensé pour être partagé (future marketplace).
- Section « Avancé » repliée : tous les paramètres listés plus bas.
- Un paramètre non supporté par l'encodeur choisi est grisé avec une info-bulle qui explique pourquoi. Jamais ignoré en silence.
- Export en arrière-plan avec progression et temps restant. On peut continuer à monter pendant ce temps : l'export travaille sur un snapshot de la séquence.
- Un export à la fois pour le POC (file d'attente hors POC).

## Préréglages v0

Valeurs de départ, à vérifier contre les recommandations officielles de chaque plateforme avant de figer.

| Préréglage | Résolution | Fps | Codec | Débit vidéo | Audio | Loudness |
| --- | --- | --- | --- | --- | --- | --- |
| YouTube 1080p | 1920×1080 | Celle de la séquence | H.264 High | 8 Mbps (30 fps) / 12 Mbps (60 fps) | AAC 384 kbps stéréo | −14 LUFS |
| YouTube 4K | 3840×2160 | Celle de la séquence | H.264 ou HEVC | 45 Mbps (30 fps) / 68 Mbps (60 fps) | AAC 384 kbps stéréo | −14 LUFS |
| Shorts / TikTok / Reels | 1080×1920 | Celle de la séquence, 60 max | H.264 High | 12 Mbps | AAC 256 kbps stéréo | −14 LUFS |
| Master | Celle de la séquence | Celle de la séquence | HEVC haut débit (ProRes 422 HQ en option) | 80 Mbps | PCM 48 kHz 24 bits | Désactivée |
| Audio seul | | | | | WAV 48 kHz 24 bits ou MP3 320 kbps | Désactivée |

Si la séquence n'a pas le ratio du préréglage (par exemple 16:9 vers Shorts), proposer le mode de mise à l'échelle (Ajuster avec bandes, Remplir en recadrant) avec Remplir par défaut. Le reframe intelligent par IA est hors POC.

## Paramètres personnalisables

**Vidéo**
- Conteneur : MP4, MOV
- Codec : H.264, HEVC, ProRes (si disponible)
- Encodeur : Auto (défaut) ou choix explicite (matériel ou logiciel disponible)
- Profil et niveau
- Résolution libre, verrou de ratio, mode de mise à l'échelle (Ajuster, Remplir, Étirer)
- Fps : liste courante + saisie rationnelle libre
- Mode de débit : CBR, VBR, qualité constante
- Débit cible et débit maximum
- Intervalle d'images clés (GOP), B-frames
- Profondeur : 8 ou 10 bits
- Espace colorimétrique : Rec.709 pour le POC (HDR hors POC)
- Plage : toute la séquence ou entre les points in/out

**Audio**
- Codec : AAC, PCM (WAV), MP3
- Fréquence, canaux, débit
- Normalisation de loudness : cible LUFS et plafond true peak (−1 dBTP par défaut quand elle est active)

**Fichier**
- Nom avec variables (`{projet}`, `{sequence}`, `{preset}`, `{date}`)
- Dossier de destination (le dernier utilisé par défaut)

## Taille estimée

Calculée en direct pendant les réglages : (débit vidéo + débit audio) × durée. En qualité constante, afficher une fourchette ou « variable ».

## Pipeline

Snapshot de la séquence → rendu wgpu pleine résolution depuis les originaux → transfert vers l'encodeur → mux. Audio mixé hors temps réel, puis normalisé si demandé (mesure sur un premier passage, gain appliqué au second).

## Critères d'acceptation

- Chaque préréglage produit un fichier lisible par QuickTime et VLC, et accepté à l'upload par YouTube et TikTok (test manuel, une fois).
- Export d'1 min en 1080p plus rapide que le temps réel sur la machine de référence avec un encodeur matériel.
- Tout paramètre modifié se retrouve dans le fichier : vérification automatisée avec `ffprobe` dans les tests.
- Pas de frame noire en début ou fin, durée exacte, synchro A/V conservée (clip de synchro).
- Un préréglage personnalisé enregistré puis rechargé est identique.
