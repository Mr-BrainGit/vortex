# Vortex

Client SSH de bureau pour macOS, Windows et Linux. Tauri 2 et Rust pour le cœur, Angular 22 pour l'interface.

On ouvre de vraies sessions SSH, en onglets et en panneaux, avec vérification des clés d'hôte, bastions, reconnexion,
envoi groupé et espaces de travail. Les mots de passe et les clés se gardent dans un coffre chiffré, qui sert à la
connexion et répond à `sudo` d'un clic. Les fichiers d'un serveur s'ouvrent dans un onglet, par la connexion du
terminal. Une boîte à outils réunit seize outils réseau, sécurité et données, et l'état d'un serveur connecté s'affiche
à la demande.

État : [version 0.2.1](https://github.com/Mr-BrainGit/vortex/releases), avec RDP, VNC, FTP, FTPS, Telnet et le port série. Pas encore là :
déverrouillage biométrique, certificats SSH, tunnels et historique local des commandes.

- [Guide d'utilisation](docs/guide.md)
- [Sécurité : protections, audit et limites](docs/securite.md)

## Commandes

| Commande              | Effet                                                                              |
| --------------------- | ---------------------------------------------------------------------------------- |
| `npm run dev`         | Lance l'application avec rechargement à chaud                                      |
| `npm run package`     | Construit l'installateur du système courant                                        |
| `npm test`            | Tests unitaires de l'interface                                                     |
| `npm run test:ui`     | Tests d'interface dans Chromium, avec un cœur simulé                               |
| `npm run test:rust`   | Tests du cœur, et régénération des types TypeScript                                |
| `npm run lint`        | ESLint et Clippy                                                                   |
| `scripts/test-ftp.sh` | Fichiers par FTP et FTPS, sur vsftpd, ProFTPD et Pure-FTPd dans Docker             |
| `scripts/test-rdp.sh` | Bureau à distance, avec et sans NLA, sur xrdp et FreeRDP dans Docker               |
| `scripts/test-ssh.sh` | Mot de passe, coffre, sudo et couleurs, sur un serveur OpenSSH jetable dans Docker |
| `scripts/test-vnc.sh` | Écran distant, avec et sans TLS, sur TigerVNC dans Docker                          |

Prérequis : Node 26, Rust 1.100 et les [dépendances système de Tauri](https://v2.tauri.app/start/prerequisites/).
Le serveur de développement utilise le port 14200.

## Organisation

```
src/app/
  core/       état, actions, apparence, erreurs, dialogue avec Rust (ipc, window)
  shared/     composants communs du design system
  shell/      cadre de fenêtre, barre latérale, recherche
  features/   un dossier par fonctionnalité, chargé à la demande
src-tauri/
  migrations/ schéma SQLite, un fichier numéroté par évolution
  src/        commands (frontière), storage (base), import (SSH, MobaXterm, Vortex),
              network (outils réseau), ssh (protocole et clés), sessions (cycle de vie),
              plain (Telnet et port série), files (SFTP, FTP et transferts), vnc et rdp (écran distant),
              monitor (supervision),
              vault (coffre, sans dépendance à l'interface), system (menu, accent, journaux)
e2e/          tests d'interface et cœur simulé, jamais inclus dans l'application
```

Les dépendances vont dans un seul sens : `shell`, puis `features`, `shared` et `core`. Une fonctionnalité
n'en importe jamais une autre. ESLint le vérifie. Seuls `core/ipc` et `core/window` appellent Tauri.

## Décisions techniques

- **Types générés.** `src/app/core/ipc/bindings` vient de Rust (ts-rs). Ne pas le modifier à la main.
- **Droits minimaux.** Une permission Tauri par commande, déclarée dans `src-tauri/capabilities/main.json`.
  Ajouter une commande demande de l'inscrire aussi dans `src-tauri/build.rs`.
- **CSP stricte.** Aucun script intégré ni contenu distant. Seuls les styles intégrés sont permis, car Angular
  injecte les styles de ses composants. `inlineCritical` est coupé pour la même raison.
- **Base locale.** Dossier et fichiers lisibles par leur seul propriétaire. Chaque migration est une transaction,
  précédée d'une copie de la base. Une base plus récente que l'application est refusée, jamais modifiée.
- **Aucun secret en clair.** En base, seul le contenu des secrets est chiffré. Leur nom, leur catégorie et leur
  utilisateur restent lisibles, comme ceux des connexions.
- **Chiffrement du coffre.** Une clé tirée au hasard chiffre les secrets (AES-256-GCM, une clé dérivée par version,
  identifiant authentifié). Elle est elle-même chiffrée par le mot de passe maître (Argon2id, au moins 64 Mio et
  3 passes, réglé sur la machine à la création) et, si on la crée, par une clé de secours. Sans l'un des deux,
  le contenu est perdu : c'est voulu.
- **Verrouillage.** La clé est effacée de la mémoire. Les sessions ouvertes continuent, les nouvelles attendent.
- **Un secret passe par l'interface seulement si on demande à le voir ou à le modifier.** Connexion, copie et sudo
  se font dans Rust. Le presse-papiers est vidé après le délai choisi, s'il contient encore le secret.
- **sudo.** Rust reconnaît la question quand la sortie du terminal s'arrête sur une demande de mot de passe
  (`ssh/prompts.rs`), et l'interface propose un secret. Rien ne part sans un geste, car un programme distant peut
  imiter `sudo`. L'envoi porte le numéro de la question : si elle n'est plus affichée, il est refusé.
- **Mot de passe refusé.** Un secret du coffre n'est essayé qu'une fois par connexion, pour ne pas bloquer le compte.
  Une réponse n'est enregistrée qu'une fois acceptée par le serveur.
- **Autres coffres.** Les sessions ne connaissent que le trait `SecretSource`. Bitwarden ou HashiCorp Vault
  s'ajouteraient derrière lui.
- **Pas de Touch ID.** macOS réserve la partie nécessaire du trousseau aux applications signées par une équipe Apple.
- **Dépendances de la phase 5.** `aes-gcm`, `argon2`, `hkdf`, `sha2` (RustCrypto), `getrandom`, `bip39` (liste de mots)
  et `arboard` (presse-papiers), sous licences MIT, Apache-2.0 ou CC0.
- **Presse-papiers en RDP.** Il n'est lu que quand le bureau distant prend le clavier (`system/clipboard.rs`), et le serveur
  n'apprend qu'un texte différent du dernier connu. Un texte marqué comme mot de passe est écarté ; sous Windows, cette
  marque se lit avec `clipboard-win` (BSL-1.0), déjà utilisé par `arboard`.
- **Journaux.** Ni secret, ni adresse, ni nom d'utilisateur. Niveau et durée de conservation réglables.
- **Accent du système.** Il est ajusté pour garder un contraste d'au moins 4,5:1 (`core/appearance/color.ts`).
- **Raccourcis.** Hors Mac, Ctrl+lettre est réservé au terminal. Vortex ajoute Maj.
- **Barre de titre Windows.** Elle est dessinée par Vortex. Le menu d'ancrage de Windows 11, au survol du bouton
  Agrandir, n'est donc pas disponible. Pour revenir à la barre standard : `decorations: true` dans
  `src-tauri/tauri.windows.conf.json`.
- **Lecture de `~/.ssh/config`.** Vortex a son propre lecteur : `ssh -G` peut exécuter les commandes d'un bloc
  `Match exec`. Ces blocs sont ignorés et signalés dans l'aperçu.
- **Import MobaXterm.** Le format n'est pas publié. La lecture suit une
  [description communautaire](https://gist.github.com/Ruzgfpegk/ab597838e4abbe8de30d7224afd062ea). Seules les
  sessions SSH sont reprises, sans aucun mot de passe.
- **Fichiers choisis par Rust.** Pour un import ou un export, l'interface ne transmet jamais de chemin.
- **Fichiers de cet ordinateur.** Depuis la phase 6, l'interface peut lister les dossiers locaux et demander une copie
  par chemin. Elle ne lit jamais un contenu local, et le dossier de données de Vortex lui est refusé.
- **SFTP sur la connexion ouverte.** Le canal passe par la session SSH du terminal : ni nouvelle identification, ni
  nouvelle vérification de clé. Fermer le terminal ne coupe pas l'onglet de fichiers.
- **Transferts.** Trois à la fois, quatre fichiers chacun. Un fichier s'écrit sous un nom provisoire (`.….vortex`) puis
  est renommé : une coupure ne laisse pas de fichier tronqué. Il est réécrit sur place seulement si c'est un lien, s'il
  appartient à un autre compte ou si le dossier est protégé. Une reprise ne recopie pas ce qui est arrivé, mais un
  fichier interrompu repart de zéro.
- **Noms reçus d'un serveur.** Un serveur peut annoncer un fichier `../../.zshrc` : chaque nom est vérifié pour la
  machine d'arrivée (`files/names.rs`). Les accents décomposés par macOS sont recomposés à l'envoi.
- **Suppression à distance.** Définitive, toujours confirmée. Elle ne suit jamais un lien.
- **Éditeur.** Texte UTF-8, 2 Mo au plus. Si le fichier a changé entre-temps, l'enregistrement demande un accord.
- **Pas de glisser vers le Finder.** Tauri ne le permet pas sans greffon : on télécharge, ou on glisse vers le panneau
  de gauche.
- **Dépendances de la phase 6.** `russh-sftp` (Apache-2.0), `futures-util` et `unicode-normalization` (MIT ou
  Apache-2.0), CodeMirror 6 (MIT), chargé à l'ouverture du premier fichier.
- **Bastions.** Une boucle est refusée, comme la suppression d'un bastion encore utilisé : la connexion
  partirait sinon en direct sans prévenir.
- **Glisser-déposer au pointeur.** Celui du navigateur gênerait, sous Windows, le dépôt de fichiers prévu pour SFTP.
- **Dépendances de la phase 3.** `@angular/cdk` (liste virtuelle), `uuid`, et les greffons officiels Tauri `dialog`
  et `clipboard-manager`, ce dernier limité au texte, pour copier et coller dans le terminal. Toutes sous licence MIT ou Apache-2.0.
- **SSH par `russh`.** Bibliothèque Rust, sans programme externe ni ligne de commande à échapper. `Cargo.toml` n'active
  que `ring` pour la cryptographie. Un panneau divisé partage le lien et l'identification du premier.
- **Clés d'hôte.** Une clé inconnue est montrée avant tout envoi. Une clé changée bloque la connexion ; la remplacer
  est une action séparée et confirmée. Chaque bastion est vérifié pour lui-même. `~/.ssh/known_hosts` est lu, jamais
  écrit. Aucun réglage ne coupe cette vérification.
- **Algorithmes anciens.** Refusés, sauf pour une connexion où on les autorise, avec un avertissement.
- **Secrets de session.** Hors du coffre, ils servent une fois, puis sont effacés de la mémoire de Rust.
- **Débit du terminal.** L'interface accuse réception de ce qu'elle a affiché. Au-delà d'une limite, Rust cesse de
  lire le serveur : une sortie sans fin ne remplit pas la mémoire et Ctrl+C reste immédiat.
- **Terminaux gardés en vie.** Le cadre les conserve dans la page quand on change d'écran. WebGL n'est actif que pour
  les panneaux visibles, et jamais par défaut sous Linux. Sinon, xterm.js dessine avec le DOM.
- **Collage.** Si le programme distant ne reconnaît pas le collage en bloc, toute ligne qui s'exécuterait aussitôt
  est montrée et confirmée. Les caractères d'échappement sont retirés.
- **Couleurs du shell.** Si le réglage est actif, Vortex tape une ligne de réglages dans le shell qui s'ouvre et
  cache son écho (`ssh/colors.rs`). Aucun fichier n'est écrit sur le serveur. Seuls bash, zsh et sh sont concernés,
  sur OpenSSH, et ce que l'utilisateur a déjà réglé est respecté. Avec zsh, la ligne peut entrer dans l'historique
  si `HIST_IGNORE_SPACE` n'est pas actif.
- **Commande en cours.** Le shell signale la fin de son invite (`OSC 133;B`), et l'interface colore ce qui suit
  (`command-highlight.ts`). C'est un affichage local : rien n'est envoyé, et une commande inconnue n'est pas signalée.
- **Terminal toujours sombre.** Il ne suit pas le thème de l'application.
- **Prototype gelé.** `core/harden.ts` remplace l'option `freezePrototype` de Tauri, qui empêche xterm.js de se charger.
- **Dépendances de la phase 4.** `@xterm/xterm` et ses modules, `russh`, `tokio`, `zeroize`, `encoding_rs`, `hmac`, `sha1`
  (lecture des noms hachés de `known_hosts`) et `data-encoding`, sous licences MIT, Apache-2.0 ou BSD. Sous Linux, `zvariant` et `zbus_names`,
  tirés par le greffon officiel `single-instance`, sont signalés comme non maintenus (RUSTSEC-2026-0370 à 0372), sans faille connue.
- **Outils réseau dans Rust.** L'interface ne parle à aucune adresse : la CSP le lui interdit. Chaque outil porte un
  identifiant qui permet de l'arrêter, et quitter son écran l'arrête. Hôtes et réponses ne sont ni journalisés ni
  enregistrés.
- **Ping et traceroute du système.** Envoyer ces paquets demande des droits d'administrateur, que Vortex n'a pas. Les
  programmes sont appelés par leur chemin complet, sans shell, avec l'adresse IP déjà résolue comme seule valeur.
- **Scan de ports.** Une machine à la fois, 1024 ports au plus, après une confirmation que Rust exige aussi.
- **Certificats TLS.** L'avis affiché est celui du système. L'outil « Certificats TLS » est le seul à continuer après un
  refus, pour pouvoir montrer le certificat, et il n'échange aucune donnée ensuite. Le client HTTP, lui, s'arrête : aucun
  réglage ne permet d'ignorer un certificat. Il ne suit pas une redirection de https vers http.
- **Clés SSH.** Créées dans Rust et rangées aussitôt dans le coffre. Une clé privée n'atteint jamais l'écran « Clés
  SSH », et les fichiers de `~/.ssh` sont lus sans être modifiés. L'installation sur un serveur ajoute une ligne à
  `authorized_keys`, par SFTP, sans rien retirer.
- **Supervision.** Coupée par défaut, à activer pour chaque serveur, et seulement tant que le panneau « Informations »
  est ouvert. Les commandes, visibles avant l'accord, ne font que lire et ne contiennent aucune saisie
  (`monitor/commands.rs`). Elles dépendent du système : Linux, macOS, ou le strict nécessaire pour les autres Unix. Une
  mesure absente s'affiche « Non disponible ».
- **JSON.** Un lecteur à part (`toolbox/json.ts`) situe les erreurs, ce que WebKit ne fait pas, et garde les grands
  nombres et les clés en double, que `JSON.parse` altère.
- **Documents locaux.** L'éditeur de texte n'enregistre que dans un fichier choisi dans un dialogue du système.
- **Telnet.** Désactivé par défaut, et c'est le cœur qui refuse. Le protocole tient dans `plain/telnet.rs` : les
  bibliothèques existantes n'étaient plus suivies. Seules les options d'un terminal sont acceptées, et l'environnement
  de l'ordinateur n'est jamais donné. Un bastion SSH peut protéger le trajet jusqu'au réseau de l'équipement.
- **Port série.** `serialport` (MPL-2.0, non modifiée) et `tokio-serial` (MIT), sans `libudev` sous Linux. Le cœur
  n'ouvre qu'un nom de port série, jamais un autre fichier.
- **FTP et FTPS.** Par `suppaftp` (MIT ou Apache-2.0). `files/remote.rs` donne la même forme à SFTP et à FTP : l'explorateur
  et les transferts ne les distinguent pas. Une connexion FTP ne fait qu'une chose à la fois : une sert aux dossiers, et
  jusqu'à quatre aux transferts, moins si le serveur en refuse. Un téléchargement n'est complet qu'après l'accord du
  serveur. FTPS ne se rabat jamais sur une connexion en clair, et l'adresse que le serveur donne pour les données est
  ignorée : elle pourrait viser une autre machine.
- **Reprise de session TLS.** Beaucoup de serveurs FTPS exigent que les données reprennent la session des commandes. Un
  ticket TLS 1.3 ne sert qu'une fois : quand il n'en reste plus, la connexion est remplacée.
- **Certificat accepté.** Un certificat que le système refuse peut être accepté pour un serveur et un port, après affichage
  de son empreinte (`network/trust.rs`, table `trusted_certificate`). Un autre certificat repose la question.
- **VNC.** Le cœur joint le serveur, vérifie son certificat et s'identifie (`vnc/`), en None, VncAuth ou VeNCrypt avec un
  certificat X.509. `@novnc/novnc` (MPL-2.0, non modifié, sans dépendance, sources sur
  [github.com/novnc/noVNC](https://github.com/novnc/noVNC)) dessine l'image et traduit le clavier et la souris : il reçoit
  un début d'échange sans sécurité, joué dans l'interface (`screen-channel.ts`), et ne voit donc aucun mot de passe. TLS
  sans certificat est refusé, car il ne dit pas à qui l'on parle. Le chiffrement DES du mot de passe VNC vient de `des`
  (MIT ou Apache-2.0).
- **RDP.** Par IronRDP (`ironrdp`, `ironrdp-tokio`, MIT ou Apache-2.0), sans son module TLS : le certificat passe par
  `network/trust.rs`, comme les autres. Le cœur décode l'image et la redonne dans le langage de VNC (`rdp/viewer.rs`) :
  un seul panneau d'écran sert aux deux protocoles. NLA et TLS sont acceptés, l'ancienne protection RDP jamais. Ni son,
  ni disque, ni imprimante, ni canal graphique EGFX : chaque canal ouvert est une surface d'attaque de plus. La fin d'un
  changement de taille est lue par Vortex (`rdp/session.rs`), car xrdp l'envoie compressée, ce qu'IronRDP refuse.
  Deux de ses modules sont repris dans `src-tauri/vendor/` avec trois petites corrections pour les bastions WALLIX.
  Vortex annonce la version d'un client récent (`client_build`) : sous 420, WALLIX ferme la session quand la taille change.
  La disposition de clavier annoncée est celle du système (`system/keyboard.rs`), lue sous Windows avec
  `windows-registry` (MIT ou Apache-2.0). Si elle est inconnue, `sys-locale` (MIT ou Apache-2.0) donne la langue.
- **Dépendances de la phase 7.** `hickory-resolver` (DNS), `rustls`, `tokio-rustls`, `rustls-platform-verifier`,
  `x509-parser` et `reqwest` (HTTP), sous licences MIT, Apache-2.0 ou ISC.

## Installateurs

`npm run package` construit celui du système courant. Pour un Mac qui marche sur les puces Apple et Intel :
`npm run package -- --target universal-apple-darwin`. Le workflow GitHub « Installateurs » construit ceux de macOS, de
Windows et de Linux, les installe et ouvre Vortex. Pousser une étiquette comme `v0.2.0` les publie, avec le texte de
`.github/notes/v0.2.0.md`.

Sans compte développeur Apple, l'application porte une signature locale (`signingIdentity: "-"`) : macOS demande un
accord manuel à la première ouverture.

## Licence

[Apache 2.0](LICENSE).
