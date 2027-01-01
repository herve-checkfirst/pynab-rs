[English](en/cadavres.md) · **Français**

# Cadavres exquis

Le service « Cadavres exquis », nouveau en 1.25, fait inventer au lapin des phrases drôles, comme
dans le jeu du même nom : il assemble des mots tirés au hasard (« Le hérisson timide chatouille la
lune dans la baignoire. »), puis il les dit, à des moments tirés au hasard, quand il est réveillé.
Il est **éteint par défaut**.

[Retour au sommaire](README.md)

## La ligne Cadavres exquis

Page **Services**, rubrique **Jeux et surprises**. L'interrupteur de la ligne l'allume ou
l'éteint. Dans la ligne :

- **Par exemple** : une phrase tirée à l'ouverture de la ligne, avec les réglages du moment ;
  **Une autre** en tire une nouvelle (elle n'est pas dite) ;
- **Combien de fois** : **Une fois par jour** (par défaut), **Deux fois par jour**, **Trois fois
  par jour**, ou **Jamais (seulement avec « En dire une maintenant »)**. C'est un plafond : le
  lapin compte les phrases dites dans la journée, et n'en dit jamais plus. Les moments sont tirés
  au hasard, en dehors des heures de sommeil de la ligne Horloge. Comme pour les Humeurs, sans
  heures de sommeil réglées dans l'Horloge, le lapin peut parler à toute heure, la nuit aussi ;
- **En dire une maintenant** : le lapin dit tout de suite une phrase prête, et la ligne l'écrit
  (Le lapin dit : « … »). S'il n'en a pas encore, la ligne dit pourquoi et quand il en aura
  (voir plus bas) ;
- **Sortes de phrases** : les cinq sont cochées par défaut ; il en faut une au moins ;
- **Prénoms et animaux** : des prénoms de la famille, et les noms des animaux de la maison, dont
  les phrases parlent parfois (« Selon Léa, il pleuvra des chaussettes dans le jardin. »). Trente
  au plus, de 30 caractères chacun : des lettres latines, accentuées ou non, avec des espaces, des
  traits d'union ou des apostrophes entre elles. **Retirer** demande de confirmer.

Avant chaque phrase, le lapin fait un salut des oreilles, ses lumières allumées.

## Les cinq sortes de phrases

| Sorte | Par exemple |
|---|---|
| Classiques | Le chat timide chatouille la lune dans la baignoire. |
| Proverbes détournés | Il ne faut pas réveiller la théière qui dort. |
| Fausses météos | Demain, averses de chaussettes sur le toit. |
| Le saviez-vous ? | Le saviez-vous ? Les pingouins ronflent dans le frigo. |
| Petites annonces | Vends théière polie, très bavarde, cause trampoline. |

Chaque sorte a plusieurs tournures. Les phrases sont dans la langue du lapin (français ou
anglais), avec les bons accords : les articles, l'élision (« l'éléphant », « d'Yves », mais « le
hérisson », « le ouistiti »), « au », « aux », « du », « des », le féminin et le pluriel des
adjectifs ; en anglais, "a" et "an", les pluriels et les verbes en -s.

## Pour les enfants

Les phrases sont faites pour être entendues par des enfants de 6 ans :

- un prénom, une personne ou un animal n'est jamais mangé, avalé, vendu, acheté, attrapé,
  emballé, épluché ni goûté : ces verbes ne prennent que des choses ;
- les petites annonces ne vendent, n'échangent et ne cherchent que des choses ;
- aucun mot ne fait peur ni ne se moque de quelqu'un (ni le corps, ni les cheveux, ni le poids) ;
- « très » et « un peu » ne vont qu'avec des adjectifs qui s'y prêtent (pas « très minuscule »).

Des tests tirent des dizaines de milliers de phrases, avec des prénoms, et vérifient chacune de
ces règles.

## La voix des phrases

Le lapin dit ses phrases avec la même voix que ses messages : celle du serveur de messages, ou
la sienne, qu'il calcule lui-même (voir [Messages](messages.md)). Il tire donc ses phrases
d'avance, assez pour la journée qui vient, plus une pour **En dire une maintenant**, et prépare
leur voix :

- avec un serveur de messages, en quelques minutes : les phrases, prénoms compris, sont envoyées
  à ce serveur pour être dites ;
- sans serveur, le lapin calcule lui-même la voix, **la nuit** : les premières phrases sont prêtes
  le lendemain, et rien ne sort du lapin ;
- sans aucune voix (ni serveur, ni voix du lapin prête), **Combien de fois** et **En dire une
  maintenant** sont grisés, et la ligne dit l'état de la voix du lapin, comme la page Système.

Une phrase dont la voix n'est pas prête n'est pas dite : le lapin attend le moment suivant, sans
rattrapage. De même, un moment manqué de plus d'une heure (le lapin éteint) est retiré au sort,
et rien n'est dit au réveil. Une phrase n'est dite qu'une fois ; une heure après, elle est
effacée, avec sa voix. Quand les réglages changent (la langue, une sorte décochée, un prénom
retiré, la ligne éteinte), les phrases tirées qui ne leur vont plus sont écartées, et d'autres
sont tirées ; quand ils changent, ou les heures de sommeil, le prochain moment est retiré au sort.

## Sur Telegram et par la Garenne

`/cadavre` écrit tout de suite une phrase nouvelle, dans la langue du lapin, avec les sortes et
les prénoms de la ligne, même quand la ligne est éteinte ou que le lapin dort. Rien n'est dit à
voix haute. La commande marche sur [Telegram](telegram.md) et par les messages privés de la
[Garenne](garenne.md).

## Les listes de mots

Les mots sont dans la crate `nabcadavre` de nabz (`nabz-rs/nabcadavre/mots/fr` et `mots/en`),
un mot par ligne, avec ce qu'il faut pour les accords et pour les enfants (genre, pluriel,
élision, vivant ou non, place de l'adjectif et s'il va après « très », formes du verbe, et s'il ne
prend que des choses). Ces listes sont sous licence **CC0 1.0** (domaine public) : libres pour
tous, sans condition.

## Base de données et sauvegarde

Les réglages et les phrases tirées d'avance sont dans les tables `nabcadavred_config` (la ligne),
`nabcadavred_name` (les prénoms et les animaux), `nabcadavred_phrase` (les phrases tirées
d'avance) et `nabcadavred_voice` (leurs voix, pour les retirer), donc dans la
[sauvegarde](nabzctl.md) ; les fichiers des voix n'y sont pas, le lapin les refait. Un retour à
la 1.24 ignore ces tables.
