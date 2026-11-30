# editor-telemetry

**Rôle** : mesure d'usage de l'app avec consentement. Liste fermée des événements, nettoyage des propriétés, file bornée, lots envoyés à un service de mesure hébergé en UE, liaison appareil vers compte (`$identify`).

**Entrées** : un `EventName` et des propriétés (depuis l'UI ou le Rust de l'app).
**Sorties** : des lots JSON prêts à envoyer (l'app les envoie).

**Ne doit pas** :
- envoyer quoi que ce soit : l'app décide, et seulement si l'utilisateur a accepté ;
- laisser passer un chemin, un nom de fichier, un e-mail, un prompt ou un texte de l'utilisateur (`sanitize`, testé) ;
- accepter un nom d'événement libre : tout nouvel événement s'ajoute à `EventName` ;
- créer un profil de personne pour un appareil anonyme (`$process_person_profile: false`).
