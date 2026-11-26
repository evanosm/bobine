; Habillage de l'installeur Windows (NSIS), passé à Tauri par `bundle.windows.nsis.installerHooks`.
;
; Le modèle de Tauri inclut ce fichier APRÈS MUI2.nsh et AVANT les pages : les `!define MUI_*`
; ci-dessous sont lus par les pages Bienvenue et Fin. Les textes sont des LangString (français
; et anglais, langue choisie selon le système) ; 1036 = français, 1033 = anglais.
; Images : sidebar.bmp et header.bmp (scripts/installer/, `just installer-art`).

!define MUI_HEADERIMAGE_RIGHT

!define MUI_WELCOMEPAGE_TITLE "$(bobineWelcomeTitle)"
!define MUI_WELCOMEPAGE_TITLE_3LINES
!define MUI_WELCOMEPAGE_TEXT "$(bobineWelcomeText)"
!define MUI_FINISHPAGE_TITLE "$(bobineFinishTitle)"
!define MUI_FINISHPAGE_TITLE_3LINES
!define MUI_FINISHPAGE_TEXT "$(bobineFinishText)"
!define MUI_FINISHPAGE_RUN_TEXT "$(bobineFinishRun)"

LangString bobineWelcomeTitle 1036 "Installer Bobine"
LangString bobineWelcomeText 1036 "Bobine est un éditeur vidéo qui tourne sur ton ordinateur : tu montes, sous-titres et exportes chez toi, sans compte.$\r$\n$\r$\nL'installation se fait dans ton dossier personnel, sans droits d'administrateur.$\r$\n$\r$\nClique sur Suivant pour continuer."
LangString bobineFinishTitle 1036 "Bobine est installé"
LangString bobineFinishText 1036 "Au premier lancement, glisse une vidéo dans la fenêtre pour commencer ton montage.$\r$\n$\r$\nClique sur Terminer pour fermer l'assistant."
LangString bobineFinishRun 1036 "Ouvrir Bobine"

LangString bobineWelcomeTitle 1033 "Install Bobine"
LangString bobineWelcomeText 1033 "Bobine is a video editor that runs on your computer: edit, caption and export at home, no account needed.$\r$\n$\r$\nIt installs in your user folder, without administrator rights.$\r$\n$\r$\nClick Next to continue."
LangString bobineFinishTitle 1033 "Bobine is installed"
LangString bobineFinishText 1033 "The first time you open it, drop a video into the window to start editing.$\r$\n$\r$\nClick Finish to close the setup."
LangString bobineFinishRun 1033 "Open Bobine"

; Jusqu'à la 0.2.2, l'exécutable s'appelait editor-app.exe : une mise à jour le laisserait orphelin.
!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\editor-app.exe"
!macroend
