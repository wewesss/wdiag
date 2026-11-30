[← README](../../README.fr.md) · [English](../en/feasibility.md)

# Faisabilité — Spike A : capture du dialogue « Dossier en cours d'utilisation »

Sonde : [tools/spike-a/spike-a.ps1](../../tools/spike-a/spike-a.ps1) (Windows PowerShell 5.1, `System.Windows.Automation`).

## Run 1 — mode `auto` (2026-11-29)

- Machine : Windows 11 Professionnel, build 10.0.26300, UI `fr-FR`.
- Verrou : un `powershell.exe` dont le répertoire courant est `src\wdiag-test-lock`.
- Déclencheur : `Shell.Application.NameSpace(dst).MoveHere(src\wdiag-test-lock, 0)` lancé dans un processus `powershell.exe` séparé. Le dialogue vit donc dans **ce processus**, pas dans `explorer.exe`.

Résultat (`summary.json`) :

| Mesure | Valeur |
|---|---|
| Dialogue trouvé | oui, classe `OperationStatusWindow`, titre « Dossier en cours d'utilisation » |
| Délai lancement → dialogue | 2065 ms (inclut le démarrage de PowerShell, sondage UIA toutes les 100 ms) |
| Chemin complet dans l'arbre UIA | **non** |
| Chemin du dossier parent dans l'arbre | **non** |
| Nom de base dans l'arbre | oui (`eltItemName`) |
| Verrou levé puis `Recommencer` via `InvokePattern` | oui, dossier déplacé dans les 5 s |

Arbre UIA capturé :

```text
Window   "Dossier en cours d'utilisation"  class=OperationStatusWindow  patterns=[Window,Transform]
  Pane   class=OperationTileHost
    Button "Moins de détails"              aid=eltDisplayModeBtn
    Group  "Déplacement d'un élément de src vers dst - 0% terminé"  aid=eltTile1  class=OperationTileDialog
      Text "Cette action ne peut pas être réalisée car le dossier ou l'un des fichiers est ouvert dans un autre programme. …"  aid=eltInterruptDescription
      Text "wdiag-test-lock"         aid=eltItemName
      Text "Date de création : 29/11/2026 12:49" aid=eltItemProps
      Button "Recommencer"  aid=eltInterruptRetryBtn   class=InterruptResponseButton3d  patterns=[Invoke]
      Button "Annuler"      aid=eltInterruptCancelBtn  class=InterruptResponseButton3d  patterns=[Invoke]
```

## Ce que ça établit

1. **La détection ne dépend pas de la langue.** Les `AutomationId` (`eltInterruptRetryBtn`, `eltInterruptCancelBtn`, `eltItemName`, `eltInterruptDescription`) et la classe `OperationStatusWindow` sont des identifiants internes. Ils restent à confirmer en anglais et sur Windows 10.
2. **Le pilotage du dialogue original fonctionne** : `Recommencer` et `Annuler` exposent `InvokePattern`, sans clic par coordonnées. La boucle « lever le verrou → Recommencer → opération terminée » est démontrée.
3. **Le chemin absolu n'est pas exposé.** Le dialogue donne le nom de base et les *noms d'affichage* des dossiers source et destination (« de src vers dst »), pas des chemins. Le risque principal du cadrage (§4.2) est confirmé.

## Piège constaté (2026-11-29)

- Explorer **réutilise** une même fenêtre `OperationStatusWindow` : elle existe avant l'opération, et une seule fenêtre peut contenir plusieurs blocs (`OperationTileDialog`), un par opération.
- Un script de capture a pris le premier dialogue « Dossier en cours d'utilisation » ouvert. C'était une vraie opération de l'utilisateur sur un autre dossier, et le script y a déclenché « Recommencer ».
- Règle : n'agir que sur le **bloc** dont `eltItemName` et `eltItemProps` (date de création) correspondent à la cible vérifiée. Sinon, ne rien déclencher. Les dossiers de test portent `test` dans leur nom (`wdiag-test-lock-<horodatage>`).
- La sonde corrigée applique cette règle. Run 2 en mode `auto` : bloc de test trouvé (1 bloc dans la fenêtre), « Recommencer » déclenché sur ce bloc seul, dossier déplacé.

## Run 3 — mode `manual`, glisser-déposer dans Explorer (2026-11-29)

- Dialogue hébergé par `explorer.exe`, même fenêtre réutilisée, même arbre et mêmes `AutomationId` qu'en mode `auto`.
- Bloc de test reconnu par nom et date de création. Verrou levé, puis « Recommencer » déclenché par UIA : dossier déplacé dans `work-…\` (constaté sur disque). Le `moved_after_retry: false` du résumé vient de la sonde, qui ne vérifiait que `dst\`.
- Le titre du bloc donne les noms d'affichage source et destination (« de src vers work-20261129-125912 »), toujours sans chemin complet.

## Spike B — qui tient le dossier (2026-11-29)

Outil : [tools/spike-b](../../tools/spike-b) (`wdiag-scan <chemin> [--json]`, Rust + `windows-sys` 0.59, release de 158 Kio). Verrous de test : [tools/spike-b/make-locks.ps1](../../tools/spike-b/make-locks.ps1).

Méthode :
- `NtQuerySystemInformation(SystemExtendedHandleInformation)` pour l'inventaire des handles. Le type « File » est retrouvé en ouvrant un handle de l'outil sur lui-même.
- `DuplicateHandle` sans `DUPLICATE_CLOSE_SOURCE`, puis `GetFileType == DISK` avant `GetFinalPathNameByHandleW` (les pipes sont écartés et ne figent rien), et comparaison par composants de chemin.
- Les modules sont lus par Toolhelp.
- La ligne de commande vient de `NtQueryInformationProcess(ProcessCommandLineInformation)`.

| Cas de test | PID attendu | Trouvé | Motif |
|---|---|---|---|
| Répertoire courant d'un `powershell.exe` | 49728 | oui | `handle:dir` |
| Fichier ouvert sans partage DELETE | 97984 | oui | `handle:file` |
| Exécutable lancé depuis le dossier | 75656 | oui | `module` |

- Scan complet en 0,85 à 1,06 s (inventaire 50 ms, handles 0,5 à 0,7 s, modules 0,3 s), sans élévation.
- **Limite** : les processus élevés ou protégés ne sont pas inspectables sans droits admin. Un détenteur parmi eux resterait invisible.
- Le répertoire courant apparaît comme un handle de dossier ordinaire : pas besoin de lire le PEB pour le détecter.

## Pistes pour le chemin (à tester, Spike A')

- **ICopyHook** (extension shell documentée, `HKCU\Software\Classes\Directory\shellex\CopyHookHandlers`) : Explorer l'appelle avant tout déplacement, copie, renommage ou suppression de **dossier**, avec le chemin source complet. Il ne couvre pas les fichiers seuls. C'est une DLL chargée dans Explorer par le mécanisme officiel, pas une injection. Il faut vérifier qu'elle est encore appelée sur Windows 11 (build 26300) et par la nouvelle interface de copie.
- **Contexte de la fenêtre Explorer** (`IShellWindows`, dossier courant de la fenêtre propriétaire) combiné au nom de base et au nom d'affichage du dossier source, avec vérification d'existence. Ambigu pour un glisser-déposer entre fenêtres et pour les opérations multiples.
- **Inventaire des handles** filtré sur le nom de base : retrouver les handles de répertoire dont le dernier composant est `eltItemName`. Ça donne des candidats, jamais une preuve.

## Reste à mesurer

- Interface en anglais et Windows 10.
- Mise à l'échelle différente de 100 %.
- Le redémarrage réel d'Explorer par le Restart Manager.
- Les parcours UAC (« Terminer en administrateur », « Analyser en administrateur »).
- Une opération longue sous le panneau.
- La vraie barre des tâches, un vrai `TaskbarCreated` et les vrais points d'accès GitHub.

## MVP remplacement (2026-11-29)

Code : [app](../../app) (Rust, `windows` 0.62.2 et `windows-registry` 0.6.1 pour COM, UIA, Win32 et le scan ; plus aucune autre dépendance de binding). Test : [tools/e2e/run.ps1](../../tools/e2e/run.ps1).

Constats :
- **UIA ne lit pas une fenêtre masquée.** Après `SW_HIDE` sur l'`OperationStatusWindow`, `FindAll` ne renvoie plus aucun bloc. Pour re-vérifier le bloc, invoquer Recommencer/Annuler ou contrôler après un crash, le programme réaffiche brièvement l'original (`SW_SHOWNA`, sous sa propre fenêtre), lit l'arbre, puis le remasque s'il reste bloqué.
- **Détection par événements** : `SetWinEventHook` sur `EVENT_OBJECT_CREATE`, `SHOW`, `REORDER` et `NAMECHANGE`, filtré sur la classe de la fenêtre racine. Le bloc apparu dans la fenêtre du processus de test est vu sans sondage. Cas fenêtre réutilisée par `explorer.exe` : non mesuré.
- **Chemin** : dossiers des fenêtres Explorer ouvertes (`IShellWindows`, `LocationURL`), gardés si le nom d'affichage du dossier figure dans le titre du bloc (« de X vers Y », « de X », « from X to Y ») et si la date de création (minute) correspond. Un seul candidat vérifié, sinon l'original reste. Les tests utilisent `--test-hint-dir`.
- **Date du bloc arrondie par Explorer.** Mesuré sur des dossiers dont la date de création est fixée à `12:30:ss.fff` : `ss` jusqu'à 58,0 s affiche `12:30`, dès 58,5 s affiche `12:31`. Le bloc montre donc la minute de (création + environ 1,5 s). Le programme accepte la minute de la création et celle de création + 2 s. Sans cela, un dossier créé dans les deux dernières secondes d'une minute n'était jamais résolu (original laissé en place, test e2e intermittent). Le test e2e crée le dossier du scénario 4 à `hh:mm:59,5` pour couvrir ce cas.
- **Fenêtre native** : classes `WdiagDialog`. Le sous-système UIA géré de PowerShell 5.1 ne propose aucun proxy pour les contrôles Win32 classiques (même `winver.exe` apparaît en `Pane` sans motif) : le test pilote donc notre fenêtre par messages Win32 (`LVM_*`, `BM_CLICK`) et garde UIA pour le dialogue original.

Mesures (run `tools/e2e/run.ps1`, exit 0, 4 scénarios sur 4) :

| Mesure | Valeur |
|---|---|
| Lancement du déclencheur → fenêtre `WdiagDialog` | 2,4 s (inclut le démarrage de PowerShell) |
| Original masqué quand notre fenêtre est là | oui |
| Ligne du verrou : motif | « répertoire ouvert » |
| Terminer et réessayer → dossier déplacé, verrou et UI terminés | oui, moins de 10 s |
| UI tué → original visible de nouveau | 145 à 178 ms |
| Élément sans le préfixe `wdiag-test-` | aucune fenêtre, original visible |
| Recommencer avec le verrou encore tenu → liste rafraîchie, puis Annuler | oui |
| Veilleur au repos (30 s) | 2,9 Mio privés, 202 handles, 7 threads, 0,27 s CPU cumulés (démarrage et scénarios compris) |
| Binaire release | 322 048 octets |

Non vérifié : dialogue hébergé par `explorer.exe`, anglais, Windows 10, DPI différent de 100 %, premier plan réellement obtenu.

## ICopyHook (2026-11-29)

Code : [hook](../../hook) (`wdiag_hook.dll`, `#![no_std]`, aucune dépendance : COM et les deux imports `user32`/`kernel32` écrits à la main), récepteur dans [app/src/copyhook.rs](../../app/src/copyhook.rs), installation dans [app/src/install.rs](../../app/src/install.rs). Test : scénario `hook-exact-path` de [tools/e2e/run.ps1](../../tools/e2e/run.ps1).

Constats :
- **Interface** : `ICopyHookW`, IID `000214FC-0000-0000-C000-000000000046` (définition de la crate `windows` 0.62.2), méthode unique `CopyCallback(hwnd, wFunc, wFlags, pszSrcFile, dwSrcAttribs, pszDestFile, dwDestAttribs) -> UINT`. Le hook répond toujours `IDYES` (6) et ne fait qu'envoyer un `WM_COPYDATA` (50 ms au plus, `SMTO_ABORTIFHUNG | SMTO_BLOCK`) à la fenêtre message-only `WdiagWatcher` si elle existe.
- **Appelé sur Windows 11 build 26300** : un `powershell.exe` déclencheur lançant `Shell.Application.NameSpace(dst).MoveHere(dossier, 0)` charge `wdiag_hook.dll` (chemin `%LOCALAPPDATA%\wdiag\wdiag_hook.dll`) et le hook reçoit le chemin source complet. Le dialogue « Dossier en cours d'utilisation » est hébergé par ce même processus : le PID de l'hôte du hook égale le PID de la fenêtre du dialogue, ce qui sert de clé d'appariement.
- **Chemin exact mesuré** : deux dossiers `wdiag-test-homonym-<horodatage>` de même nom et de même minute de création, dans deux dossiers parents, un seul verrouillé et déplacé. Sans `--test-hint-dir` et sans fenêtre Explorer ouverte, `resolve` ne peut pas trancher ; avec le hook la fenêtre affiche le chemin du dossier verrouillé, l'autre homonyme est écarté. Lancement du déclencheur → fenêtre : 2,1 à 2,4 s (4 runs).
- **Verrou de l'installation** : une DLL chargée ne peut pas être écrasée. `--install-hook` réutilise le fichier s'il est identique, sinon écrit `wdiag_hook.<n>.dll` et pointe le registre dessus.
- **Explorer et le redémarrage** : mesuré sur des processus `explorer.exe` de fabrique de fenêtres (`/factory,{…} -Embedding`, lancés par `Start-Process explorer.exe <dossier>`), opération `Folder.MoveHere(dossier, 20)` exécutée dans ce processus.
  - Hook enregistré avant le démarrage du processus : la DLL est chargée à la première opération sur un dossier.
  - Hook enregistré après une première opération du processus : la DLL n'est **pas** chargée par la deuxième opération, ni par une troisième 8 s plus tard (2 essais).
  - Conclusion : Explorer lit la liste des copy hooks une fois par processus. Un `explorer.exe` déjà actif et ayant déjà fait une opération sur un dossier ne prend pas le hook sans redémarrage. Le shell principal (PID 9064, actif depuis le 21/11) n'a pas été touché : c'est une déduction, non une mesure sur lui.
  - Le processus de fabrique garde la DLL chargée jusqu'à sa sortie (environ 1 minute d'inactivité) même après `--uninstall-hook`.
- **Taille (état actuel, remplace les mesures du premier jet : `windows-sys`, CRT statique, `panic` en déroulement)** : `wdiag_hook.dll` fait **4 096 octets** : `#![no_std]`, pas d'allocateur, pas de CRT, `panic = "abort"` (profil `release` commun) et un gestionnaire de panique qui appelle une fonction jamais définie, de sorte que tout chemin de panique restant casse l'édition de liens. `wdiag.exe` lie l'**UCRT dynamique** (`ucrt.lib` au lieu de `libucrt.lib`, voir `app/build.rs`). Le premier jet (DLL de 198 144 octets avec CRT statique, `.exe` de 514 048 octets) ne décrit plus le code.
- **Veilleur au repos (30 s)** : 2,7 à 2,8 Mio privés, 188 à 196 handles, 7 à 10 threads, 0,28 s CPU cumulés, avec la fenêtre `WdiagWatcher` en plus (premier jet ; voir la section « Barre des tâches, réseau… » pour l'état actuel).

### Latence de `CopyCallback` (mesures du run d'allègement, 2026-11-29)

| Cas | Latence |
|---|---|
| Pas de veilleur (fenêtre `WdiagWatcher` absente) | p50 0,3 µs |
| Veilleur à l'écoute | p50 10,2 µs, p99 86 µs |
| Veilleur bloqué (ne répond plus) | borné à environ 50 à 65 ms (`SendMessageTimeoutW`, 50 ms, `SMTO_ABORTIFHUNG \| SMTO_BLOCK`) |

Le crochet répond toujours `IDYES`, ne lit que le chemin source (au plus 1 024 caractères) et ne peut ni allouer ni paniquer. Ces valeurs viennent du run d'allègement et n'ont pas été remesurées avec l'icône de barre des tâches (le crochet et la fenêtre message-only `WdiagWatcher` n'ont pas changé).

Non vérifié : hook dans le `explorer.exe` principal (glisser-déposer, renommage, suppression par l'interface), fichiers seuls (non couverts par `Directory`), anglais, Windows 10.

## Un seul exe, panneau d'état, menu, aide administrateur (2026-11-29)

Code : [app/src/install.rs](../../app/src/install.rs), [restart.rs](../../app/src/restart.rs), [elevated.rs](../../app/src/elevated.rs), [wire.rs](../../app/src/wire.rs), [ui.rs](../../app/src/ui.rs), [app/build.rs](../../app/build.rs). Test : [tools/e2e/run.ps1](../../tools/e2e/run.ps1), 10 scénarios.

Constats :
- **DLL embarquée** : `app/build.rs` lance `cargo build --release -p wdiag_hook` avec un `--target-dir` sous `OUT_DIR`, puis `include_bytes!`. `cargo build --release` à la racine ne construit plus que `app` (`default-members`). Premier jet : `wdiag.exe` 778 752 octets, DLL de 198 144 octets comprise ; après l'allègement (DLL de 4 096 octets) : 420 864 octets. Reconstruction incrémentale : environ 5 s.
- **Installation, mesurée avec `--install-root` et `--reg-root` de test** : installation 184 ms, relance à la même version 17 ms, désinstallation 128 ms (dossier supprimé par le `cmd` différé dans les 15 s). Les boîtes TaskDialog de confirmation et de fin sont pilotées par `WM_COMMAND` (`IDCANCEL` n'installe rien, `IDOK` installe). Une mise à jour (version du registre ramenée à 0.0.1) ferme l'ancien veilleur par `WM_CLOSE` sur sa fenêtre `WdiagWatcher`, en met un nouveau (autre PID), ne change pas la DLL et ne demande aucun redémarrage d'Explorer. Une seconde instance quitte seule (mutex `Local\wdiag-watcher<étiquette>`). Les clés réelles `Run`, `Uninstall`, `Classes` et `%LOCALAPPDATA%` sont identiques avant et après.
- **Bogue trouvé par le test** : la valeur `Run` n'était pas retirée à la désinstallation, car `CURRENT_USER.open` ouvre en lecture seule ; corrigé avec `options().write()`.
- **Panneau d'état** : après « Terminer et réessayer », la fenêtre d'origine est réaffichée (au premier plan, sans activation) et notre fenêtre devient un panneau sans bords redimensionnables, sous elle. Mesuré avec `DWMWA_EXTENDED_FRAME_BOUNDS` : décalage gauche 0 px, écart vertical 0 px, écart de largeur 0 px ; panneau 449 × 134 px contre 656 × 479 px pour la fenêtre complète. Le texte « <exe> (PID n) terminé / Opération en cours… » reste au moins 1 s, puis « Terminé » 2 s (fermeture mesurée 2 046 ms après), dossier déplacé. Le panneau suit la fenêtre d'origine par un minuteur de 200 ms (DPI par moniteur : `WM_DPICHANGED` recalcule).
- **Menu contextuel** : `WM_CONTEXTMENU` reçu avec `lParam = -1` (Maj+F10 et touche Applications) ouvre un menu de 5 entrées (`GetMenuItemCount` via `MN_GETHMENU`). Des `WM_KEYDOWN` postés à la fenêtre `#32768` (Bas, Entrée) activent « Copier le PID » : le presse-papiers reçoit le PID du verrou. Le test remet le texte précédent du presse-papiers.
- **Assistants administrateur lancés sans élévation** : `--elevated-kill` refuse un mauvais horodatage de création (code 1), le PID 4 (code 1), l'absence d'argument (code 2) et tue le verrou de test avec le bon horodatage (code 0) ; `--elevated-scan` répond une fois par `WM_COPYDATA` (balise `0x53444C57`, texte `WDIAG-SCAN 1 <pid> <non inspectables> <n>` puis une ligne par processus), avec le PID du verrou et le motif « répertoire ». Environ 170 processus non inspectables hors administrateur sur cette machine.
- **Bureau privé** : le test s'exécute sur un bureau créé par `CreateDesktop` (le script se relance dessus). Les dialogues « Dossier en cours d'utilisation » du test y vivent dans le processus déclencheur, `SetWinEventHook` et UIA n'y voient que ce bureau : un veilleur lancé à la main sur le bureau normal (ici l'ancienne version) ne réagit pas, les 10 scénarios passent en sa présence. Le presse-papiers reste partagé avec la session.

Non vérifié :
- Le redémarrage réel d'Explorer par le Restart Manager (`RmShutdown` sans force et limité aux processus enregistrés, `RmRestart`), à l'installation comme à la désinstallation : interdit sur cette machine. `--no-explorer-restart` couvre le reste du chemin.
- Les parcours UAC (`runas`) : ni « Terminer en administrateur » ni « Analyser en administrateur » depuis la fenêtre ; seules la fin des assistants non élevés et le décodage du message sont testés. Fusion des lignes trouvées en administrateur dans la liste : non testée.
- Une opération longue sous le panneau (suivi du pourcentage, « Annulé » quand l'utilisateur annule dans la fenêtre Windows), le panneau qui suit une fenêtre déplacée, un autre DPI que 100 %, l'anglais.
- « Ouvrir l'emplacement du fichier » et « Ouvrir le Gestionnaire des tâches » (lancement de fenêtres hors test).

## Désinstallation avec la DLL encore chargée (2026-11-29)

Constat du run d'allègement : si un processus tient `wdiag_hook.dll`, le dossier d'installation et la DLL restaient sur le disque (un seul `rmdir` différé, environ 3 s après la fin de la désinstallation).

Correctif, sans droits administrateur : après le redémarrage d'Explorer, la désinstallation réessaie de supprimer les DLL pendant 4 s au plus. Si l'une est toujours chargée, elle enregistre une commande `HKCU\...\RunOnce` à usage unique (`conhost.exe --headless cmd.exe /c rmdir /s /q "<dossier>"`, sans fenêtre) pour la prochaine ouverture de session et le dit dans le message final ; le `rmdir` différé habituel retire déjà tout le reste.

Mesuré (scénario `uninstall-dll-in-use`, DLL tenue par un `powershell.exe` de test qui l'a chargée avec `LoadLibrary`) :
- désinstallation : 4,1 s, code 0, clés `Run`, `Uninstall`, `Classes` et `Software\wdiag` retirées ;
- valeur `RunOnce\wdiag-cleanup` présente avec le dossier d'installation ; la DLL reste sur le disque tant qu'elle est chargée, `wdiag.exe` est supprimé ;
- le détenteur arrêté, la commande enregistrée, exécutée telle quelle, supprime le dossier en moins de 10 s (`conhost --headless` fonctionne, y compris sur le bureau privé du test) ;
- sans détenteur (scénario `install`), aucune valeur `RunOnce` n'est écrite.

Non vérifié : le déclenchement réel de `RunOnce` par Explorer à l'ouverture de session (la commande est exécutée à la main par le test).

## Barre des tâches, réseau, traductions, mises à jour (2026-11-29)

Code : [tray.rs](../../app/src/tray.rs), [net.rs](../../app/src/net.rs), [update.rs](../../app/src/update.rs), [lang.rs](../../app/src/lang.rs), [i18n.rs](../../app/src/i18n.rs), [settings.rs](../../app/src/settings.rs). Tests : scénarios `install-consent`, `offline`, `translation`, `tray`, `update`, `uninstall-dll-in-use` de [tools/e2e/run.ps1](../../tools/e2e/run.ps1), plus `cargo test -p wdiag` (13 tests).

Constats :
- **Icône** : `Shell_NotifyIcon` sur une fenêtre masquée de premier niveau (classe `WdiagTray`) : une fenêtre message-only ne reçoit pas le message `TaskbarCreated`. La fenêtre message-only `WdiagWatcher` reste celle du crochet, ce qui laisse la DLL déjà chargée dans Explorer compatible avec le nouveau veilleur. Les icônes (16, 20, 24, 32, 48 px, PNG) sont écrites en ressource `.res` par `app/build.rs` sans outil externe ; la variante avec pastille orange sert quand une mise à jour est disponible.
- **Pas de barre des tâches sur le bureau privé du test** : `Shell_NotifyIcon` échoue donc sans shell. Le test crée une fenêtre `Shell_TrayWnd` de remplacement qui reçoit les `WM_COPYDATA` (`dwData` = 1) : la charge commence par la signature `0x34753423` (décalage 0) puis le code `NIM_*` (décalage 4 : ADD 0, MODIFY 1, DELETE 2). Mesuré : 1 ADD au démarrage, un 2e ADD après un `TaskbarCreated` posté à notre seule fenêtre, des MODIFY pour la pastille et les changements, 1 DELETE à « Quitter ».
- **Menu** (lu par `GetMenuString` / `GetMenuState` sur la fenêtre `#32768`) : 11 entrées, identifiants 900, 902, sous-menu, 903, séparateur, 950 à 952, séparateur, 953, 954 ; l'entrée 901 n'apparaît que quand une mise à jour signée plus récente est connue ; « Vérifier » grisé tant que le réseau est coupé ; sous-menu « Langue » : Auto, English, une entrée par fichier en cache.
- **Réseau coupé** (aucune valeur `Network`) : installation, dialogue de remplacement, « Recommencer » puis « Terminer et réessayer » passent ; 0 requête reçue par le serveur local en plus de 9 s, 0 connexion TCP du veilleur, `winhttp.dll` absent des modules du veilleur et de la fenêtre (chargement différé : `/DELAYLOAD:winhttp.dll`), aucune vérification journalisée.
- **Réseau activé** : requêtes mesurées côté serveur : `GET /lang/fr.toml` (200 puis, à la vérification suivante, 304 avec `If-None-Match`), `GET .../releases/latest`, puis seulement au clic les deux fichiers de la publication. En-têtes vus : `Connection`, `Host`, `User-Agent: wdiag/<version>` (plus `If-None-Match`) ; ni cookie, ni autorisation.
- **Serveur qui ne répond pas** (requête gardée ouverte) : la fenêtre de remplacement apparaît en 2,5 à 2,8 s, comme sans réseau (le fil d'arrière-plan attend ses 5 s de délai, la fenêtre ne lit que le cache).
- **Traductions** : cache `lang\<code>.toml` (+ `.etag`) sous le dossier d'installation ; un fichier de test mélangeant une valeur trop longue, un caractère de contrôle, un `%N` manquant, une clé inconnue et des valeurs valides garde seulement les valeurs valides ; un fichier syntaxiquement invalide est ignoré en entier (anglais) ; le fichier distant récupéré sert à la fenêtre suivante.
- **Signature** : `minisign-verify` 0.3.0 (sans dépendance, sans fonctionnalité) ajoute 37 888 octets à l'exe ; une vraie signature de minisign 0.12 (variante préhachée `ED`, BLAKE2b-512, commentaire de confiance signé) est vérifiée par un test unitaire et par le scénario `update` avec des clés jetables (`minisign -G -W`) ; la clé de production reste intégrée et sert par défaut. Refusés par le scénario : exe modifié après signature, signature d'une autre clé, commentaire de confiance de version différente de l'étiquette, publication plus ancienne rejouée, commentaire sans version, fichier `.minisig` absent. Acceptée : publication signée plus récente, installée par `--update`, ancien veilleur remplacé. `--update` refuse une version égale, inférieure ou une installation absente.
- **Cases à cocher** : la case de consentement (`TaskDialogIndirect`, texte de vérification) est lisible par UI Automation (`TogglePattern`), décochée par défaut ; cochée, elle écrit `Network` = 1, sinon 0.
- **Taille** : `wdiag.exe` 420 864 octets (avant) → 531 456 octets (après) : `minisign-verify` +37 888, icônes +12 683 (PNG), le reste (barre des tâches, menu, WinHTTP, analyseur et validation TOML, table anglaise, réglages, `TaskDialogIndirect`) environ 60 Kio.
- **Veilleur au repos avec l'icône (30 s, rien ne se passe)** : 1,3 Mio privés, 144 handles, 3 threads, 0,016 s CPU cumulés ; après un scénario complet puis 30 s : 3,0 Mio privés, 224 handles, 10 threads, 0,047 s CPU.

Non vérifié : l'icône dans la vraie barre des tâches, un vrai `TaskbarCreated` d'Explorer, les vrais points d'accès GitHub (HTTPS, redirections vers `objects.githubusercontent.com`), un proxy système, le clic réel sur « Installer » avec le dialogue de confirmation et la boîte « mis à jour », « À propos » et « Quitter » avec leurs boîtes, DPI différent de 100 %, Windows 10.
