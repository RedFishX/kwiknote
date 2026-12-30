# Code signing policy

**Status:** KwikNote is applying to the [SignPath Foundation](https://signpath.org/)
open source program. Until the application is accepted, releases are **not signed**.
Once it is accepted, the following will apply:

> Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Team roles

KwikNote is maintained by one person.

| Role | Who |
| --- | --- |
| Committer and reviewer | [@RedFishX](https://github.com/RedFishX) |
| Approver | [@RedFishX](https://github.com/RedFishX) |

- Changes proposed by anyone else come through pull requests and are reviewed before merging.
- Every signing request is approved manually by the approver.
- Multi-factor authentication is required on the GitHub and SignPath accounts of everyone listed above.

## What is signed

Only `kwiknote.exe`, built from the source code of this repository by its
[GitHub Actions workflow](.github/workflows/compilation.yml) on GitHub-hosted runners.
Nothing is built or signed from a personal computer.

## Privacy

This program will not transfer any information to other networked systems.
See the [privacy policy](PRIVACY.md).

## Reporting a problem

If a signed file looks suspicious, please [open an issue](https://github.com/RedFishX/kwiknote/issues).
Signing will be suspended while the report is investigated.
