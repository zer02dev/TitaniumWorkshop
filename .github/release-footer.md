## Updating

If you already have the app, it offers this update a few seconds after it starts. You can also check in Settings → About → Check for updates. The app saves your open changes before it restarts.

## Which file to download

| System | File |
|---|---|
| macOS, Apple Silicon (M1 and newer) | `…_aarch64.dmg` |
| macOS, Intel | `…_x64.dmg` |
| Windows, 64-bit | `…_x64-setup.exe` (or the `.msi`) |
| Windows 10, 32-bit | `…_x86-setup.exe` (or the `.msi`) |
| Linux | `.AppImage` (updates automatically), `.deb` or `.rpm` |
| Android 10 or newer (arm64), early preview | `…_android.apk` |

The `.tar.gz`, `.zip`, `.sig` and `latest.json` files are used by the app's updater; you don't need to download them.

**Android:** open the `.apk` on the phone and allow installs from your browser or file manager when asked. For updates, add the app in [Obtainium](https://obtainium.imranr.dev/) with the source `github.com/zer02dev/TitaniumWorkshop` and the APK filter `\.apk$`, or install each new APK over the old one.

## First launch

The installers are not signed with a paid certificate, so your system warns you once:

- **macOS:** open the app, then go to System Settings → Privacy & Security and click **Open Anyway**. If macOS says the app is damaged, run `xattr -dr com.apple.quarantine /Applications/TitaniumWorkshop.app`.
- **Windows:** if SmartScreen appears, click **More info → Run anyway**.

To sync between computers, [install the server](https://github.com/zer02dev/TitaniumWorkshop/blob/main/deploy/README.md#quick-install) on an always-on Linux machine.

Keep a backup of your vault; this is still an alpha.
