<p align="center"><img src=".github/assets/logo.png" alt="" width="56" height="56"></p>

<h1 align="center">wdiag</h1>

<p align="center">
  <a href="https://github.com/wewesss/wdiag/releases"><img src="https://img.shields.io/github/v/release/wewesss/wdiag" alt="Dernière version"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="Licence : MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4" alt="Plateforme : Windows 10/11">
  <img src="https://img.shields.io/badge/written%20in-Rust-orange" alt="Écrit en Rust">
  <img src="https://img.shields.io/badge/no-admin%20rights-brightgreen" alt="Sans droits administrateur">
</p>

<p align="center">
  <a href="https://www.youtube.com/@wewesss14"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/youtube-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/youtube-light.svg"><img alt="youtube" src=".github/assets/social/youtube-dark.svg"></picture></a>
  <a href="https://www.twitch.tv/wewesss14"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/twitch-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/twitch-light.svg"><img alt="twitch" src=".github/assets/social/twitch-dark.svg"></picture></a>
  <a href="https://discord.com/invite/B6Z5VbA5wd"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/discord-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/discord-light.svg"><img alt="discord" src=".github/assets/social/discord-dark.svg"></picture></a>
  <a href="https://miralabs.tech"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/website-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/website-light.svg"><img alt="website" src=".github/assets/social/website-dark.svg"></picture></a>
  <a href="https://github.com/sponsors/wewesss"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/github_sponsors-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/github_sponsors-light.svg"><img alt="github_sponsors" src=".github/assets/social/github_sponsors-dark.svg"></picture></a>
  <a href="https://opencollective.com/miralabs-tech"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/open_collective-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/open_collective-light.svg"><img alt="open_collective" src=".github/assets/social/open_collective-dark.svg"></picture></a>
</p>

> « Remplace la boîte « Dossier en cours d'utilisation » de Windows par une boîte qui nomme le processus qui retient votre fichier. »

**Built out of frustration. Designed to be forgotten.**

📖 [English](./README.md) · Français

[Utilisation](./docs/fr/usage.md) · [Réseau et confidentialité](./docs/fr/network.md) · [Mises à jour et langues](./docs/fr/updates.md) · [Développement](./docs/fr/development.md)

---

<table>
  <tr>
    <td align="center"><img src="docs/assets/before.gif" alt="Avant" width="100%"><br><sub>Avant : un programme l'a ouvert. Lequel ? Réessayer et deviner.</sub></td>
    <td align="center"><img src="docs/assets/after.gif" alt="Après" width="100%"><br><sub>Après : wdiag le nomme et le termine en un clic.</sub></td>
  </tr>
</table>

## 🧠 Qu'est-ce que wdiag ?

La fonction de Windows que Microsoft a oublié de terminer en 1998. Vous déplacez un dossier, Windows répond *« un programme l'a ouvert »*, sans jamais dire lequel. wdiag répond à cette question, puis se fait oublier.

Du Win32 natif, écrit en Rust : un exe d'environ 0,5 Mo, sans runtime, sans télémétrie, réseau coupé par défaut.

> Parce qu'identifier un fichier verrouillé ne devrait pas demander une putain d'enquête.

---

## 🚀 Démarrage rapide

1. Téléchargez `wdiag.exe` depuis la [dernière version](https://github.com/wewesss/wdiag/releases/latest).
2. Double-cliquez dessus et validez **OK**. Aucun droit administrateur ; la case GitHub reste **décochée** sauf si vous la cochez.
3. Oubliez-le. La prochaine fois qu'un dossier est « en cours d'utilisation », wdiag montre qui le retient.

→ Tous les détails : [`docs/fr/usage.md`](./docs/fr/usage.md)

---

## ✨ Fonctionnalités

- **Nomme le coupable** : processus, ligne de commande, parent, et la raison (dossier ouvert, fichier ouvert, module chargé).
- **Terminer et réessayer** en un clic ; la boîte de Windows affiche ensuite sa propre progression sous un petit panneau ancré.
- **Clic droit sur une ligne** : copier le PID, la ligne de commande ou le chemin, ouvrir l'emplacement, ouvrir le Gestionnaire des tâches.
- **Processus élevés** : « Analyser en administrateur » et « Terminer en administrateur » passent par l'UAC uniquement quand vous cliquez ; rien ne reste élevé.
- **Icône de notification** : langue, connexion à GitHub, mises à jour signées, désinstallation, quitter.
- **Mises à jour signées, jamais automatiques** : signature minisign vérifiée avec une clé intégrée à l'exe, anti-retour en arrière. → [`docs/fr/updates.md`](./docs/fr/updates.md)

---

## 🔒 Réseau et confidentialité

| Réglage | Ce qui se passe |
|---|---|
| **Désactivé** (par défaut) | Aucune connexion, jamais. WinHTTP n'est même pas chargé. |
| Activé | Au plus une fois par 24 h : le numéro de la dernière version et les fichiers de traduction sur GitHub. `User-Agent: wdiag/<version>`, rien d'autre sur vous. |

→ Chaque requête, détaillée : [`docs/fr/network.md`](./docs/fr/network.md)

---

## 📊 Ce que ça coûte

| | Mesuré |
|---|---|
| Fichier | 531 456 octets (DLL de hook, icônes et vérification de signature inclus) |
| Veilleur au repos | ~1,3 Mio de mémoire privée, 144 handles, 3 threads, 0,02 s de CPU |
| Hook de l'Explorateur | DLL de 4 Ko, `no_std`, ne bloque jamais plus de 50 ms |
| Droits | rien sous `HKLM`, aucun droit admin pour installer, mettre à jour ou retirer |

---

## 🗑️ Désinstallation

Paramètres > Applications > wdiag > Désinstaller, ou `wdiag.exe --uninstall`, ou **Uninstall...** dans le menu de l'icône.

---

## ⚠️ Limites connues

- Le hook de l'Explorateur couvre les **dossiers** seulement ; un fichier seul est retrouvé parmi les fichiers que les processus tiennent ouverts, puis vérifié avec la taille, la date et le dossier source affichés par Windows. Si son détenteur n'est pas inspectable sans droits administrateur et qu'aucune fenêtre de l'Explorateur n'affiche son dossier, la boîte de Windows reste.
- Les processus lancés en administrateur restent masqués tant que vous ne cliquez pas sur **Analyser en administrateur**.

→ La liste complète : [`docs/fr/usage.md#limites`](./docs/fr/usage.md#limites)

---

## 🛠️ Compilation et tests

```sh
cargo build --release      # target\release\wdiag.exe, DLL de hook intégrée
cargo test -p wdiag        # tests unitaires
powershell -NoProfile -ExecutionPolicy Bypass -File tools\e2e\run.ps1   # 17 scénarios de bout en bout
```

→ [`docs/fr/development.md`](./docs/fr/development.md) · [`docs/fr/feasibility.md`](./docs/fr/feasibility.md)

---

## ❤️ Soutenir

wdiag est libre et gratuit. S'il vous a évité une enquête, vous pouvez le soutenir sur [GitHub Sponsors](https://github.com/sponsors/wewesss) ou [Open Collective](https://opencollective.com/miralabs-tech). Une étoile ou un [ticket](https://github.com/wewesss/wdiag/issues) aide aussi.

---

## 📜 Licence

[MIT](./LICENSE).
