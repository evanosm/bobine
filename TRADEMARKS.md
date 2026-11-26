# Marque Bobine

Le code de Bobine est sous licence libre ([AGPL-3.0-or-later](LICENSE)). **Le nom « Bobine » et le logo de Bobine ne
le sont pas** : ce sont les signes distinctifs de l'application officielle, et la licence du code ne donne aucun droit
sur eux. Firefox suit la même règle : code libre, nom et logo réservés.

## Ce que vous pouvez faire sans demander

- Parler de Bobine, en écrire un test, un tutoriel ou une critique, et utiliser le nom pour désigner l'application.
- Dire qu'un logiciel est « basé sur Bobine », « dérivé de Bobine » ou qu'un plugin est « compatible avec Bobine »,
  tant que cela reste exact et ne laisse pas croire à un produit officiel.
- Compiler Bobine depuis les sources pour votre usage personnel, sans rien changer au nom ni au logo.

## Ce qu'un fork doit faire avant d'être distribué

Une version modifiée que vous distribuez (installeur, paquet, service en ligne) doit :

1. **Changer de nom** : `productName`, titre des fenêtres, textes de l'interface (`ui/locales/`), installeurs. Le nouveau
   nom ne doit pas prêter à confusion avec Bobine.
2. **Retirer le logo et les visuels de la marque** : `scripts/icons/`, `crates/app/icons/`, `crates/app/installer/`,
   `ui/src/assets/brand/`, `scripts/release-page/`, et les remplacer par les vôtres.
3. **Changer l'identifiant de l'application** (`identifier` dans `crates/app/tauri.conf.json`) et la clé publique de
   l'updater, et ne pas viser le canal de mises à jour officiel (`BOBINE_RELEASE_REPO`).
4. **Ne pas utiliser les services en ligne de Bobine** (comptes, Bob hébergé, crédits, stockage) sous un autre nom :
   ils ne font pas partie du code sous licence.

Le nom « Genez » (le studio qui édite Bobine) suit la même règle.

## Pour toute autre demande

Ouvrez une issue pour demander une autorisation (par exemple un paquet de distribution Linux qui garde le nom). En cas
de doute, demandez avant de publier.

---

**In short (English):** the Bobine source code is free software (AGPL-3.0-or-later), but the "Bobine" name and logo
are not licensed. You may refer to Bobine and say your work is "based on Bobine". A fork you distribute must use
another name, remove the Bobine logo and brand assets, change the application identifier and the updater key, and
must not use Bobine's online services. Open an issue to ask for any other use.
