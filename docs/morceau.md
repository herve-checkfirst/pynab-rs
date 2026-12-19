[English](en/morceau.md) · **Français**

# Quel est ce morceau ?

Le service « Quel est ce morceau ? », absent de pynab, reconnaît la musique qui passe près du
lapin : à la demande, il écoute pendant 10 secondes, puis dit le titre et l'artiste du morceau.
Il est **expérimental** et **désactivé par défaut**.

[Retour au sommaire](README.md)

## Ce qui part sur Internet

Le lapin n'envoie jamais le son. Il en calcule une **empreinte** (des pics de fréquences, quelques
kilo-octets), et c'est elle qui part chez **Shazam**, avec sa durée et l'heure : ni position, ni
fuseau horaire, ni identifiant du lapin. Le service de Shazam n'est pas officiel (c'est celui de
son application Android, comme le fait [SongRec](https://github.com/marin-m/SongRec)) : il peut
cesser de fonctionner, ou refuser les demandes, à tout moment.

Quand le lapin a une voix (ligne Messages), le titre et l'artiste reconnus passent aussi par votre
serveur de messages, qui les dit.

L'interface web ne charge aucune image chez un tiers : ni pochette, ni rien d'autre de Shazam ou
d'Apple (voir [L'historique](#lhistorique)).

## L'activer

Dans l'interface web, page **Services**, rubrique **Jeux et surprises**, ligne **Quel est ce
morceau ?** : l'interrupteur de la ligne. La ligne rappelle ce qui est envoyé à Shazam.

## Demander

Trois façons, une fois le service activé :

- le bouton **Quel est ce morceau ?** de la ligne : la réponse s'y affiche, en 20 secondes
  environ ;
- un **double appui** sur la tête du lapin ;
- **`/morceau`** au [bot Telegram](telegram.md) (ou le bouton « Quel est ce morceau ? ») : le bot
  répond « J'écoute pendant 10 secondes… », puis écrit le morceau, avec le lien vers sa page chez
  Shazam.

Le lapin n'écoute jamais en continu : seulement le temps d'une demande. Pendant l'écoute, comme
pour une [commande vocale](commandes-vocales.md), son nez est violet, il fait le son du début
d'écoute, puis celui de la fin ; le lecteur NFC fait une pause pendant l'enregistrement.

Le lapin n'écoute que s'il est au repos : endormi, ou en train de jouer quelque chose (la radio
d'un tag, un podcast…), il refuse. Pour reconnaître une musique, il faut donc qu'elle vienne d'un
autre appareil.

## La réponse

Avec une voix (lapin inscrit dans la ligne [Messages](messages.md)), il dit, dans sa langue :

- « C'est *titre*, de *artiste*. » ;
- « Je ne connais pas ce morceau. » quand Shazam ne le reconnaît pas (ou que le lapin n'a
  entendu que du silence) ;
- « Je n'arrive pas à joindre le service de reconnaissance des morceaux. » quand Internet ou
  Shazam ne répondent pas, ou que Shazam refuse les demandes trop nombreuses ;
- « Mon micro n'a rien enregistré. » quand l'enregistrement échoue.

Sans voix, il fait le son d'une commande vocale non comprise quand il ne trouve pas, et la
réponse s'affiche dans la ligne (et dans Telegram).

## L'historique

La ligne liste les **morceaux reconnus**, les plus récents d'abord : le titre, l'artiste, la
date, et le lien **Sur Shazam**. **Supprimer** retire un morceau, après confirmation. Le lapin
garde les 100 derniers.

La ligne ne charge **aucune image chez un tiers** : pas de pochette, car votre navigateur irait
la chercher chez Apple (qui possède Shazam), et lui donnerait votre adresse IP. Seul le lien
**Sur Shazam**, si vous le suivez, ouvre la page du morceau chez Shazam.

L'historique fait partie de la [sauvegarde](nabzctl.md) du lapin.

## Ce qu'il en coûte au lapin

Le calcul de l'empreinte prend quelques secondes au Pi Zero W, juste après l'écoute, et environ
3 Mo de mémoire le temps du calcul ; rien en dehors des demandes.

Le code du service est dans `nabz-rs/src/song/`, celui de la ligne dans
`nabz-rs/nabweb-rs/src/pages/songs.rs`, le calcul de l'empreinte dans
`nabz-rs/nabd-rs/src/signature.rs` (d'après SongRec, GPL-3.0), et le paquet `song_signature` de
nabd dans [PROTOCOL.md](../PROTOCOL.md).
