# editor-extensions

**Rôle** : plugins, thèmes et skills de Bobine (lot P1 de [docs/plugins/plan-v1.md](../../docs/plugins/plan-v1.md)) :
manifeste `bobine.json` validé, paquet (dossier ou archive `.bobine-ext`) plafonné et signé, registre des extensions
installées sur le disque.

**Entrées** : un dossier ou les octets d'une archive zip ; les clés publiques Ed25519 de la marketplace ; la racine du
registre (`<données>/extensions`, donnée par l'app).
**Sorties** : `Manifest`, `Package` (fichiers en mémoire, empreinte, `verify`), `Registry` (installer, lister,
activer, désinstaller, thème actif, skills actifs), `Theme` (tokens vérifiés), consignes de skill.

**Ne doit pas** :
- exécuter un script, ni lancer un programme natif de son propre chef : `worker` lance un programme seulement quand
  l'app le lui demande, APRÈS ses vérifications (plugin activé, signature, permission `native:worker` accordée) ;
- dépendre de Tauri, de l'UI ou d'`editor-core` ;
- faire confiance à un paquet : tout manifeste, chemin, thème et skill est validé (chemins relatifs sans `..`, liste
  fermée de permissions et de tokens, plafonds de taille) ;
- décider de la politique de signature : l'app refuse un plugin non signé hors mode développeur
  (`crates/app/src/extensions.rs`).

| Module | Contenu |
| --- | --- |
| `manifest` | `Manifest::parse`, `Permission` (liste fermée, dont `cloud:render` pour le rendu cloud payé en crédits, servi par `crates/app/src/cloud_render.rs`), `supports(version)`, `is_safe_path`, `localized` |
| `package` | `Package::from_dir`, `from_zip`, `digest` (SHA-256), `verify` (Ed25519, `bobine.sig`), plafonds |
| `registry` | `Registry::install` (écriture atomique, anciennes versions retirées), `set_enabled` (un thème à la fois, 5 skills au plus), `uninstall`, `new_permissions`, `active_theme`, `active_skills` (ceux choisis dans la conversation de Bob) |
| `theme` | `Theme::parse` : `--color-*`, `--gray-hue`, `--gray-chroma`, `--radius-*`, valeurs sans injection CSS |
| `skill` | `parse_skill` : Markdown UTF-8, 16 Ko au plus |
| `native` | Lot P4, pur : `current_platform`, cadre des lignes JSON (`encode_request`, `parse_incoming`), `read_line` plafonnée (8 Mo), codes d'erreur |
| `worker` | Lot P4 : `WorkerProcess` (lancement `--bobine-worker 1`, environnement vidé sauf `BOBINE_WORK_DIR` et les dossiers donnés par l'app (`BOBINE_RESOURCES_DIR`, `BOBINE_DATA_DIR`), appel avec délai, progression, arrêt demandé, tué s'il bloque, plante ou déborde). Testé de bout en bout par `tests/native_worker.rs` (le binaire du test est aussi le worker) |
| `resources` | Lot 0.6.6-R : `Resource` du manifeste (`validate` : HTTPS, hôtes GitHub en liste fermée, chemins, 512 Mo, sha256), `Store` (`<extensions>/.resources/<id>/`, index des sommes et de l'accord, `prune`), données durables `.data/<id>/` (`trim_dir`, 1 Go), nettoyage à la désinstallation |
| `download` | Lot 0.6.6-R : téléchargement en flux d'une ressource (redirections vérifiées une à une, taille plafonnée pendant la lecture, somme vérifiée avant renommage, reprise `Range`, annulation). Testé contre un serveur local (`tests/resources_download.rs`) |
