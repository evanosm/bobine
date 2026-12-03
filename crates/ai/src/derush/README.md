# derush

**Rôle** : le dérush par l'IA (docs/ia/derush-et-effets-v1.md, partie A). Lit les rushes de tout genre (parole,
podcast, gameplay, mariage, vlog, sport), les découpe en moments, regroupe les variantes d'un même moment, les note
par des mesures, puis un appel au modèle de langage trie chaque groupe : gardé, à voir, écarté, variante choisie,
raison courte.

**Entrées** : `DerushRequest` (médias, intention, langue, préfixe d'ids, accord du modèle vidéo), l'hôte
(`AgentHost` : transcript, signaux, sommaire, visages, dossier gardé), un `Transport` vers le modèle.

**Sorties** : `run` rend une proposition de `SetMediaRange` (`by_ai`, `group`, raison dans `label`) qui remplace
les plages de l'IA d'avant sur ces médias ; `selection` rend la séquence « Sélection » (plages `favorite` bout à bout
et un marqueur de plage par moment) ; `estimate` le coût en dollars avant de lancer.

**Chaîne**

1. `moments` : une phrase entière par moment parlé ; sans parole (média entier, ou trou de plus de 3 s entre deux
   phrases) les événements mesurés (pics sonores, moments du dossier et du sommaire) puis les plans, coupés à 30 s.
   Note en composantes de 0 à 1 (fluidité, énergie, mouvement, visages, regard, avis du modèle vidéo, durée).
   Bornes : bords de mots avec 0,15 s de marge sans mordre sur un mot voisin, changements de plan rentrés de 0,25 s.
2. `variants` : prises d'une même phrase (mots communs, dans un rush à 5 min près ou d'un rush à l'autre, donc aussi
   deux caméras d'un même podcast), faux départ et sa reprise (`retakes`), plans voisins décrits pareil.
3. `triage` : un appel par tranche de 150 groupes (un seul en général), outil `submit_derush`, refus et correction
   (3 essais). Le modèle ne cite que des ids. Un groupe oublié = « à voir » (meilleure variante mesurée) ; un groupe
   écarté qui porte un moment fort mesuré (moment du dossier de force 4 ou plus, pic de +6 dB) = « à voir ».

**Ce qu'il ne fait pas** : il ne supprime rien et ne touche jamais une plage posée à la main (`by_ai = false`). Il ne
lance aucune mesure lui-même (signaux et transcript sont ceux de l'hôte : non mesurés, le dérush se fait sans eux) ;
le modèle vidéo ne passe que par `dossier::get_or_make`, seulement avec `watch` et sans dossier déjà fait. Aucun code
propre à un genre : la recette d'un genre (skill) n'est pas encore passée au tri.
