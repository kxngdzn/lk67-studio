# Code signing policy

**Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).**

This policy covers Windows executables distributed by the [LK67 Studio project](https://github.com/kxngdzn/lk67-studio). SignPath signing is being prepared. Existing releases, including v0.2.1, are unsigned; when signing is enabled, Windows will show **SignPath Foundation** as the publisher.

## Artifacts covered

- Only the `lk67-studio-v<version>-windows-x64.exe` release asset built from this repository's source is eligible for signing.
- The artifact must be produced by the GitHub Actions workflow in [`.github/workflows/windows-release.yml`](.github/workflows/windows-release.yml) on a GitHub-hosted Windows runner.
- The workflow runs the tests, builds with Cargo, validates the Windows product and version metadata, and uploads the unsigned executable as a workflow artifact. The current workflow does not publish a GitHub Release or submit anything to SignPath.
- Every signing request is manually reviewed and approved. Local builds, binaries from forks, third-party binaries and modified executables are not signed.
- Release notes identify signed releases and their SHA-256 digest. Authenticode signatures identify SignPath Foundation as the publisher.

## Team roles

LK67 Studio currently has one maintainer:

| Role | Member | Responsibility |
| --- | --- | --- |
| Author / committer | [@kxngdzn](https://github.com/kxngdzn) | Owns and maintains the repository, source code and build scripts. |
| Reviewer | [@kxngdzn](https://github.com/kxngdzn) | Reviews every pull request from outside contributors before merge. |
| Approver | [@kxngdzn](https://github.com/kxngdzn) | Reviews and manually approves each SignPath signing request. |

The repository owner also controls the SignPath organization and signing subscription. Multi-factor authentication is mandatory for GitHub and SignPath access for everyone involved in authoring, reviewing or approving releases.

## Privacy policy

LK67 Studio has no user accounts, telemetry, analytics, advertising or crash reporting.

### Data stored on the computer

Settings, profiles, macros and application state are stored locally under `%APPDATA%\LK67 Studio\`. The folder also contains downloaded update files and `update.log` when those features are used. The application does not upload these files.

Screen-follow and music-reactive lighting read the selected display or audio device locally in memory. Captured pixels and audio samples are not saved or transmitted. Keyboard input is processed locally for remapping, macros and the key tester; recorded macros are saved only to the local configuration.

### Network access

- **Automatic update check:** on launch, the app sends an HTTPS request to the GitHub Releases API at `api.github.com/repos/kxngdzn/lk67-studio/releases/latest`. The request identifies only the application and version in its `User-Agent` header (`LK67-Studio/<version>`). It does not include keyboard data, user files, a machine identifier or an account identifier.
- **Update download:** downloading an update is a separate action initiated by the user. The executable is fetched from `github.com` and verified against the release's SHA-256 digest before installation.
- **No other network services:** the app does not contact SignPath at runtime and does not send usage data anywhere else.
- GitHub receives standard request metadata such as the connecting IP address and request time under the [GitHub General Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

The launch update check is the only automatic network request. It can be prevented by blocking the application in Windows Firewall; the rest of the app continues to work offline.

## System changes

- The app communicates with the connected LK67 keyboard through its HID interface to apply lighting, key assignments and macros. Dry-run mode is enabled by default, so no writes are sent until the user turns it off.
- While running, the app installs a low-level keyboard hook for software remapping, hotkeys and the key tester. The hook is removed when the process exits.
- The app does not install a driver, Windows service or startup entry, and does not request administrator privileges.
- An update replaces the application executable only after the user chooses to install it, then relaunches the app. The configuration folder is retained.

## Uninstall

LK67 Studio is portable and has no installer.

1. Quit the app from its tray menu.
2. Delete `lk67-studio.exe` from the folder where it was placed.
3. Optionally delete `%APPDATA%\LK67 Studio\` to remove profiles, macros, settings, logs and cached update files.

The keyboard keeps the last keymap and lighting written to it. Reset those settings in the app before removing it if the keyboard should return to its previous configuration.

## Contact

Questions about this policy can be opened as an issue at <https://github.com/kxngdzn/lk67-studio/issues>.
