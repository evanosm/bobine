# Audit UI actuelle (résumé)
- 7 layouts tous visibles (derush, editing défaut, effects, keyframes, audio, color, export) ; 17 panneaux ; 8 dialogs.
- Premier écran : 6-7 zones, ~65-80 contrôles avant sélection ; sidebar agent toujours montée. Charge moyenne à élevée.
- Doublons : effets/texte/mixer/sous-titres atteignables par 4 chemins (rail+drawer, layouts, menu Fenêtre, palette) ; layouts par 4 chemins ; fondu/volume/vitesse dans ContextBar + Inspector + Mixer.
- Chevauchements : Texte (TextPanel + TextInspector 830 l.), Sous-titres (transcript/CaptionsPanel + search + CaptionInspector + agent), Audio (mixer, inspector, Ducking, Silence), Mouvement (curve, AnimationTab, motion/, keyframes/).
- Inspector jusqu'à 11 onglets (computeTabs, InspectorPanel.tsx ~125). Export 1150 l. sans préréglage/avancé.
- Composants dupliqués : Row ×5, Segmented ×2, Toggle ×2, Field local, ~50 <button> bruts, pas de Dialog partagé.
- Monolithes : TimelinePanel 2405 l., ExportPanel 1150, TextInspector 830, InspectorPanel 785.
- Tokens propres (1 easing, durées 120/200/280, rayons 2-16, Satoshi), motion v14 + Radix.
- Points d'appui : WORKSPACES, RAIL, registry déclaratifs → niveau simple/pro sans toucher aux composants.
