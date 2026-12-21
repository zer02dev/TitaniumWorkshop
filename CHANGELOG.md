# Changelog

What changed in each release. The section for a version is also shown in the app's update window, so write it for users: what is new, what is fixed, what to watch out for.

Format: one `## <version>` heading per release, newest first. The release workflow refuses to build a version without a section here. Collect changes under `## Unreleased` and rename it to the version when you release.

## 0.1.6 - 2026-12-21

- Windows: there is now an installer for 32-bit Windows 10, `TitaniumWorkshop_<version>_x86-setup.exe`, for older tablets and laptops that can't run the 64-bit version. If your Windows is 64-bit, keep using the `x64` installer.

## 0.1.5 - 2026-12-08

- Android: the app no longer closes when you open the QR code scanner to pair the phone. This affected the APK from the 0.1.4 release (the box-code scanner was affected the same way).
- Android: the phone's back button closes the QR code scanner and the box-code scanner and turns the camera off. Before, it sent the app to the background with the camera still on.
- Android: the box-code scanner reads each frame faster, and tapping Scan while it is already scanning shows the result of the next scan instead of doing nothing.
- Server → Devices now lists only connected devices. A device you disconnect disappears from the list right away; the server's events still show its name.

## 0.1.4 - 2026-12-07

- New Android app (early preview): the same app on your phone, with full sync to your own server. It is in every release as `TitaniumWorkshop_<version>_android.apk`, for Android 10 or newer (arm64), and new versions install over the old one. To get updates automatically, add the app in Obtainium with the source `github.com/zer02dev/TitaniumWorkshop` (see Download in the README). Pair the phone by scanning the QR code shown on your computer in Server → Add device. You can still paste the code by hand. The phone reaches the server over your home network or your own VPN, the same way a laptop does.
- On a phone, vaults live in the app's private storage. A vault that isn't linked to a server is deleted when you uninstall the app, and no backup includes it.
- Server → Add device now also shows the pairing code as a QR code. It is shown only on screen and is valid once, for 10 minutes.
- Android: a phone layout. The five main modules (Tasks, Parts, Log, Notes, Storage) are in a bar at the bottom, and the rest (overview, planning, specs, budget, Canvas, files, search, sync, settings) is under "More". Projects, regions and vaults are in the menu at the top left. An item's details open full screen, and the phone's back button closes them, then goes back to the region and the project. Settings and the server panel fill the screen, with tabs in a row at the top.
- Android: photos straight from the camera. Text fields (log, parts, expenses, storage places) have a camera button next to "Add photo", and a storage place's main photo can be taken with the camera or picked from the gallery. Photos are saved in the region's files, as before.
- Android: scan a box code. The camera button next to the code search in Storage opens a live camera view with a frame. Point it at a handwritten code: it scans on its own every second and opens the box as soon as the code matches exactly, or tap Scan to see the closest matching places. The text is read on the phone, without the internet, and nothing is saved; reading mistakes between similar characters (1/7, 0/D) are tolerated.

## 0.1.3 - 2026-12-07

- New Storage module: keep track of where things are, such as parts from an engine teardown. Add shelf units, shelves, boxes and drawers, put one inside another, and describe the contents with text and photos. Each place can have a main photo, shown as a thumbnail in the list, in the place's details and next to "Stored in" on parts. Each place gets a short code (for example `K7M`) to write on the box with a marker. Codes skip characters that are easy to mix up (O/0, I/1, S/5, B/8, Z/2) and are unique in the whole vault.
- Find a box by its code in the Storage tab or in the search window (⌘K). A slightly misread code, such as `K1M` or `R0-3`, still finds the closest box.
- Parts: a new "Stored in" field links a part to its place in storage, and the parts table shows the box code. New status "Removed" for parts taken off the car and kept; like returned parts, they don't count towards the build cost, but they stay on the list as normal rows. Tick "Hide removed" in Parts to hide them from the table and the board.
- AI (MCP): assistants can create and read storage places and find them by code with the new `find_code` tool.

## 0.1.2 - 2026-12-06

- Tasks: you can now add your own Kanban columns, such as "Cancelled", and rename, reorder or delete any column in Settings → Modules → Task columns (or with the Columns button on the board). Mark one or more columns as done: their tasks are never overdue and count towards plan progress. When you delete a column, you choose where its tasks go. Existing vaults keep the four default columns.

## 0.1.1 - 2026-12-05

- The interface is now in English and Polish. It follows your system language, and you can change it in Settings → Appearance and language.
- Fixed: a plan option whose name contains `\|` no longer breaks the table in the decision note made from the plan.

## 0.1.0 - 2026-12-05

First public alpha.

- Projects split into regions, each with tasks, notes, planning, parts, log, specs, budget, Canvas boards and files
- Rich Markdown editor with tables, callouts, formulas and `[[links]]`, compatible with Obsidian
- Optional self-hosted sync server with a one-command install script
- Built-in MCP server for AI assistants, off by default
- Automatic updates from GitHub Releases
- The interface is in Polish; English is coming
