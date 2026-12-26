**Français** · [English](#english)

# Licence du modèle des commandes vocales

Les fichiers de ce dossier (`kws-v1.onnx`, `kws-v1.json`) sont le modèle des commandes vocales
de nabz : un petit réseau de neurones qui reconnaît une dizaine de mots-clés sur le lapin.

Ce modèle est publié sous la licence **Creative Commons Attribution - Pas d'utilisation
commerciale 4.0 International (CC BY-NC 4.0)** : <https://creativecommons.org/licenses/by-nc/4.0/deed.fr>.
Attribution : « modèle des commandes vocales de nabz (github.com/herve-checkfirst/pynab-rs) ».

Le reste du dépôt (le code) reste sous la licence GNU GPL version 3 (fichier `LICENSE` à la
racine). Seul ce modèle a une licence à part, à cause de ses données d'entraînement.

## Données d'entraînement

Le modèle a été entraîné uniquement sur des voix de synthèse et des bruits, sans aucune voix
réelle :

- les mots-clés prononcés par les 58 voix de synthèse fournies avec le modèle Coqui XTTS v2,
  dont la licence (Coqui Public Model License 1.0.0) interdit l'usage commercial ;
- les mêmes phrases rejouées dans une pièce et réenregistrées par le micro d'un Nabaztag ;
- comme bruits de fond, les sons du lapin et de ses services (ceux du dépôt) et le bruit de
  fond de ce micro.

Ce corpus est publié à part, sous la même licence CC BY-NC 4.0 : release
[corpus-voix-1](https://github.com/herve-checkfirst/pynab-rs/releases/tag/corpus-voix-1).

---

<a id="english"></a>
[Français](#licence-du-modèle-des-commandes-vocales) · **English**

# Voice command model licence

The files in this folder (`kws-v1.onnx`, `kws-v1.json`) are the nabz voice command model: a
small neural network that recognises about ten keywords on the rabbit.

This model is released under the **Creative Commons Attribution-NonCommercial 4.0
International (CC BY-NC 4.0)** licence: <https://creativecommons.org/licenses/by-nc/4.0/>.
Attribution: "nabz voice command model (github.com/herve-checkfirst/pynab-rs)".

The rest of the repository (the code) stays under the GNU GPL version 3 (`LICENSE` file at the
root). Only this model has a licence of its own, because of its training data.

## Training data

The model was trained only on synthetic voices and noise, with no real voice:

- the keywords spoken by the 58 synthetic voices that come with the Coqui XTTS v2 model, whose
  licence (Coqui Public Model License 1.0.0) forbids commercial use;
- the same phrases played back in a room and recorded again through a Nabaztag's microphone;
- as background noise, the sounds of the rabbit and its services (those of the repository) and
  that microphone's background noise.

This corpus is released separately, under the same CC BY-NC 4.0 licence: the
[corpus-voix-1](https://github.com/herve-checkfirst/pynab-rs/releases/tag/corpus-voix-1) release.
