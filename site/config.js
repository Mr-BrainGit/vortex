/*
 * Le seul fichier à modifier pour les liens du site.
 *
 * depot :    adresse du dépôt GitHub. Vide, les boutons GitHub et de téléchargement affichent « bientôt ».
 * version :  version publiée dans les « Releases » du dépôt, sans le « v ». À changer à chaque publication.
 * fichiers : nom de chaque installateur, où {version} est remplacé. Un nom vide affiche « bientôt ».
 */
window.VORTEX = {
  depot: 'https://github.com/Mr-BrainGit/vortex',
  version: '0.1.0',
  fichiers: {
    macos: 'Vortex_{version}_universal.dmg',
    windows: 'Vortex_{version}_x64-setup.exe',
    'windows-msi': 'Vortex_{version}_x64_fr-FR.msi',
    'linux-deb': 'Vortex_{version}_amd64.deb',
    'linux-rpm': 'Vortex-{version}-1.x86_64.rpm',
    'linux-appimage': 'Vortex_{version}_amd64.AppImage',
  },
};
