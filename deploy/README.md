# Running the sync server

> The desktop app does not use the server yet. Use it with test data only.

The image is `linux/amd64` and built for baseline x86-64, so it also targets old CPUs. It contains only the server and the C library, with no shell or package manager. The container runs as user `10001` with a read-only root file system and no capabilities, and can write only to its state and data folders (plus a small in-memory `/tmp`).

## Requirements

- Linux with Docker Compose, and access over your LAN or VPN. **Do not forward the port on your router.**
- A **local Linux file system** for both folders. Network shares and Docker Desktop shared folders are not supported: file locks may not work there, which can damage the database.
- At least 5 GB free on the data disk and 500 MB on the state disk. Below that, the server refuses new content.
- Btrfs is recommended for data, because the readable copy then shares space with the stored versions. Keep the whole data folder in one mount and one subvolume.

## Setup

1. Create the folders. Compose never creates them, so an unmounted disk cannot be replaced by an empty folder:

   ```bash
   sudo install -d -m 755 /opt/appdata/titanium-server /opt/appdata/titanium-server/host
   sudo install -d -o 10001 -g 10001 -m 700 /opt/appdata/titanium-server/state
   ```

   The data folder must also exist, be empty before the first start, and belong to `10001:10001` with mode `700`.
2. Copy `compose.yml` and `env.example` to the server, rename the latter to `.env` and fill it in. Use an image **digest**, not a tag.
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

`restore` replaces an existing database only with `--replace`, keeps the old one, and disconnects every device. Before an update, export the database and note the current digest.

## Host status (optional)

`host-status.py` lets the server panel show disk and backup state. It runs as root from a systemd timer and writes one small file, which the container can only read. It needs Python 3, `smartmontools` and `btrfs-progs`. Anything it cannot read is reported as unknown, never as healthy.

Install it as `/usr/local/lib/titanium/host-status.py`, put your settings (see `host-status.example.json`) in `/etc/titanium-host-status.json`, install both `titanium-host-status` units in `/etc/systemd/system`, and enable the timer. The script and settings must be writable only by root.

## Tests

`test-image.sh` tests an image with this Compose file, `test-cpu.sh` runs the server tests on an emulated Core 2 Duo, and `test_host_status.py` tests the status script. GitHub Actions runs all three, plus the server tests on Btrfs. Images are published only manually, after the same checks.
