# Sécurité de Vortex

Audit du 25 décembre 2026, version 0.1.0. Il a été fait par relecture du code et par des essais, pendant le
développement. Ce n'est pas un audit indépendant : il en faudrait un avant un usage dans un cadre sensible.

Les protocoles ajoutés en 0.2.0 (RDP, VNC, FTP, FTPS, Telnet et port série) ont été relus et essayés pendant leur
développement, après cet audit.

## Ce qui est protégé, et comment

| Risque                              | Protection                                                                                              |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Vol des fichiers de l'ordinateur    | Secrets chiffrés en AES-256-GCM, clé protégée par Argon2id                                              |
| Faux serveur                        | Clé inconnue montrée avant tout envoi, clé changée toujours bloquante                                   |
| Serveur malveillant                 | Noms de fichiers vérifiés, caractères d'échappement filtrés, liens cachés inactifs                      |
| Injection de commandes              | Aucun shell local. Programmes appelés par chemin complet, avec une adresse IP déjà résolue              |
| Injection SQL                       | Requêtes préparées partout                                                                              |
| Page étrangère dans la fenêtre      | CSP stricte, et navigation limitée à l'interface livrée                                                 |
| Certificat TLS invalide             | Refusé, sauf accord donné en FTPS, VNC ou RDP pour ce certificat précis, après affichage de l'empreinte |
| Protocole non chiffré               | Telnet désactivé par défaut. FTP et VNC annoncés à la création. Mention pendant toute la session        |
| Fuite par les journaux              | Ni secret, ni adresse, ni nom d'utilisateur                                                             |
| Dépendance compromise ou vulnérable | Versions verrouillées, licences relues, bases OSV et npm consultées                                     |

## Points corrigés pendant l'audit

1. La fenêtre pouvait en théorie être dirigée vers une autre page. Elle n'accepte plus que l'interface de Vortex.
2. Un export passait par un fichier provisoire au nom prévisible. Un autre programme pouvait y poser un lien. Le nom est
   maintenant imprévisible et le fichier toujours neuf.
3. Après un changement de mot de passe maître, l'ancienne clé chiffrée restait un temps dans le journal de la base. Elle
   est effacée aussitôt, comme le contenu des secrets supprimés.
4. Un fichier de configuration SSH qui s'inclut lui-même pouvait bloquer l'import. Le nombre d'inclusions est limité.
5. Un serveur pouvait afficher un lien dont le texte cache la vraie adresse. Ces liens ne s'ouvrent pas.

Les lecteurs de textes venus de l'extérieur (configurations, clés d'hôte, mesures, noms de fichiers) sont aussi essayés
avec des milliers d'entrées abîmées, à chaque passage des tests.

## Limites connues

- Un logiciel malveillant qui tourne sous votre compte peut lire ce que vous tapez. Vortex ne protège pas de lui.
- Le mot de passe maître traverse l'interface quand vous le saisissez. JavaScript ne permet pas de l'effacer de la
  mémoire à coup sûr.
- Le nom, la catégorie et l'utilisateur d'un secret ne sont pas chiffrés, comme vos connexions.
- L'interface peut demander l'envoi d'un fichier local par son chemin, sauf ceux du dossier de Vortex.
- Une session Telnet ou FTP, ou VNC sans TLS ni bastion, circule en clair : quiconque écoute le réseau peut la lire et la modifier.
- L'ancien mot de passe VNC est limité à huit caractères et mal protégé par le protocole lui-même. Un compte et son mot
  de passe ne sont envoyés que par TLS ou derrière un bastion SSH.
- Un gestionnaire d'historique du presse-papiers peut garder une copie d'un secret copié.
- En RDP, le bureau distant qui a le clavier peut lire le dernier texte copié sur votre ordinateur, comme avec les autres
  clients. Vortex ne le propose qu'à ce moment-là, et pas du tout s'il est marqué comme mot de passe. Sous Linux, seuls les
  secrets copiés depuis Vortex sont reconnus. Le partage se coupe dans les réglages.
- Les certificats d'autorité de `known_hosts` (`@cert-authority`) sont ignorés : la clé est alors demandée.
- Si une future version modifie la base, la copie faite avant la migration garde l'ancienne clé chiffrée du coffre.
- En RDP, l'ancienne protection sans certificat est toujours refusée. Un serveur sans identification préalable (NLA) reçoit
  le mot de passe par TLS, une fois son certificat vérifié. Pour un compte de domaine, l'ordinateur peut chercher le
  contrôleur du domaine par DNS, même derrière un bastion.
- Trois dépendances indirectes, sous Linux seulement, ne sont plus maintenues (RUSTSEC-2026-0370 à 0372). Aucune faille
  n'y est connue.
- La bibliothèque d'identification de RDP embarque la lecture des cartes à puce, dont Vortex ne se sert pas. Elle amène
  `heapless`, `atomic-polyfill` et `pin-utils`, signalées comme fragiles ou plus maintenues (RUSTSEC-2023-0089,
  RUSTSEC-2026-0441 et 0574 à 0582). Aucune version corrigée n'est encore reprise par cette bibliothèque.
- Les installateurs ne sont pas signés par un éditeur reconnu. Chacun est accompagné de son empreinte SHA-256.

## Signaler une faille

N'ouvrez pas de ticket public. Utilisez « Report a vulnerability » dans l'onglet Security du
[dépôt](https://github.com/Mr-BrainGit/vortex/security). Si ce bouton n'y est pas,
ouvrez un ticket sans aucun détail pour demander un contact privé.
