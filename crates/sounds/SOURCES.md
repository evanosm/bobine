# Sources et licences des bruitages

Tous les sons sont dédiés au domaine public (licence CC0 1.0, https://creativecommons.org/publicdomain/zero/1.0/),
redistribuables dans un dépôt AGPL sans attribution. La licence a été lue sur la page de chaque source le 2026-11-30
(champ « License(s) : CC0 », une seule licence listée). Les pages OpenGameArt sont à `https://opengameart.org/content/<page>`.

Traitement commun (`tools/make.sh`, `tools/normalize.sh`) : extrait coupé, fondus courts, mono, 48 kHz, crête ramenée à
-1 dBFS (mesurée après encodage), Opus 56 kb/s. Total : environ 156 Ko.

| Fichier | Source (page OpenGameArt) | Auteur | Fichier d'origine |
|---|---|---|---|
| whoosh | `air-whoosh` | pyranostudios | whoosh2_0.wav (0,65 s à 1,85 s) |
| swish-1, swish-2, swish-3 | `swishes-sound-pack` | qubodup | swish-9, swish-7, swish-3 |
| pop-1, pop-2, pop-3 | `3-pop-sounds` | megaboots | pop1, pop2, pop3 |
| boom | `explosion-0` | number99 | explosion.wav |
| impact | `crash-collision` | Luca Pixel | qubodup-crash.ogg |
| ding, ding-2, bell | `bell-dingschimes` | pwl | bell_ding1, bell_ding3, bell_ding2 |
| check, error | `accept-decline-ui-menu` | StarNinjas | Accept UI Menu, Decline UI Menu |
| shutter | `camera` | themightyglider | photo.ogg |
| cash | `purchasing-sound-effect` | spring-spring | snd_purchase_0.wav |
| coin | `coin-drop` | vinrax | coin_drop.wav |
| laugh | `group-giggling` | nocturnalvanguard | group_giggling.ogg (rire de groupe) |
| riser, click | synthèse | Bobine | générés par `tools/make.sh` (ffmpeg `aevalsrc`), CC0 |

Écartés : les pages qui mêlent plusieurs licences (`wierd-whooshes`, `completion-sound`), les packs de Kenney.nl (CC0 aussi,
mais le téléchargement passe par une page de dons qu'un script ne doit pas contourner : à ajouter à la main si voulu).
Manquants de la liste souhaitée : « record scratch » (aucun son CC0 trouvé, le plus proche est un démarrage de vinyle).
