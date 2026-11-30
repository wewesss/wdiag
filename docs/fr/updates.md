[Retour au README](../../README.fr.md) · [English](../en/updates.md)

# Mises à jour et langues

## Langues

L'anglais est compilé dans l'exe. Une autre langue est un fichier `lang/<code>.toml` validé, conservé dans `%LOCALAPPDATA%\Programs\wdiag\lang\`, choisi d'après la langue d'affichage de Windows (code exact comme `pt-BR`, puis `pt`) ou depuis le menu de la zone de notification. Il n'est lu que depuis ce cache local, donc aucune fenêtre n'attend jamais le réseau ; le cache est rafraîchi en arrière-plan quand le réglage réseau est activé. Chaque valeur est vérifiée (clé connue, mêmes marqueurs `%1`, 512 caractères au plus, aucun caractère de contrôle, fichier de 64 Ko au plus) et toute valeur qui échoue retombe sur l'anglais pour cette seule clé. Une traduction ne déclenche jamais de mise à jour. Pour en ajouter une : [lang/README.md](../../lang/README.md).

Sans le réglage réseau, il n'y a rien à télécharger : vous restez en anglais, sauf à copier vous-même un `lang/<code>.toml` dans ce dossier.

## Mises à jour

Jamais automatiques, jamais silencieuses. Réglage réseau activé, la vérification quotidienne compare le tag de version (`vX.Y.Z`) à la version en cours. S'il est plus récent, l'icône de notification reçoit un badge et le menu affiche « Update X.Y.Z available - Install ». Seul un clic télécharge `wdiag.exe` et `wdiag.exe.minisig`, et wdiag n'installe l'exe que si tout ceci est vrai :

- la signature [minisign](https://jedisct1.github.io/minisign/) se vérifie avec la clé publique compilée dans wdiag (`wdiag-release.pub`, clé `RWSuY+FhqylHUMWwwaoQDyN/CbdQheNjPJl/hTe9IRb3RKh2gl4rSXK7`), y compris la signature du commentaire de confiance ;
- ce commentaire de confiance signé contient `wdiag X.Y.Z`, égal au tag de version ;
- X.Y.Z est strictement supérieur à la version en cours.

L'exe téléchargé est alors lancé avec `--update`, qui réutilise le chemin de mise à jour de l'installeur (ancien watcher fermé, fichiers remplacés, Explorateur redémarré seulement si la DLL de hook a changé) et refuse lui-même d'installer une version inférieure ou égale à celle installée (le `DisplayVersion` de l'entrée Applications). Une ancienne version signée rejouée échoue aux deux contrôles.

## Procédure de publication

Mainteneur : compiler, puis signer et téléverser les deux fichiers dans la release GitHub `vX.Y.Z` :

```text
cargo build --release
minisign -Sm target\release\wdiag.exe -s wdiag-release.key -t "wdiag X.Y.Z"
```

puis joindre `target\release\wdiag.exe` et `target\release\wdiag.exe.minisig`. La clé secrète `wdiag-release.key` est protégée par mot de passe et ignorée par git.
