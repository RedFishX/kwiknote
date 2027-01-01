# Privacy policy / Confidentialité

KwikNote will not transfer any information to other networked systems.
It has no account, no telemetry, no advertising and no update check.

- **Notes and settings** are stored only on your computer, in `%APPDATA%\KwikNote`
  (or next to the program if you put a `kwiknote.db` file there). They are not encrypted.
  The Microsoft Store version keeps them in its own folder,
  `%LOCALAPPDATA%\Packages\<KwikNote>\LocalState`, which Windows deletes when the app is uninstalled.
- **Backup folder**: if you choose one in the settings, KwikNote also writes copies of your notes
  there. If that folder is synchronised (OneDrive, for example), that service uploads them, not KwikNote.
- **Clipboard**: read only when you paste or press the capture shortcut.
- **Web links** in a note open in your browser, only when you click them.
- **Start with Windows** is off by default. Turning it on in the settings adds a `KwikNote`
  value under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`;
  turning it off removes it. The Microsoft Store version uses the Windows startup apps list instead.

---

KwikNote n'envoie aucune information sur Internet : ni compte, ni statistiques, ni publicité,
ni recherche de mise à jour. Les fiches et les réglages restent sur votre ordinateur, sans
chiffrement. Si vous choisissez un dossier de sauvegarde synchronisé (OneDrive par exemple),
c'est ce service qui envoie les copies. Le presse-papiers n'est lu que lorsque vous collez ou
utilisez le raccourci de capture. Un lien ne s'ouvre dans le navigateur que si vous cliquez dessus. Le lancement
avec Windows est désactivé par défaut.
