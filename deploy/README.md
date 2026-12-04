# Running the sync server

The server keeps a copy of your vaults and every earlier version of each file. The desktop app pairs with it and syncs in the background.

The image is `linux/amd64` and built for baseline x86-64, so it also runs on old CPUs. It contains only the server and the C library, with no shell or package manager. The container runs as user `10001` with a read-only root file system and no capabilities, and can write only to its state and data folders (plus a small in-memory `/tmp`).

## Requirements

- Linux on x86-64 with Docker and Docker Compose v2, reachable over your LAN or a VPN such as Tailscale or WireGuard. **Do not forward the port on your router.** The app trusts the server by its pinned key, so you need no domain and no certificate.
- A **local Linux file system** for both folders. Network shares and Docker Desktop shared folders are not supported: file locks may not work there, which can damage the database.
- At least 5 GB free on the data disk and 500 MB on the state disk. Below that, the server refuses new content.
- Btrfs is recommended for data, because the readable copy then shares space with the stored versions. Keep the whole data folder in one mount and one subvolume.

## Quick install

On the server, download the script, read it, then run it:

```bash
curl -fsSLO https://raw.githubusercontent.com/zer02dev/TitaniumWorkshop/main/deploy/install.sh
less install.sh
sudo sh install.sh
```

It checks the computer, asks which address to listen on and where to keep the data, downloads the image from `ghcr.io/zer02dev/titanium-server`, and pins it by digest in `.env`, so Docker never changes it on its own. Then it starts the server and prints a one-time pairing code. In the app, open **Sync** in the sidebar and paste the code.

To update later, run `sudo sh install.sh update`. It exports the database, keeps the previous settings in `.env.previous` and the old image on disk, and tells you how to go back if the new version does not start.

Every setting can also be passed as an environment variable, so the script can run without questions. See the top of `install.sh`.

## Manual setup

Use this to build the image yourself or to control every step.

### Building the image

Published images are built by GitHub Actions with the same checks. To build one yourself, use a development computer (macOS or Linux) with Rust, Git and Docker:

```bash
deploy/check.sh
```

It runs all the checks below and, only if they pass, saves that same image in `target/image/` and prints its name and SHA-256. A name ending in `-dev` means the image includes uncommitted changes. Some checks use temporary `--privileged` containers, so **do not run the script on a server with important data**.

Copy the file to the server over SSH, compare its checksum with the printed one, then load it:

```bash
sha256sum titanium-server-<commit>.tar.gz
docker load -i titanium-server-<commit>.tar.gz
```

### Setup

1. Create the folders. Compose never creates them, so an unmounted disk cannot be replaced by an empty folder:

   ```bash
   sudo install -d -m 755 /opt/appdata/titanium-server /opt/appdata/titanium-server/host
   sudo install -d -o 10001 -g 10001 -m 700 /opt/appdata/titanium-server/state
   ```

   The data folder must also exist, be empty before the first start, and belong to `10001:10001` with mode `700`.
2. Copy `compose.yml` and `env.example` to the server, rename the latter to `.env` and fill it in. Set `TITANIUM_IMAGE` to the name of the loaded image. Compose never downloads it.
3. Run `docker compose up -d --wait`.
4. Create a one-time code for the first administrator with `docker compose exec titanium-server titanium-server pair-admin --address <host>:8443`. Do not share the code.

## Maintenance

| Task | Command |
|---|---|
| State | `docker compose ps` and `docker compose logs --tail 50` |
| Export the database now | `docker compose exec titanium-server titanium-server export-db` |
| Check all data (server stopped) | `docker compose run --rm titanium-server verify` |
| Restore the database (server stopped) | `docker compose run --rm titanium-server restore --from /data/.server/db-export/server.db` |
| All options | `docker compose run --rm titanium-server help` |

`restore` replaces an existing database only with `--replace`, keeps the old one, and disconnects every device. Before an update, export the database and note the current image name. Keep the old image until the new one works. If an update changes the database format, going back also means restoring that export.

## Host status (optional)

`host-status.py` lets the server panel show CPU, memory, disk and backup state. It runs as root from a systemd timer and writes one small file, which the container can only read. It needs Python 3, `smartmontools` and `btrfs-progs`. Anything it cannot read is reported as unknown, never as healthy.

CPU usage is the average since the previous run, so it is unknown after the first run, after a reboot, and when the previous run was more than 30 minutes ago.

To update the script, replace only `/usr/local/lib/titanium/host-status.py`. The settings, units and container stay as they are.

Install it as `/usr/local/lib/titanium/host-status.py`, put your settings (see `host-status.example.json`) in `/etc/titanium-host-status.json`, install both `titanium-host-status` units in `/etc/systemd/system`, and enable the timer. The script and settings must be writable only by root.

## Tests

`check.sh` runs:

- the Rust tests, also on Btrfs for the server
- `test-image.sh`, which tests the saved image with this Compose file in a separate Docker
- with `--cpu` only, `test-cpu.sh`, which runs the server tests against the program from the image on an emulated Core 2 Duo. It takes the longest, so run it before a release or after changing dependencies or build settings
- `test_host_status.py` and ShellCheck

To test a running server from another computer, copy a new `pair-admin` code and pass it on standard input. On macOS, from the repository folder:

```bash
pbpaste | cargo run --release -p titanium-client --example check_server
```

This syncs test files between two temporary devices, prints the times and checks the results. It refuses to run if the server has any vault other than its own test vaults. Each run leaves a test vault and an administrator device on the server, so **use a separate test instance**. The access tokens are never saved.
