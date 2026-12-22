[Retour au README](../../README.fr.md) · [English](../en/usage.md)

# Utilisation

## Installation

Téléchargez `wdiag.exe` et double-cliquez dessus. Une confirmation native apparaît (aucun droit administrateur requis) avec une case à cocher, **décochée par défaut** : « Connect to GitHub for updates and translations » (voir [Réseau](./network.md)). Sur OK, wdiag s'installe pour l'utilisateur courant :

- il se copie dans `%LOCALAPPDATA%\Programs\wdiag\wdiag.exe` et écrit à côté la DLL de hook de l'Explorateur (embarquée dans l'exe) ;
- il enregistre le hook (un gestionnaire `ICopyHook`) sous `HKCU\Software\Classes`, une valeur `Run` pour que le watcher démarre à l'ouverture de session, et une entrée Applications (Paramètres > Applications) sous `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\wdiag` ;
- il supprime l'ancienne disposition (`%LOCALAPPDATA%\wdiag`) si elle existe ;
- il redémarre l'Explorateur via le Restart Manager (les fenêtres de dossiers ouvertes se rouvrent, les copies en cours sont interrompues) pour charger le hook, puis démarre le watcher. Si l'Explorateur ne peut pas redémarrer proprement, wdiag le dit et ne le tue jamais : redémarrez-le ou fermez la session.

Double-cliquer de nouveau sur `wdiag.exe` ne fait rien de nuisible : même version, il s'assure que le watcher tourne et affiche « wdiag is active » ; autre version, il met à jour (l'ancien watcher est fermé proprement, l'Explorateur ne redémarre que si la DLL de hook a dû changer).

## Désinstallation

Paramètres > Applications > wdiag > Désinstaller (ou `wdiag.exe --uninstall`, ou « Uninstall... » dans le menu de la zone de notification). Il arrête le watcher, supprime la valeur `Run`, l'entrée Applications, les clés du hook et les réglages (`HKCU\Software\wdiag`), redémarre l'Explorateur pour décharger la DLL, retente la suppression de la DLL de hook pendant quelques secondes, puis supprime le dossier d'installation une fois le processus terminé.

Un processus qui a encore la DLL de hook chargée bloque sa suppression. wdiag le dit alors et enregistre une commande `HKCU\...\RunOnce` à usage unique (`conhost.exe --headless cmd.exe /c rmdir /s /q "<dossier d'installation>"`) qui supprime le dossier à votre prochaine ouverture de session. Aucun droit administrateur n'est en jeu.

## Ce que vous voyez

Quand un déplacement, une copie, un renommage ou une suppression tombe sur « Dossier en cours d'utilisation » pour un dossier tenu par un autre processus, wdiag masque la boîte de dialogue Windows et affiche sa propre fenêtre :

- les détenteurs (processus, ligne de commande, parent, raison : dossier ouvert, fichier ouvert, module chargé). Clic droit sur une ligne, Maj+F10 ou la touche Applications : copier le PID, copier la ligne de commande, copier le chemin, ouvrir l'emplacement du fichier, ouvrir le Gestionnaire des tâches (il s'ouvre seulement ; Windows ne peut pas présélectionner un PID).
- « End and retry » termine les processus cochés et réessaie. La boîte Windows revient pour sa propre progression, et wdiag devient un petit panneau accroché dessous (« <exe> (PID n) ended », « Operation in progress », puis « Done » pendant 2 s). Si l'élément est de nouveau bloqué, la fenêtre complète revient avec une liste à jour. « Close » est toujours là.
- « Try again », « Cancel » et « Show Windows dialog » agissent sur la boîte d'origine.
- Les processus que wdiag ne peut ni inspecter ni terminer sans droits administrateur sont signalés. « Scan as administrator » et « End as administrator » lancent un assistant via l'invite UAC standard, uniquement quand vous cliquez ; rien ne reste élevé.

## Icône de notification

Le watcher affiche une petite icône dans la zone de notification (ajoutée de nouveau automatiquement quand l'Explorateur redémarre). Clic droit ou clic dessus :

- en-tête « wdiag <version> - active » ;
- « Update X.Y.Z available - Install » (seulement quand une mise à jour signée a été trouvée ; l'icône porte alors un badge) ;
- « Check for updates » (nécessite le réglage réseau activé) ;
- « Language » : Auto, English, et chaque langue déjà présente dans le cache local ;
- « Connect to GitHub » (élément à cocher) : le réglage réseau ;
- « GitHub - project page », « Report a problem » (ouvre un nouveau ticket), « About » ;
- « Uninstall... » (la désinstallation normale, avec sa confirmation) et « Quit » (arrête le watcher jusqu'à votre prochaine ouverture de session, et le dit).

Rien n'interroge en boucle : le menu et les vérifications sont pilotés par les événements.

## Options

```text
wdiag.exe                         install, update or confirm it is active (watcher when run from the install folder)
wdiag.exe --uninstall [--quiet]
wdiag.exe --hook-status           installed: <dll path> (exit 0) or not installed (exit 1)
wdiag.exe --watch                 run the watcher without installing
```

- `--quiet` : aucune boîte de dialogue (les réponses sont affichées dans la console). Utilisé par `QuietUninstallString`.
- `--update` : installe cet exe par-dessus celui installé si (et seulement si) sa version est strictement supérieure à celle installée. Lancé par « Install » de la zone de notification après la vérification de signature.
- `--only-name-prefix <p>` : le watcher ignore chaque tuile de dialogue dont le nom d'élément ne commence pas par `<p>`.
- Options de test et de diagnostic, pas pour un usage normal : `--no-explorer-restart` (saute l'étape du Restart Manager), `--install-root <dir>` (dossier d'installation ; donne aussi au watcher son propre nom d'instance unique), `--reg-root <sous-clé HKCU>` (arborescence de registre utilisée à la place des vraies clés `Run`, `Uninstall` et `Classes`), `--test-hint-dir <dir>` (dossier supplémentaire où chercher l'élément, toujours vérifié par le nom et la date de création), `--update-base-url <url>` et `--lang-base-url <url>` (remplacent les hôtes GitHub pour que les tests parlent à un serveur local ; `http` simple n'est accepté qu'avec elles), `--update-pubkey <file>` (vérifie les mises à jour avec une autre clé publique minisign ; la clé embarquée est celle par défaut), `--test-log <file>` (ajoute les événements de la zone de notification et de la mise à jour dans un fichier).
- Rôles internes : `--ui ...` (fenêtre, lancée par le watcher), `--elevated-kill <pid>:<creation FILETIME>...`, `--elevated-scan <path> --reply <hwnd hex>` et `--elevated-find <hex query> --reply <hwnd hex>` (assistants lancés par la fenêtre via UAC). L'assistant de terminaison revérifie le PID et l'heure de création et refuse `explorer`, `System`, `smss`, `csrss`, `wininit`, `winlogon`, `services`, `lsass`, `svchost` et les PID 0 et 4. L'assistant d'analyse envoie son résultat à la fenêtre par `WM_COPYDATA` (texte versionné, 2 Mio au plus) puis se termine.

## Limites

- Le hook ne couvre que les dossiers (`Directory`). Un fichier seul est retrouvé parmi les fichiers que les processus tiennent ouverts, puis vérifié avec la taille, la date et le dossier source affichés par Windows. Si son détenteur n'est pas inspectable, wdiag s'ouvre sans le chemin et « Scan as administrator » le trouve.
- Les processus lancés en administrateur (ou protégés) ne sont pas inspectables sans droits administrateur. Un détenteur parmi eux reste masqué tant que vous ne cliquez pas sur « Analyser en administrateur » ; les processus système protégés restent masqués même alors.
- L'Explorateur lit la liste des hooks de copie une fois par processus, donc la première installation le redémarre. Sans le hook, wdiag continue de fonctionner grâce à la résolution par nom et par date.
- Le panneau affiche « Done » quand la tuile Windows a disparu et que le dossier source n'existe plus, et « Cancelled » quand la tuile a disparu et que la source est toujours là. Une copie laisse sa source en place, donc une copie est signalée « Done » dès que la tuile a disparu.
