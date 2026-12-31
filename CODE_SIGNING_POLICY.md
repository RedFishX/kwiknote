# Code signing policy

**Status:** the releases published on GitHub are currently **not signed**, so Windows may
show a warning when they are started for the first time.

## Team roles

KwikNote is maintained by one person.

| Role | Who |
| --- | --- |
| Committer and reviewer | [@RedFishX](https://github.com/RedFishX) |
| Approver | [@RedFishX](https://github.com/RedFishX) |

- Changes proposed by anyone else come through pull requests and are reviewed before merging.
- Any signature added in the future must be approved manually by the approver.
- Multi-factor authentication is required on the accounts used to publish KwikNote.

## How releases are built

`kwiknote.exe` is built from the source code of this repository by its
[GitHub Actions workflow](.github/workflows/compilation.yml) on GitHub-hosted runners.
Nothing is released from a personal computer.

## Privacy

This program will not transfer any information to other networked systems.
See the [privacy policy](PRIVACY.md).

## Reporting a problem

If a file looks suspicious, please [open an issue](https://github.com/RedFishX/kwiknote/issues).
