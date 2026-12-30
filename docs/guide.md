# Guide de Vortex

Vortex réunit vos connexions SSH, vos terminaux, les fichiers de vos serveurs, vos mots de passe et des outils réseau
dans une seule application. Ce guide suit l'ordre d'une première utilisation.

- [Installer](#installer)
- [Ajouter ses serveurs](#ajouter-ses-serveurs)
- [Se connecter](#se-connecter)
- [Travailler dans le terminal](#travailler-dans-le-terminal)
- [Ranger ses mots de passe](#ranger-ses-mots-de-passe)
- [Répondre à sudo](#répondre-à-sudo)
- [Échanger des fichiers](#échanger-des-fichiers)
- [Utiliser des clés SSH](#utiliser-des-clés-ssh)
- [Surveiller un serveur](#surveiller-un-serveur)
- [Boîte à outils](#boîte-à-outils)
- [Raccourcis](#raccourcis)
- [Sauvegarder et changer d'ordinateur](#sauvegarder-et-changer-dordinateur)
- [En cas de problème](#en-cas-de-problème)

## Installer

Les installateurs ne sont pas encore signés par un éditeur reconnu d'Apple ou de Microsoft. Le système affiche donc un
avertissement à la première ouverture. N'installez que des fichiers venus de la
[page des versions de Vortex](https://github.com/Mr-BrainGit/vortex/releases).

**macOS** (13.3 ou plus récent, puces Apple et Intel). Ouvrez le fichier `.dmg` et glissez Vortex dans Applications. Au
premier lancement, macOS refuse d'ouvrir l'application. Allez dans Réglages Système, « Confidentialité et sécurité »,
puis choisissez « Ouvrir quand même » en bas de la page.

**Windows** (10 ou 11, 64 bits). Lancez le fichier `-setup.exe`. Si SmartScreen s'affiche, choisissez « Informations
complémentaires », puis « Exécuter quand même ». Le fichier `.msi` sert aux installations par un administrateur.

**Linux** (64 bits, avec WebKitGTK 4.1 : Ubuntu 22.04, Debian 12, Fedora ou plus récent).

```bash
sudo apt install ./Vortex_*.deb
```

```bash
sudo dnf install ./Vortex-*.rpm
```

Le fichier `.AppImage` se lance sans installation, après l'avoir rendu exécutable.

## Ajouter ses serveurs

**Importer.** Choisissez « Importer des connexions ». Vortex propose les serveurs trouvés dans `~/.ssh/config`. Vous
pouvez aussi choisir un export MobaXterm (`.mxtsessions`, sessions SSH, RDP et VNC) ou un export Vortex. Un aperçu montre ce qui sera ajouté. Le
fichier d'origine n'est pas modifié, et aucun mot de passe n'est repris.

**Créer.** Choisissez « Nouvelle connexion », puis donnez au moins un hôte. Le reste est facultatif :

- L'identification se fait par mot de passe, par clé, par l'agent SSH, ou au choix à chaque connexion.
- Le bastion est un serveur par lequel passer pour atteindre celui-ci.
- « Tester l'accès » vérifie que le port répond. « Tester l'identification » se connecte vraiment, sans terminal.

**Ranger.** Les dossiers peuvent porter un utilisateur, une clé et un bastion : leurs connexions en héritent. Les tags et
les favoris servent à retrouver un serveur. La recherche globale trouve un serveur, un outil ou une action.

> N'écrivez jamais de mot de passe dans la description ou dans la commande de démarrage : ces champs ne sont pas
> chiffrés.

## Se connecter

Double-cliquez sur un serveur. À la première connexion, Vortex montre l'empreinte de sa clé. Comparez-la avec celle que
donne l'administrateur du serveur, puis choisissez « Faire confiance et continuer ».

**Si l'empreinte a changé**, Vortex bloque la connexion. Le serveur a peut-être été réinstallé, mais quelqu'un peut aussi
intercepter la connexion. Demandez confirmation à l'administrateur avant de remplacer l'ancienne clé.

Après une coupure, Vortex se reconnecte seul si le réglage est actif. Les programmes qui tournaient dans le terminal,
eux, ont pu s'arrêter : utilisez `tmux` ou `screen` sur le serveur pour les garder.

### Équipements en Telnet ou par câble

**Telnet** envoie tout en clair, mots de passe compris. Il est donc désactivé. Pour un matériel ancien qui n'accepte rien
d'autre, cochez « Autoriser Telnet » dans Réglages, partie Terminal. « Non chiffré » reste affiché pendant toute la
session. Si vous le pouvez, passez par un bastion SSH : seule la fin du trajet circule alors en clair.

**Port série.** Branchez l'adaptateur, créez une connexion « Port série » et choisissez le port, la vitesse et le format
donnés par la documentation de l'équipement. Sous Linux, votre compte doit faire partie du groupe `dialout`.
« Envoyer un signal Break », dans la recherche globale, sert aux équipements qui l'attendent au démarrage.

### Fichiers par FTP ou FTPS

Certains hébergeurs et serveurs de stockage ne proposent pas SSH. Créez alors une connexion « FTPS », ou « FTP » si le
serveur n'offre rien d'autre : ses fichiers s'ouvrent dans le même explorateur que ceux d'un serveur SSH.

- **FTPS** protège tout par TLS. Si votre ordinateur ne reconnaît pas le certificat du serveur, Vortex montre son
  empreinte et attend votre accord avant d'envoyer votre mot de passe. Il redemande si le certificat change.
- **FTP** envoie tout en clair, mot de passe compris. « Non chiffré » reste affiché pendant toute la session.
- Pour un accès public, saisissez `anonymous` comme utilisateur.
- Ces deux protocoles ne passent pas par un bastion : utilisez SFTP dans ce cas.

### Écran distant par VNC

Une connexion « VNC » montre l'écran d'un ordinateur dans un onglet, avec votre clavier et votre souris. Vous rejoignez
l'écran déjà ouvert, sans en chasser la personne qui l'utilise.

- **Protégez le trajet.** La plupart des serveurs VNC ne chiffrent rien. Le plus sûr est de passer par un bastion SSH, qui
  peut être la machine elle-même : hôte `localhost` et cette machine comme bastion. Vortex accepte aussi TLS avec un
  certificat, dont il montre l'empreinte s'il est inconnu. Sinon, « Non chiffré » reste affiché.
- **Mot de passe.** L'ancien mot de passe VNC ne compte que huit caractères. N'y mettez pas celui d'un compte.
- **Copier et coller.** Rien ne passe tout seul. Un bouton envoie votre presse-papiers au serveur, un autre récupère le
  dernier texte copié là-bas.
- **Autres boutons.** Envoyer Ctrl+Alt+Suppr, regarder sans agir, et adapter l'image à la fenêtre.
- **Vers un Mac.** Dans les réglages du partage d'écran du Mac, autorisez le contrôle par mot de passe VNC.

### Bureau à distance par RDP

Une connexion « RDP » ouvre le bureau d'un ordinateur Windows, ou d'un serveur Linux équipé de xrdp. Le port habituel est 3389.

- **Compte.** Pour un compte de domaine, écrivez `DOMAINE\utilisateur`. Le mot de passe peut venir du coffre.
- **Bastion WALLIX.** Indiquez son adresse comme hôte. L'utilisateur s'écrit comme dans le client RDP de Windows. Le
  bastion demande ensuite la cible à l'écran, si besoin.
- **Certificat.** Un PC Windows présente le plus souvent un certificat que votre ordinateur ne connaît pas. Vortex montre
  son empreinte et attend votre accord avant d'envoyer le mot de passe. Il redemande si le certificat change.
- **Plein écran.** Le bouton « Plein écran », ou ⌃⌘F sur Mac et Ctrl+Maj+Entrée ailleurs, laisse le bureau seul sur tout
  l'écran. Touchez le haut de l'écran avec la souris pour retrouver les boutons et « Quitter ». Le même raccourci en
  fait sortir. Échap va au serveur. Ce mode existe aussi pour VNC.
- **Taille.** Le bureau prend la taille du panneau et la suit, si le serveur le permet. Sinon, un bouton propose de se
  reconnecter à la bonne taille.
- **Clavier.** Les caractères arrivent tels que vous les tapez. Vortex annonce au serveur la disposition du clavier choisi
  dans votre système, au moment de la connexion. Si vous en changez, reconnectez-vous. Un serveur xrdp ignore les
  caractères absents de ce clavier, comme « é » sur un QWERTY américain : passez alors par le presse-papiers.
- **Copier et coller.** Copiez un texte sur votre ordinateur, cliquez sur le bureau distant et collez : rien d'autre à
  faire, et de même dans l'autre sens. Sur Mac, ⌘C, ⌘X, ⌘V, ⌘A et ⌘Z y deviennent Ctrl+C, Ctrl+X, etc. Un mot de passe
  signalé comme tel par Vortex ou votre gestionnaire ne part pas tout seul : cliquez sur « Envoyer le presse-papiers ».
  Les images, les fichiers et les textes de plus de 4 Mo ne passent pas. Un bastion peut interdire l'échange dans un sens
  ou dans les deux : Vortex le signale quand vous collez.
  Une ligne du journal dit ce qui a été annoncé ou demandé, jamais le texte. Le partage se coupe dans les réglages, « Bureau à distance ».
- **Autres touches de Mac.** ⌘ seule reste la touche Windows.
- **Pas repris :** le son, les imprimantes, les disques, plusieurs écrans et les passerelles RD Gateway. Un bastion SSH
  fonctionne.

## Se repérer par la couleur

Le clic droit sur un dossier, une connexion ou un onglet propose « Couleur », avec neuf couleurs au choix.

- **Dossier.** Ses sous-dossiers et ses connexions prennent sa couleur, sauf ceux qui ont la leur. Un sous-dossier qui a
  son propre environnement garde la couleur de cet environnement.
- **Connexion.** Sélectionnez-en plusieurs pour les colorer ensemble.
- **Onglet.** Il prend la couleur de son serveur. Une couleur choisie sur l'onglet ne change pas la connexion, et un
  espace de travail la garde.

L'onglet affiché ressort par un fond plus clair, un nom en gras et un trait de sa couleur.

## Travailler dans le terminal

- **Diviser.** Un onglet peut se diviser à droite ou en bas, sur le même serveur.
- **Rechercher, effacer, exporter.** Ces actions sont dans le menu du clic droit et dans la recherche globale.
- **Couleurs du texte.** Vortex colore les dossiers, l'invite et la commande en cours. Il n'écrit aucun fichier sur le serveur.
  Un réglage permet de les couper.
- **Collage.** Si un texte collé s'exécuterait aussitôt, Vortex le montre et demande votre accord.
- **Envoi groupé.** Une même commande part vers plusieurs serveurs. Vous choisissez les serveurs, puis vous confirmez.
  Ceux marqués en production sont signalés.
- **Espaces de travail.** Ils gardent vos onglets et leur disposition, pour les rouvrir ensemble. Le contenu des
  terminaux n'est jamais enregistré.

## Ranger ses mots de passe

L'écran « Secrets » contient un coffre chiffré. À sa création, vous choisissez un mot de passe maître.

> Personne ne peut retrouver le mot de passe maître à votre place. Créez une clé de secours dès le premier jour, notez-la
> sur papier et rangez-la hors de l'ordinateur. Sans l'un des deux, le contenu du coffre est perdu.

Le coffre garde des mots de passe, des clés SSH, des tokens et d'autres secrets. Il se verrouille seul après un temps
d'inactivité. Un secret copié est effacé du presse-papiers après un court délai. Les deux durées se règlent.

Le nom, la catégorie et l'utilisateur d'un secret ne sont pas chiffrés : n'y mettez rien de confidentiel.

## Répondre à sudo

Quand un serveur demande un mot de passe dans le terminal, Vortex propose celui du coffre. Rien ne part sans votre clic.
Vérifiez que c'est bien vous qui avez lancé la commande : un programme peut imiter la question de `sudo`.

Vous pouvez choisir un secret pour `sudo` dans la connexion, ou cocher « Le proposer la prochaine fois sur ce serveur ».

## Échanger des fichiers

Dans un terminal connecté, choisissez « Ouvrir les fichiers de ce serveur ». L'onglet utilise la même connexion : aucun
mot de passe n'est redemandé.

- **Envoyer** : glissez des fichiers depuis votre ordinateur vers la liste, ou utilisez le bouton « Envoyer ».
- **Télécharger** : sélectionnez, puis « Télécharger ». Pour choisir le dossier d'arrivée, affichez les deux panneaux.
- **Modifier** : ouvrez un fichier texte de 2 Mo au plus. Si quelqu'un l'a changé entre-temps, Vortex vous prévient.
- **Renommer, créer, changer les droits** : par le clic droit.
- **Supprimer** : c'est définitif, il n'y a pas de corbeille sur le serveur.

Si un fichier existe déjà, vous choisissez de le remplacer, de garder les deux ou de l'ignorer. Un transfert coupé peut
reprendre : les fichiers déjà arrivés ne sont pas recopiés.

Les fichiers réservés à l'administrateur du serveur ne sont pas accessibles par cet onglet. Passez par le terminal.

## Utiliser des clés SSH

L'écran « Clés SSH » montre les clés du coffre et celles de `~/.ssh`.

1. Choisissez « Nouvelle clé ». Ed25519 convient presque toujours ; RSA 4096 sert aux serveurs anciens.
2. Choisissez « Installer sur un serveur ». Vortex ajoute une ligne à `authorized_keys`, sans toucher aux autres clés.
3. Dans la connexion, choisissez l'identification par clé, puis cette clé.

La clé privée reste dans le coffre. Si vous l'exportez, protégez le fichier par une phrase secrète.

## Surveiller un serveur

Dans un terminal connecté, ouvrez « Informations ». La mesure est coupée par défaut. Vortex montre les commandes qu'il
lancera, qui ne font que lire, et attend votre accord pour chaque serveur. Vous voyez alors le processeur, la mémoire,
les disques et le réseau. Fermer le panneau arrête les mesures.

## Boîte à outils

| Groupe   | Outils                                                                              |
| -------- | ----------------------------------------------------------------------------------- |
| Réseau   | Test TCP, ping, traceroute, DNS, whois, scan de ports, certificats TLS, client HTTP |
| Sécurité | Générateur et gestionnaire de clés SSH, générateur de mots de passe                 |
| Données  | JSON, Base64, UUID, éditeur de texte, analyse de logs                               |

Le scan de ports vise une machine à la fois et demande une confirmation. Ne scannez que des machines qui sont à vous, ou
que vous avez l'autorisation de tester.

## Raccourcis

| Action                          | macOS         | Windows et Linux    |
| ------------------------------- | ------------- | ------------------- |
| Recherche globale               | ⌘K            | Ctrl+Maj+K          |
| Nouvelle connexion              | ⌘N            | Ctrl+Maj+N          |
| Réglages                        | ⌘,            | Ctrl+,              |
| Masquer la barre latérale       | ⌃⌘S           | Ctrl+Maj+B          |
| Plein écran                     | ⌃⌘F           | Ctrl+Maj+Entrée     |
| Diviser à droite                | ⇧⌘D           | Ctrl+Maj+D          |
| Diviser en bas                  | ⇧⌘S           | Ctrl+Maj+S          |
| Passer au panneau voisin        | ⌥⌘ et flèches | Ctrl+Maj et flèches |
| Onglet suivant                  | ⌃Tab          | Ctrl+Tab            |
| Rechercher dans le terminal     | ⌘F            | Ctrl+Maj+F          |
| Reconnecter                     | ⌘R            | Ctrl+Maj+R          |
| Fichiers de ce serveur          | ⇧⌘F           | Ctrl+Maj+E          |
| Envoyer le mot de passe demandé | ⇧⌘P           | Ctrl+Maj+P          |
| Envoi groupé                    | ⇧⌘G           | Ctrl+Maj+G          |
| Fermer la session               | ⌘W            | Ctrl+Maj+W          |

## Sauvegarder et changer d'ordinateur

1. « Exporter les connexions » crée un fichier avec vos serveurs et vos dossiers, sans aucun mot de passe.
2. Dans « Secrets », « Exporter le coffre » crée un fichier chiffré, avec un mot de passe à part.
3. Sur l'autre ordinateur, importez les deux fichiers. Reliez ensuite les secrets à vos connexions : ces liens ne font
   pas partie des exports.

Vortex n'envoie rien sur Internet de lui-même : ni compte, ni synchronisation, ni statistiques.

## En cas de problème

| Ce que vous voyez                              | Ce qu'il faut faire                                                       |
| ---------------------------------------------- | ------------------------------------------------------------------------- |
| Le serveur ne répond pas                       | Utilisez « Tester l'accès », puis vérifiez le port, le VPN ou le pare-feu |
| L'identification est refusée                   | Vérifiez l'utilisateur. Certains serveurs n'acceptent que les clés        |
| Aucun algorithme commun avec un vieux matériel | Autorisez les algorithmes anciens pour cette seule connexion              |
| Des accents illisibles                         | Changez l'encodage dans la connexion                                      |
| Un texte mal affiché ou lent                   | Dans Réglages, Terminal, choisissez l'affichage « Compatible »            |
| Mot de passe maître oublié                     | Ouvrez le coffre avec la clé de secours                                   |

Les journaux de Vortex ne contiennent ni secret, ni adresse, ni nom d'utilisateur. Leur dossier est indiqué dans
Réglages, « Emplacements ». Relisez tout de même un fichier avant de le partager.
