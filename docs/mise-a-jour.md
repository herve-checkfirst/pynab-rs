[English](en/mise-a-jour.md) · **Français**

# Les mises à jour

La page **Mise à jour** de l'interface web installe la dernière version publiée de nabz. Elle
remplace celle de pynab, qui mettait à jour des dépôts git sur le lapin : il n'y a plus ni git ni
Python sur le lapin, seulement des versions publiées, signées et vérifiées.

[Retour au sommaire](README.md)

## La page Mise à jour

Elle affiche :

- la « Version installée » ;
- la « Dernière version publiée », avec un badge « Nouvelle » ou « À jour » ;
- la date de la dernière vérification ;
- le « Journal de la dernière mise à jour », s'il y en a eu une.

La dernière version publiée est vérifiée au plus une fois par jour (toutes les dix minutes après
une erreur). **Vérifier maintenant** redemande tout de suite. Sans accès à Internet, la page le
dit : « Les versions publiées ne peuvent pas être lues. Pas de connexion à internet ? »

Dans le menu, un badge sur « Mise à jour » signale une nouvelle version, sur toutes les pages.

## Mettre à jour

1. Cliquez sur **Mettre à jour**.
2. La fenêtre « Mise à jour en cours » montre l'étape en cours, sur sept :
   1. recherche de la dernière version ;
   2. téléchargement ;
   3. vérification de la signature et des sommes ;
   4. sauvegarde de la version installée ;
   5. installation ;
   6. redémarrage des services ;
   7. version installée.
3. Pendant le redémarrage, la page affiche « Redémarrage du serveur web », puis se recharge
   d'elle-même : « Mise à jour terminée, rechargement de la page ».

Comptez quelques minutes. Le lapin reste branché pendant ce temps ; si le courant est coupé,
voir [Reprise après une coupure](#reprise-après-une-coupure).

La mise à jour remplace les programmes, l'interface, le modèle des commandes vocales et
nabz-wifi. Elle ne touche ni aux réglages (gardés dans la base), ni aux chorégraphies, ni aux
sons déjà sur le lapin, sauf les quelques sons ajoutés depuis l'installation (par exemple les
sons d'erreur de la météo, voir [Les sons ajoutés](sons.md)).

## Des versions signées

Chaque version publiée est signée par son auteur, sur son propre ordinateur. Le lapin vérifie
cette signature avec la clé publique **déjà installée** chez lui, jamais avec celle de
l'archive téléchargée : une archive modifiée en route, ou publiée par quelqu'un d'autre, est
refusée avant d'être déballée.

Le lapin vérifie ensuite :

- la somme de contrôle de l'archive, puis celle de chaque fichier qu'elle contient ;
- que l'archive ne contient rien qui puisse écrire ailleurs que prévu (lien, chemin absolu,
  `..`) ;
- que la version annoncée est bien celle de l'archive.

Les adresses de téléchargement sont toujours en HTTPS.

## Le retour arrière automatique

Avant d'installer, le lapin garde une copie de la version en place (les deux dernières copies
sont conservées, dans `/var/backups/`). Après l'installation, il redémarre ses services et les
surveille pendant 20 secondes : chaque service doit rester actif sans redémarrer en boucle, et
l'interface web doit répondre (sa page de connexion, ouverte même quand un mot de passe protège
l'interface).

Si quelque chose ne va pas, le lapin **revient tout seul** à la version d'avant. La page affiche
alors en rouge la dernière ligne du journal, de la forme « Échec à l'étape n : … ».

Le schéma de la base de données, lui, reste à jour : chaque version garde un schéma que la
précédente sait lire.

## Reprise après une coupure

Si le courant est coupé, ou le programme interrompu, au milieu d'une installation, le lapin le
sait (un témoin reste en place). Au démarrage suivant, avant de lancer ses services, il remet la
sauvegarde de la version d'avant. Il suffit ensuite de relancer la mise à jour.

## En ligne de commande

En SSH sur le lapin :

```sh
/opt/nabz/bin/nabz-upgrade verifier     # version installée et dernière publiée (sans root)
/opt/nabz/bin/nabz-upgrade installer    # la mise à jour (en root)
```

Le journal complet est dans `/var/lib/nabz/nabz-upgrade.log` (`/var/log/nabz-upgrade.log`
jusqu'à la 0.1.1). Une seule mise à jour tourne à la fois.

Par défaut, le lapin cherche les versions du dépôt public (github.com/herve-checkfirst/pynab-rs).
Une autre source, en HTTPS, se règle dans `/etc/nabz/upgrade.conf`, par une ligne
`releases_url=…` ; elle doit publier des versions signées par la même clé.

## La première version signée

Un lapin passé de pynab à nabz avant l'arrivée des versions signées doit installer la première
à la main ; les suivantes passent par la page. La marche à suivre est dans
[nabz-rs/README.md](../nabz-rs/README.md), « Première mise en place sur le lapin ».

Le détail technique (contenu de l'archive, publication et signature d'une version) est dans
[nabz-rs/README.md](../nabz-rs/README.md), « Publier une version, mettre à jour le lapin ».
