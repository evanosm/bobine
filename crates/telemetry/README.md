# editor-telemetry

**Rôle** : mesure d'usage de l'app avec consentement (V8). Liste fermée des événements, nettoyage des propriétés, file bornée, lots au format de l'API `/batch/` de PostHog (région UE), liaison appareil vers compte (`$identify`). Brief : [knowledge/13-business.md](../../knowledge/13-business.md) (§9).

**Entrées** : un `EventName` et des propriétés (depuis l'UI ou le Rust de l'app).
**Sorties** : des lots JSON prêts à envoyer (l'app les envoie).

**Ne doit pas** :
- envoyer quoi que ce soit : l'app décide, et seulement si l'utilisateur a accepté ;
- laisser passer un chemin, un nom de fichier, un e-mail, un prompt ou un texte de l'utilisateur (`sanitize`, testé) ;
- accepter un nom d'événement libre : tout nouvel événement s'ajoute à `EventName` (et au brief `13`, §9) ;
- créer un profil de personne pour un appareil anonyme (`$process_person_profile: false`).
