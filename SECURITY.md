# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for a security problem.

Report it privately through GitHub instead: open the repository's **Security** tab and choose **Report a vulnerability**, or go straight to [the reporting form](https://github.com/zer02dev/TitaniumWorkshop/security/advisories/new). Only the maintainer can see the report.

Please include:

- which part is affected (desktop app, sync server, MCP server, install script, updater),
- the version or commit,
- steps to reproduce, and what an attacker could do with it.

TitaniumWorkshop is maintained by one person in their free time. I aim to reply within 7 days and to fix confirmed problems in the next release. Once a fix is out, the advisory is published with credit to you, unless you prefer to stay anonymous.

## Supported versions

The project is in alpha. Only the **latest release** receives security fixes. The app checks for updates at startup, and the server updates with `sudo sh install.sh update`.

## Scope

In scope:

- **Desktop app:** reading or writing files outside the vault, running code from vault content (Markdown, Canvas, attachments), leaking data to the network.
- **Sync server and client:** access without a valid device token, reading or changing another vault, bypassing the pinned server key, damaging stored versions or the database.
- **MCP server:** actions beyond the permissions set in Settings, such as writing with read-only access or deleting files.
- **Updates and installation:** installing an update that is not signed with the project's key, problems in `deploy/install.sh` or the server image.

Out of scope:

- a server exposed directly to the internet, against the [deployment guide](deploy/README.md),
- data an AI assistant sends to its provider after you allowed it to read the vault,
- an attacker who already controls your computer or your user account,
- vulnerabilities in dependencies with no impact on this project (please report those upstream).

## How the app protects your data

- Vault files stay on your disk. Paths are checked so they cannot leave the vault, and deleted items go to a trash folder.
- The app trusts the sync server by its pinned key, not by a certificate authority. Device tokens are kept only in the system password store.
- The server runs as an unprivileged user in a read-only container with no capabilities, and keeps every file version.
- MCP access is off by default, and reading and writing are allowed separately.
- Updates are verified with the project's signing key before they are installed.
