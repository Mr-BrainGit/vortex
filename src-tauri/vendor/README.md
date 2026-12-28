# Dépendances corrigées

`ironrdp-pdu` 0.12.0 et `ironrdp-connector` 0.14.0, tels que publiés sur crates.io (MIT ou Apache-2.0), avec trois petits
changements marqués `VORTEX` dans le code. Sans eux, Vortex ne peut pas ouvrir une session sur un bastion WALLIX.

| Fichier                                        | Raison                                                                                         |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `ironrdp-pdu/src/crypto/rsa.rs`                | WALLIX et xrdp 0.9 envoient, pour la licence, une clé de 64 octets dont le premier bit est nul |
| `ironrdp-pdu/src/rdp/finalization_messages.rs` | WALLIX remplit le message « Font Map », sans usage aujourd'hui, avec d'anciennes données       |
| `ironrdp-connector/src/channel_connection.rs`  | WALLIX numérote les canaux dans l'ordre où ils sont rejoints. Cet ordre était tiré au hasard   |

Le chiffrement de la licence ne protège rien de plus que TLS, déjà en place et vérifié à cette étape.

À retirer, avec `[patch.crates-io]` dans `Cargo.toml`, quand les versions publiées suffiront. La première correction est
proposée à IronRDP par d'autres ([demande 2910](https://github.com/Devolutions/IronRDP/pull/2910)). Les tests de
`src/rdp/mod.rs` échouent, ou ne compilent plus, tant que les trois ne sont pas reprises. À chaque mise à jour d'IronRDP, ces
copies sont à remplacer aussi : une faille corrigée en amont ne le serait pas ici.
