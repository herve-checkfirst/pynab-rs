[English](en/tags-nfc.md) · **Français**

# Les tags NFC

Un tag NFC posé sur le nez du lapin déclenche une action : dire la météo, lancer une radio, jouer
une chorégraphie, endormir le lapin… Le tag porte le numéro de son application, une image et
parfois une donnée (par exemple le mode d'extinction). On le configure dans la page **NFC** de
l'interface web.

[Retour au sommaire](README.md)

## Configurer un tag

1. Page **NFC**, cliquez sur **Configurer un tag**, puis posez le tag sous le nez du lapin quand
   il devient rouge.
2. La page affiche la technologie du tag, son identifiant (UID) et son état.
3. Choisissez l'image et l'application, puis les réglages de l'application s'il y en a.
4. Cliquez sur **Écrire le tag** et reposez le tag sous le nez rouge, jusqu'au message de
   confirmation.

Un tag qui vient d'être écrit n'est pas vu comme un nouveau tag : son action ne se déclenche pas
pendant qu'on le configure. Retirez-le, puis reposez-le pour l'essayer.

Un tag dont la cible manque (radio sans flux, webhook sans URL, chorégraphie non enregistrée,
podcast retiré ou sans épisode) joue le son d'échec, quelle que soit son application.

## Les applications ajoutées par nabz

En plus de celles de pynab :

| Application | Ce que fait le tag | Réglage |
|---|---|---|
| Chorégraphie | Joue une chorégraphie enregistrée (voir [Chorégraphies](choregraphies.md)). | La chorégraphie |
| Éteindre le lapin | Éteint ou redémarre le lapin, proprement. | « Éteindre » ou « Redémarrer » |
| Podcast | Joue le dernier épisode d'un podcast (voir [Podcasts](podcasts.md)). | Le podcast |

Le tag « Éteindre le lapin » fait la même chose que les boutons de la page Information système
ou qu'un triple clic sur le bouton de la tête. Il n'est pas suivi dans la minute qui suit le
démarrage du programme des services (au démarrage du lapin, ou après une mise à jour) : un tag oublié sur le nez ne l'éteint pas, ni ne le fait redémarrer en
boucle. Attendez au moins dix secondes après l'extinction avant de débrancher le lapin.

## Les livres interactifs

Un tag de l'application « Livres interactifs », posé sur le nez, fait lire au lapin le livre
choisi, chapitre après chapitre. Le lapin retient où il en est (signet) : un livre laissé avant
la fin reprend, la fois suivante, au début du chapitre où on l'a laissé. Il l'annonce par
l'introduction « signet » de pynab, un son qui n'existe qu'en français (à défaut, l'introduction
habituelle). Pour repartir du premier chapitre, appuyez sur le bouton de la tête pendant cette
annonce. Un livre lu jusqu'au bout reprend du début la fois suivante, de même qu'un livre laissé
dans son premier chapitre (aucun signet n'est gardé au chapitre 1) ou un livre qui a changé
depuis (un signet au-delà de son dernier chapitre est oublié). Le signet est gardé par livre et
par voix.

## Les tags que l'on ne peut pas écrire

Certains tags ne s'écrivent pas : verrouillés, en lecture seule, ou d'un modèle que le lapin sait
reconnaître mais pas écrire. La page l'indique dans leur état : « Ne peut pas être écrit ». Le
lapin peut alors **les retenir lui-même**, par leur identifiant :

1. Lisez le tag comme d'habitude : la page explique qu'il ne peut pas être écrit, et montre tout
   de même l'image et l'application.
2. Choisissez l'application et ses réglages.
3. Cliquez sur **Retenir sur le lapin**. Il n'est pas besoin de reposer le tag.

À chaque fois que le lapin voit ce tag, il agit comme si le tag portait cette application. Le
bouton **Retenir sur le lapin** sert aussi pour un tag inscriptible que l'on préfère ne pas
écrire ; ce que le lapin retient passe alors avant ce que le tag contient. La page affiche
« Retenu par le lapin » dans l'état d'un tel tag, et le bouton **Oublier** l'efface. Le lapin
voit le tag retenu de la même façon quand on le pose et quand on le retire.

Le lapin retient 200 tags au plus. Ils sont gardés dans
`/opt/nabz/donnees/nabtags/etat/tags.json`, avec les autres données du lapin, que les mises à
jour ne touchent pas (sauf, une fois, le
[déménagement des données](mise-a-jour.md#le-déménagement-des-données) qui suit la 0.1.3) ; un
tag retenu ne marche que sur ce lapin-là.

Le détail technique est dans la crate `nabz-rs/nabtags` et dans [PROTOCOL.md](../PROTOCOL.md)
(paquets `rfid_event`, champ `remembered`).
