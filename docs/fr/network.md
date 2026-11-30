[Retour au README](../../README.fr.md) · [English](../en/network.md)

# Réseau et confidentialité

**Désactivé par défaut.** Réglage désactivé, wdiag n'ouvre aucune connexion, jamais : aucune requête, aucune résolution DNS ; le composant HTTP de Windows n'est même pas chargé dans le processus. La fenêtre de remplacement, l'analyse, les actions et l'interface en anglais ne dépendent jamais du réseau, et rien d'autre dans wdiag ne l'utilise.

Le réglage se trouve dans `HKCU\Software\wdiag` (valeur `Network`, 0 ou 1). La boîte d'installation le fixe à partir de sa case à cocher ; l'élément « Connect to GitHub » de la zone de notification le bascule ensuite. Pour le désactiver, décochez cet élément (ou supprimez la valeur).

Réglage activé, un thread en arrière-plan, démarré quelques secondes après que le watcher est au repos puis au plus une fois toutes les 24 heures (l'heure de la dernière tentative est stockée dans `LastCheck`), envoie ces requêtes, avec des délais d'attente de 5 s, via WinHTTP (un composant Windows) et les paramètres de proxy du système. Un échec est silencieux :

| Quand | Requête | Pourquoi |
|---|---|---|
| à chaque vérification | `GET https://api.github.com/repos/wewesss/wdiag/releases/latest` | y a-t-il une version plus récente (seul le nom du tag est lu) |
| à chaque vérification, pour la langue utilisée et chaque langue en cache | `GET https://raw.githubusercontent.com/wewesss/wdiag/main/lang/<code>.toml` avec `If-None-Match` | rafraîchir le cache de traduction |
| seulement quand vous cliquez sur « Install » pour une mise à jour | `GET https://github.com/wewesss/wdiag/releases/download/vX.Y.Z/wdiag.exe` et `wdiag.exe.minisig` | la mise à jour elle-même |

Le seul en-tête identifiant est `User-Agent: wdiag/<version>` (les en-têtes de requête mesurés sont `Host`, `User-Agent`, `Connection` et, lors de la revalidation d'une traduction, `If-None-Match`). Pas de compte, pas de cookie, pas de jeton, pas de télémétrie, rien sur votre machine ni sur vos fichiers. GitHub voit votre adresse IP, comme n'importe quel serveur web.
