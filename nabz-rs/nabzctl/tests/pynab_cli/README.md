# Fichiers de paquets de pynab_cli

Les 22 fichiers `*.json` de ce dossier sont les fichiers d'exemple du dossier `json/` de
[pynab_cli](https://github.com/f-laurens/pynab_cli) (F. Laurens), copiés tels quels : un paquet
JSON du protocole de nabd par ligne, que `nabaztag -c FICHIER` envoie. pynab_cli est publié sous
la licence GNU GPL version 3, la même que ce dépôt, ce qui permet de les reprendre ici avec cette
mention de leur origine.

Ils servent de jeu d'essai, lus par deux tests :

- `fichiers_de_pynab_cli` de `nabzctl/src/main.rs` : `nabzctl send` les accepte tels quels ;
- `fichiers_de_pynab_cli` de `nabd-rs/src/nabd.rs` : rejoués contre un nabd-rs de test, avec
  les sons et chorégraphies du dépôt (`donnees/`), chaque son et chorégraphie cité existe, chaque
  paquet reçoit sa réponse, et aucune ne signale d'échec (hors les sons, que le matériel de test
  ne joue pas) ; `ears.json` laisse les oreilles où il les met.

Ne pas les modifier : ce sont des fichiers réels d'utilisateurs de pynab.

`reboot.json` et `shutdown.json` redémarrent ou éteignent le lapin : dans les tests, nabd-rs n'a
pas le droit de lancer `/sbin/reboot` ni `/sbin/halt` (voir `Hardware::for_tests`).
