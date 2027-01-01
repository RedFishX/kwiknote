# KwikNote

**English** · [Français](README.fr.md)

A personal knowledge base for Windows with instant search. A single `kwiknote.exe`: no
installer, no administrator rights. Nothing is ever sent over the Internet.

![The KwikNote window](docs/window.png)

The interface is in English or French, depending on the Windows display language.

## Download

[Latest release](https://github.com/RedFishX/kwiknote/releases/latest): download
`kwiknote-windows.zip`, extract it, then run `kwiknote.exe`.

The program is not signed, so Windows may show a warning the first time.

See also: [Code signing policy](CODE_SIGNING_POLICY.md) · [Privacy](PRIVACY.md)

## Usage

- **Ctrl+Alt+K**, from anywhere: opens the quick bar.
- **Ctrl+Alt+N**, from anywhere: creates a note with the text or image you just copied.
- Both shortcuts can be changed in *Settings*.
- **Closing the window** does not quit the app: it stays near the clock. To quit, right-click its icon or use the button in *Settings*.
- Notes are saved automatically half a second after the last keystroke.

| Key | Action |
|---|---|
| Up / Down | choose a note |
| Enter (quick bar) | open the note in the full window |
| Ctrl+Enter (quick bar) | copy the text and close |
| Esc (quick bar) | close |
| Right-click on a note | pin, copy text, delete |
| Ctrl+V in a note | paste text or an image |
| Ctrl+N | new note (uses the search as its title when there are no results) |
| Ctrl+F or Ctrl+K (full window) | go to the search box |

## Formatting

Text is formatted as you type: `# heading`, `## subheading`, `` `code` ``, code blocks between
two lines of three backticks, and clickable checkboxes with `- [ ] `. The symbols only show on
the line you are editing. *Copy* copies a code block.

Paste a screenshot with Ctrl+V, or drag an image file onto the window. Click an image to enlarge
it. Images are stored with the notes.

Pinned notes stay at the top of the list.

## Search

- Accents and case are ignored: `resume` finds “Résumé”.
- Every word must be present, but the start of a word is enough: `vpn rest`.
- `#hr` only shows notes tagged “hr”; clicking a tag in a note does the same search.
- Typos are corrected when nothing matches.

## Your data

Notes are in `%APPDATA%\KwikNote\kwiknote.db` (SQLite), with one copy per day in `backups`
(`sauvegardes` in French, or if it already exists). The last 7 copies are kept, or 3 above 50 MB.
If there is a `kwiknote.db` file next to the program, it is used instead (USB stick).

**Backing up elsewhere:** in *Settings*, choose a folder (OneDrive, a USB stick…). KwikNote keeps
the same copies there, updated when you close the window.

**Recovering notes or changing computers:** *Import*, then choose a backup (`.db`) or `.md` or
`.txt` files. Notes are added, nothing is replaced, and identical notes are skipped.

## Updating

KwikNote never checks for updates. Click *Quit* in *Settings*, replace `kwiknote.exe` with the new
one, and start it again. Your notes and settings are kept.

## Uninstalling

Turn off *Start KwikNote with Windows* in *Settings* if it is on, click *Quit*, then delete
`kwiknote.exe`. To delete your notes as well, delete the `%APPDATA%\KwikNote` folder.

**Microsoft Store version:** notes are kept in a folder reserved for the app (*Open folder* in
*Settings*), which Windows deletes when the app is uninstalled. Click *Export* first and copy the
folder elsewhere, or choose a backup folder.

## Building

On Windows: `cargo build --release`. From Linux, with `gcc-mingw-w64-x86-64`:
`cargo build --release --target x86_64-pc-windows-gnu`.

Microsoft Store package, on Windows: `store/paquet.ps1 -Exe kwiknote.exe`.

Tests: `cargo test`. Speed test: `cargo test --release -- --ignored --nocapture bench`.

The comments in the code are in French. Interface text is written in both languages side by side,
with `tr("English", "Français")`; the language is chosen in `src/lang.rs`.

## License

MIT, see `LICENSE`. Embedded fonts: Inter and JetBrains Mono (OFL), and Material Symbols icons
(Apache 2.0); their licenses are in `assets/fonts`.
