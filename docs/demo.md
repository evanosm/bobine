# Démo de fin de POC

Scénario de knowledge/07, à dérouler **sans accroc, chronomètre et RAM affichés**, sur les 3 OS (Windows, macOS, Linux), avec une build installée depuis la CI de release (pas `just dev`).

## Préparer (une fois par machine)

1. Installer la dernière release (GitHub Releases du dépôt) : `.exe` (Windows), `.dmg` (macOS, ouverture via Réglages système > Confidentialité si Gatekeeper bloque), `.AppImage` (Linux, `chmod +x`).
2. Médias, dans un dossier `demo/` :
   - une **interview 4K de 5 min** (vraie interview filmée de préférence ; sinon `bench/media/test-4k30-h264.mp4` + la voix `test-interview.wav`) ;
   - une **musique** de 3 à 5 min (mp3 ou wav).
3. Réglages de l'IA : fournisseur Anthropic, clé API enregistrée, modèle `claude-opus-5-5`.
4. Modèle Whisper `small` déjà téléchargé (transcrire une fois un média quelconque) et VAD présente : la démo ne doit pas attendre un téléchargement.
5. Fermer les autres applications lourdes. Enregistreur d'écran prêt (OBS, ou l'outil du système), 1080p 30 fps, son de l'app capturé.

## Dérouler

Lancer l'enregistrement, puis :

| # | Action | Ce qu'on doit voir |
| --- | --- | --- |
| 0 | Fenêtre > **Mode démo (chrono et RAM)** ; cliquer sur le chrono pour le remettre à zéro | Chrono et RAM en haut au centre |
| 1 | Lancer l'app (ou la relancer, mode démo activé ensuite) | Interface en moins de 2 s |
| 2 | Glisser l'interview et la musique dans le panneau Médias | Vignettes, durées, proxys en tâche de fond |
| 3 | Les placer sur la timeline (`,` ou glisser) : interview sur V1/A1, musique sur A2 | Lecture immédiate, fluide |
| 4 | Timeline > **Supprimer les silences…** > Calculer ; **Ajuster** (marge 0,3 s) ; **Appliquer** | Hachures, « −X s sur 5 min », puis timeline resserrée |
| 5 | Ctrl+K, Tab : « mets la musique à −20 dB et ajoute un zoom lent de 100 à 110 % sur le dernier clip », Entrée | Barre IA : commandes en clair, coût ; **Appliquer** |
| 6 | Ctrl+Z puis Ctrl+Maj+Z | L'IA a produit des commandes normales : annulées et refaites comme les autres (Historique, icône IA) |
| 7 | Exporter > préréglage **Shorts** ; ouvrir **Avancé**, changer le débit et les fps ; Exporter | Progression, temps restant, fichier écrit |
| 8 | Ouvrir le fichier exporté dans le lecteur du système | Vertical 9:16, son normalisé, zoom présent |
| 9 | Langue > English ; refaire l'étape 5 en anglais (« set the music to −20 dB and add a slow zoom from 100 to 110% on the last clip ») | Interface et réponse de l'IA en anglais |

Arrêter l'enregistrement. Noter dans `bench/RESULTS.md` : OS, machine, durée totale au chrono, RAM maximale vue, accrocs éventuels.

## Critères

- Aucun blocage, aucun message d'erreur, aucune frame figée visible pendant la lecture.
- RAM dans les budgets de knowledge/01 au repos (550 Mo Windows, 300 Mo macOS) ; noter le pic pendant l'export.
- Étapes 5 et 9 : la proposition de l'IA est juste du premier coup.

## Mises à jour (à vérifier une fois, knowledge/07)

1. Installer la build N depuis la release.
2. Publier la build N+1 (tag `v…` : la CI construit, signe et publie `latest.json`).
3. Lancer la build N avec un projet ouvert : quelques secondes après, la notification « Bobine N+1 est disponible » apparaît en bas à gauche, le téléchargement progresse.
4. Pendant un export : « Installer et redémarrer » est refusé. Après l'export : l'app enregistre le projet, s'installe, redémarre et **rouvre le projet**.
5. Hors ligne : lancer l'app, aucune erreur visible, aucune lenteur (une ligne dans les logs).
