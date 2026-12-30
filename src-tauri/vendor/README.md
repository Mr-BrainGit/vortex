# Dépendances corrigées

## IronRDP

`ironrdp-pdu` 0.12.0 et `ironrdp-connector` 0.14.0, tels que publiés sur crates.io (MIT ou Apache-2.0), avec trois petits
changements marqués `VORTEX` dans le code. Sans eux, Vortex ne peut pas ouvrir une session sur un bastion WALLIX.

| Fichier                                        | Raison                                                                                         |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `ironrdp-pdu/src/crypto/rsa.rs`                | WALLIX et xrdp 0.9 envoient, pour la licence, une clé de 64 octets dont le premier bit est nul |
| `ironrdp-pdu/src/rdp/finalization_messages.rs` | WALLIX remplit le message « Font Map », sans usage aujourd'hui, avec d'anciennes données       |
| `ironrdp-connector/src/channel_connection.rs`  | WALLIX numérote les canaux dans l'ordre où ils sont rejoints. Cet ordre était tiré au hasard   |

Le chiffrement de la licence ne protège rien de plus que TLS, déjà en place et vérifié à cette étape.

## `russh-sftp`

`russh-sftp` 4.0.0, tel que publié sur crates.io (Apache-2.0), sans ses exemples. Un changement, marqué `VORTEX` dans
`src/client/session.rs` et `src/client/rawsession.rs` : la lecture d'un dossier envoie plusieurs demandes sans attendre
chaque réponse, et n'attend pas la fermeture. Un dossier de 3 000 fichiers demandait une trentaine d'allers-retours avec
le serveur. À retirer quand la version publiée le fera.

## Mises à jour

À retirer, avec `[patch.crates-io]` dans `Cargo.toml`, quand les versions publiées suffiront. La première correction est
proposée à IronRDP par d'autres ([demande 2910](https://github.com/Devolutions/IronRDP/pull/2910)). Les tests de
`src/rdp/mod.rs` échouent, ou ne compilent plus, tant que les trois ne sont pas reprises. À chaque mise à jour d'IronRDP, ces
copies sont à remplacer aussi : une faille corrigée en amont ne le serait pas ici.
