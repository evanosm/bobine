# Captures et essais de l'app

Lu à la demande (lien dans CLAUDE.md) : lancer l'app pour une capture, sans clic simulé.

- Captures sans clic : `VITE_CAPTURE_MEDIA="a.mp4,b.mp3"` (et `VITE_CAPTURE_OPEN=palette | palette:<recherche> | drawer:<panneau> |
  workspace:<id> | viewer | viewer:play | viewer:back`) avec `pnpm tauri dev` ouvre un montage prêt (`ui/src/dev/captureSetup.ts`, dev seulement).
  Sous macOS, cargo n'est pas dans le PATH : `~/.rustup/toolchains/<version>/bin`.
- Captures quand l'utilisateur a déjà `just dev` ouvert (port 1420) : seconde instance sur 1431 avec
  `CARGO_TARGET_DIR=target/capture` et `--no-watch --config '{"build":{"devUrl":…1431…}}'`. Une fenêtre cachée derrière
  d'autres ne déclenche pas `requestAnimationFrame` : le logo de lancement reste affiché. La passer au premier plan
  (`System Events … set frontmost`) le temps de `screencapture -l <id>`, puis rendre le premier plan.
- Captures : sous `pnpm tauri dev`, cargo tourne dans `crates/app` ; un `CARGO_TARGET_DIR` RELATIF y est résolu
  (`target/capture` = `crates/app/target/capture`, hors `.gitignore` : ne pas le commiter). Au premier lancement après
  un build neuf, Vite recharge la page (dépendances optimisées) et `VITE_CAPTURE_OPEN=sequence` s'arrête : relancer.
- Viewer : déplacer la fenêtre vers un écran d'une autre densité (1x vers Retina) a décalé et agrandi l'image wgpu par
  rapport au cadre de l'UI (vu à l'intégration de la refonte, 2026-11-19, non corrigé) : captures sur l'écran d'ouverture.
- Aperçu d'un geste de la timeline sans clic : une directive pose l'overlay par `dev/captureOverlay.ts` (écouté par
  `TimelinePanel` en développement seulement), calculé par les fonctions pures du vrai geste. Exemple :
  `VITE_CAPTURE_OPEN=transition` avec deux vidéos (fondu sélectionné, bord glissé, relâché ; titres `capture:<n>-<nom>`).
- Panneau de plugin qui suit la sélection : `VITE_CAPTURE_OPEN=tab:plugin:<id>:<panneau>,select[,run:plugin.<id>.<commande>]`
  (`select` resélectionne le premier clip après les autres directives : la sélection de la mise en place se perd).
- Skills de Bob sans clic : `VITE_CAPTURE_OPEN=agent:skills` ouvre la conversation puis le menu des skills (25 s après la
  mise en place : la mise au point du champ et le passage au premier plan le refermaient) ; `skills:find` ouvre Parcourir
  filtré sur les skills. Le choix se pose dans `<EDITOR_CONFIG_DIR>/config/ai_settings.json` (`skills`).
