# KwikNote

[English](README.md) · **Français**

Base de connaissances personnelle pour Windows, à recherche instantanée. Un seul
`kwiknote.exe`, sans installation ni droits administrateur. Aucune donnée n'est
envoyée sur Internet.

![La fenêtre de KwikNote](docs/apercu-fenetre.png)

L'interface est en français ou en anglais, selon la langue de Windows.

## Télécharger

[Dernière version](https://github.com/RedFishX/kwiknote/releases/latest) : télécharger
`kwiknote-windows.zip`, l'extraire, puis lancer `kwiknote.exe`.

Voir aussi : [Code signing policy](CODE_SIGNING_POLICY.md) · [Confidentialité](PRIVACY.md)

## Utilisation

- **Ctrl+Alt+K**, depuis n'importe où : ouvre la barre rapide.
- **Ctrl+Alt+N**, depuis n'importe où : crée une fiche avec le texte ou l'image que tu viens de copier.
- Les deux raccourcis se changent dans *Réglages*.
- **Fermer la fenêtre** ne quitte pas l'app : elle reste près de l'horloge. Pour quitter : clic droit sur l'icône, ou bouton dans *Réglages*.
- Les fiches sont enregistrées automatiquement une demi-seconde après la dernière frappe.

| Touche | Action |
|---|---|
| Haut / Bas | choisir une fiche |
| Entrée (barre rapide) | ouvrir la fiche dans la fenêtre complète |
| Ctrl+Entrée (barre rapide) | copier le contenu et fermer |
| Échap (barre rapide) | fermer |
| Clic droit sur une fiche | épingler, copier le texte, supprimer |
| Ctrl+V dans une fiche | coller du texte ou une image |
| Ctrl+N | nouvelle fiche (reprend la recherche comme titre s'il n'y a aucun résultat) |
| Ctrl+F ou Ctrl+K (fenêtre complète) | aller à la recherche |

## Mise en forme

Le texte est mis en forme pendant la frappe : `# titre`, `## sous-titre`, `` `code` ``,
blocs de code entre deux lignes de trois accents graves, et cases à cocher cliquables avec `- [ ] `.
Les symboles n'apparaissent que sur la ligne en cours de frappe. *Copier* copie un bloc de code.

Une capture d'écran se colle avec Ctrl+V ; un fichier image se glisse sur la fenêtre. Un clic
agrandit l'image. Les images sont enregistrées avec les fiches.

L'épingle garde une fiche en haut de la liste.

## Recherche

- Accents et majuscules ignorés : `conges` trouve « Congés ».
- Tous les mots doivent être présents ; un début de mot suffit : `vpn redem`.
- `#rh` limite aux fiches portant l'étiquette « rh » ; un clic sur l'étiquette d'une fiche fait la même recherche.
- Une faute de frappe est corrigée quand rien ne correspond.

## Données

`%APPDATA%\KwikNote\kwiknote.db` (SQLite), avec une copie par jour dans `sauvegardes`
(ou `backups` si Windows est en anglais). Les 7 dernières sont gardées, ou 3 au-delà de 50 Mo.
Si un fichier `kwiknote.db` se trouve à côté de l'exe, c'est lui qui est utilisé (clé USB). Au premier lancement, les fiches de l'ancienne version (Mémo)
sont copiées depuis `%APPDATA%\Memo`, qui reste intact.

**Sauvegarder ailleurs :** dans *Réglages*, choisir un dossier (OneDrive, clé USB…). KwikNote y
garde les mêmes copies, mises à jour quand la fenêtre se ferme.

**Récupérer ou changer d'ordinateur :** *Importer*, puis choisir une sauvegarde (`.db`) ou des
fichiers `.md` ou `.txt`. Les fiches sont ajoutées, rien n'est remplacé, et celles qui existent
déjà à l'identique sont ignorées.

## Mettre à jour

KwikNote ne cherche pas de mise à jour. Cliquer sur *Quitter* dans *Réglages*, remplacer
`kwiknote.exe` par le nouveau, puis le relancer. Les fiches et les réglages sont conservés.

## Désinstaller

Décocher *Lancer KwikNote avec Windows* dans *Réglages* si l'option est active, cliquer sur
*Quitter*, puis supprimer `kwiknote.exe`. Pour effacer aussi les fiches, supprimer le dossier
`%APPDATA%\KwikNote`.

**Version du Microsoft Store :** les fiches sont dans un dossier réservé à l'app (*Ouvrir le
dossier* dans *Réglages*). Windows l'efface à la désinstallation : cliquer d'abord sur
*Exporter*, puis copier le dossier ailleurs, ou choisir un dossier de sauvegarde.

## Compiler

Sous Windows : `cargo build --release`. Depuis Linux, avec `gcc-mingw-w64-x86-64` :
`cargo build --release --target x86_64-pc-windows-gnu`.

Paquet du Microsoft Store, sous Windows : `store/paquet.ps1 -Exe kwiknote.exe`.

Tests : `cargo test`. Mesure de vitesse : `cargo test --release -- --ignored --nocapture bench`.

## Design et polices

La fenêtre dessine elle-même ses boutons ; elle se déplace par la bande du haut et se
redimensionne par les bords. Le verre
dépoli de la colonne est une image livrée avec l'app (`assets/fond.png`).

Polices embarquées : Inter et JetBrains Mono (licence OFL, textes dans `assets/fonts`),
icônes Material Symbols (licence Apache 2.0).

## Licence

MIT, voir `LICENSE`. Les polices et les icônes gardent leur propre licence (`assets/fonts`).
