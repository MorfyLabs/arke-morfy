# Security

Please don't report security problems in public issues. Report them privately on the
[Security tab](https://github.com/MorfyLabs/arke-morfy/security) with **Report a vulnerability**, with the app version
(Settings > About), your Windows version and the steps to reproduce.

Only the latest release is supported.

## Official downloads

This modified version of Arke is published only on [GitHub Releases](https://github.com/MorfyLabs/arke-morfy/releases). Check a
download against the SHA-256 on its release page.

## What matters for security

- It sends no telemetry.
- It contacts GitHub about once an hour to check this repository for updates, and installs only
  downloads signed with this project's update key.
- It changes the system only for what you turn on; [docs/system-changes.md](docs/system-changes.md)
  lists all of it.
- The builds aren't code-signed.