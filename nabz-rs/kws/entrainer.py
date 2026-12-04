"""Entraîne le modèle de mots-clés du lapin sur le jeu de `nabz-kws dataset`.

Usage : python entrainer.py DOSSIER_DU_JEU SORTIE.onnx [--epoques N]

Le jeu est écrit par `nabz-kws dataset` (voir README.md).

- Séparation par voix : les voix du test ne sont jamais vues à l'entraînement
  (le lapin entendra des voix nouvelles).
- La normalisation (moyenne et écart type des caractéristiques) est incluse
  dans le modèle exporté : le Rust lui donne les caractéristiques brutes.
- Affiche la précision par classe et la matrice de confusion du test.
"""

import argparse
import json
import random
from pathlib import Path

import numpy as np
import torch
from torch import nn


def separable(channels):
    return nn.Sequential(
        nn.Conv2d(channels, channels, 3, padding=1, groups=channels),
        nn.BatchNorm2d(channels),
        nn.ReLU(),
        nn.Conv2d(channels, channels, 1),
        nn.BatchNorm2d(channels),
        nn.ReLU(),
    )


class DsCnn(nn.Module):
    """DS-CNN : le classique des mots-clés sur microcontrôleur."""

    def __init__(self, classes, mean, std, channels=64):
        super().__init__()
        self.register_buffer("mean", torch.tensor(mean, dtype=torch.float32))
        self.register_buffer("std", torch.tensor(std, dtype=torch.float32))
        self.entree = nn.Sequential(
            nn.Conv2d(1, channels, (10, 4), stride=(2, 2), padding=(5, 1)),
            nn.BatchNorm2d(channels),
            nn.ReLU(),
        )
        self.blocs = nn.Sequential(*[separable(channels) for _ in range(4)])
        self.abandon = nn.Dropout(0.2)
        self.sortie = nn.Linear(channels, classes)

    def forward(self, x):
        """x : [lot, 1, trames, bandes], caractéristiques brutes."""
        x = (x - self.mean) / self.std
        x = self.blocs(self.entree(x))
        return self.sortie(self.abandon(x.mean(dim=(2, 3))))


def masque_temps_frequence(lot):
    """SpecAugment léger : une bande de fréquences et un intervalle de temps
    mis à la moyenne, pour ne pas dépendre d'un seul indice."""
    lot = lot.clone()
    for exemple in lot:
        f0 = random.randrange(0, exemple.shape[-1] - 6)
        exemple[..., f0 : f0 + random.randrange(1, 6)] = exemple.mean()
        t0 = random.randrange(0, exemple.shape[-2] - 15)
        exemple[..., t0 : t0 + random.randrange(1, 15), :] = exemple.mean()
    return lot


def main():
    arguments = argparse.ArgumentParser()
    arguments.add_argument("jeu", type=Path)
    arguments.add_argument("sortie", type=Path)
    arguments.add_argument("--epoques", type=int, default=30)
    arguments.add_argument("--voix-test", type=int, default=8)
    options = arguments.parse_args()
    torch.manual_seed(0)
    random.seed(0)
    torch.set_num_threads(3)

    x = np.load(options.jeu / "features.npy")
    y = np.load(options.jeu / "labels.npy")
    meta = json.loads((options.jeu / "meta.json").read_text())
    classes, voix = meta["classes"], np.array(meta["speakers"])
    noms = sorted(set(voix) - {"silence"})
    random.Random(1).shuffle(noms)
    test_voix = set(noms[: options.voix_test])
    # Le silence est réparti au hasard (pas de voix).
    au_hasard = np.random.default_rng(2).random(len(y)) < 0.15
    test = np.array(
        [
            v in test_voix or (v == "silence" and h)
            for v, h in zip(voix, au_hasard)
        ]
    )
    print(
        f"{len(y)} exemples, {len(classes)} classes ;"
        f" test : {test.sum()} ({len(test_voix)} voix)"
    )

    entrainement = ~test
    mean = float(x[entrainement].mean())
    std = float(x[entrainement].std())
    xt = torch.tensor(x[:, None, :, :])
    yt = torch.tensor(y)
    modele = DsCnn(len(classes), mean, std)
    optimiseur = torch.optim.AdamW(
        modele.parameters(), lr=3e-3, weight_decay=1e-3
    )
    planning = torch.optim.lr_scheduler.OneCycleLR(
        optimiseur,
        max_lr=3e-3,
        total_steps=options.epoques * (int(entrainement.sum()) // 64 + 1),
    )
    perte = nn.CrossEntropyLoss(label_smoothing=0.05)
    indices = np.flatnonzero(entrainement)
    for epoque in range(options.epoques):
        modele.train()
        np.random.shuffle(indices)
        total = 0.0
        for debut in range(0, len(indices), 64):
            lot = indices[debut : debut + 64]
            optimiseur.zero_grad()
            erreur = perte(modele(masque_temps_frequence(xt[lot])), yt[lot])
            erreur.backward()
            optimiseur.step()
            planning.step()
            total += float(erreur) * len(lot)
        precision = evaluer(modele, xt[test], yt[test], classes, detail=False)
        print(
            f"époque {epoque + 1} : perte {total / len(indices):.3f},"
            f" précision test {precision:.1%}",
            flush=True,
        )

    evaluer(modele, xt[test], yt[test], classes, detail=True)
    modele.eval()
    trames, bandes = x.shape[1], x.shape[2]
    torch.onnx.export(
        modele,
        torch.zeros(1, 1, trames, bandes),
        str(options.sortie),
        input_names=["features"],
        output_names=["scores"],
        opset_version=13,
    )
    classes_json = json.dumps({"classes": classes}, ensure_ascii=False)
    options.sortie.with_suffix(".json").write_text(classes_json)
    taille = options.sortie.stat().st_size // 1024
    print(f"modèle : {options.sortie} ({taille} Kio)")


@torch.no_grad()
def evaluer(modele, x, y, classes, detail):
    modele.eval()
    predictions = torch.cat(
        [modele(x[i : i + 256]).argmax(1) for i in range(0, len(x), 256)]
    )
    precision = float((predictions == y).float().mean())
    if detail:
        print("\nprécision par classe (test, voix jamais entendues) :")
        confusion = np.zeros((len(classes), len(classes)), dtype=int)
        for vrai, predit in zip(y.tolist(), predictions.tolist()):
            confusion[vrai, predit] += 1
        for i, nom in enumerate(classes):
            n = confusion[i].sum()
            if n:
                erreurs = ", ".join(
                    f"{classes[j]} {confusion[i, j]}"
                    for j in np.argsort(-confusion[i])
                    if j != i and confusion[i, j]
                )
                justes = confusion[i, i] / n
                print(f"  {nom:14} {justes:6.1%}  ({n})  {erreurs}")
    return precision


if __name__ == "__main__":
    main()
