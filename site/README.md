# Site de présentation de Vortex

Page statique, sans dépendance ni étape de construction. Ouvrir `index.html` suffit pour la voir.

En ligne : https://mr-braingit.github.io/vortex/. Chaque modification de `site` poussée sur `master` la met à jour
(`.github/workflows/site.yml`).

## Changer de version

Tout se règle dans `config.js` : l'adresse du dépôt, la version publiée et le nom des installateurs.
Après chaque publication, changer `version`.

## Fichiers

- `index.html` : textes et structure
- `style.css` : couleurs, mise en page, version mobile
- `site.js` : liens, parallaxe et spirale. Le mouvement est coupé si le système demande de le réduire.
- `assets/captures` : vraies captures de l'interface (phase 7), avec des serveurs fictifs
- `assets/polices` : Funnel Display et Funnel Sans, licence SIL Open Font

Quand un protocole de la section « D’autres protocoles arrivent » est livré, le retirer de cette liste.
