# Changelog

What changed in each release. The section for a version is also shown in the app's update window, so write it for users: what is new, what is fixed, what to watch out for.

Format: one `## <version>` heading per release, newest first. The release workflow refuses to build a version without a section here. Collect changes under `## Unreleased` and rename it to the version when you release.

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
