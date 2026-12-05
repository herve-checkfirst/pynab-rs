# Les versions

Ce que change chaque version publiée de nabz, de la plus récente à la plus ancienne. Les
versions s'installent depuis la page [Mise à jour](mise-a-jour.md).

[Retour au sommaire](README.md)

## 0.1.1

Corrections, dont des défauts hérités de pynab (numéros des tickets de pynab) :

- **Mise à jour** : quand un mot de passe protège l'interface, une mise à jour saine revenait
  en arrière, son contrôle prenant la page de connexion pour une panne. Le contrôle interroge
  désormais cette page. Un lapin en 0.1.0 avec mot de passe doit installer la 0.1.1 en ligne de
  commande : `URL_WEB=http://127.0.0.1/login /opt/nabz/bin/nabz-upgrade installer` (en root).
  Les suivantes passent par la page.
- **Météo** :
  - une description du ciel inconnue ne rend plus le lapin muet : il se rabat sur le
    pictogramme de Météo-France, et sinon annonce le jour et la température sans le ciel
    (#371) ;
  - hors de la métropole, plus de demande de pluie dans l'heure, que Météo-France n'y donne
    pas (#442) ;
  - le lapin dit quand la météo n'a pas pu être téléchargée.
- **Sons d'erreur** de la météo et de la qualité de l'air dans toutes les langues (#292), voir
  [Les sons ajoutés](sons.md).
- **Tags NFC** : un tag qui vient d'être écrit n'est plus vu comme un nouveau tag ; le tag
  « dormir » n'endort plus le lapin pendant qu'on le configure (#389).
- **LED** : la respiration est fluide, 40 paliers en cosinus en 4 secondes (#458).
- **Serveur de messages** : son code est publié dans le dossier
  [nabz-voix](../nabz-voix/README.md), avec la synthèse vocale Piper.

## 0.1.0

Première version publiée et signée : les programmes Rust (`nabd-rs`, `nabz`, `nabweb-rs`,
`nabz-wifi`, `nabz-upgrade`) et le générateur de [chorégraphies](choregraphies.md).
