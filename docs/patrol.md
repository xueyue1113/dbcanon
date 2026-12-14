# Patrol, Archives and Notifications

`dbcanon patrol` is a read-only scheduled check that records a lightweight archive
of the scanned metadata, diffs it against the previous entry, and optionally commits
the archive to git and sends a notification.

## What a patrol run does

1. Reads the project snapshot (or scans the database again, depending on the flags).
2. Compares it with the newest entry under `archives/`.
3. Writes `archives/<entry-id>/snapshot.json`, `diff.md` and `issues.md`.
4. Prunes older entries down to the retention limit; pinned entries are never pruned.
5. Optionally runs `git commit` inside the project with a templated message.
6. Optionally dispatches an email or webhook notification, subject to the trigger policy.

Nothing is ever written to the target database. Archives are plain files that can be
reviewed, committed and diffed like any other artefact.

## CLI usage

```bash
dbcanon patrol run --project-dir ./my-project --archive-dir ./my-project/archives --git
dbcanon patrol list --archive-dir ./my-project/archives
dbcanon patrol diff --archive-dir ./my-project/archives <from-id> <to-id>
dbcanon patrol star --archive-dir ./my-project/archives <entry-id>
```

## Desktop equivalent

The desktop app exposes the same behaviour from **Patrol & Archives**:

- schedule toggle, interval, retention and the archive directory
- *Run patrol now*, the archive timeline, two-entry comparison and pin protection
- generated OS schedules (Windows Task Scheduler PowerShell, macOS `launchd`,
  Linux `systemd` unit plus timer) written to `<project>/.dbcanon/schedule/`
- an email digest preview that renders the real message without configuring SMTP

## Automatic runs

Two independent mechanisms keep patrol running, and they can be used together:

1. **While the desktop app is open**, a background scheduler checks every minute
   whether any saved project with patrol enabled has reached its next run time and
   executes it. A failed run is retried at most every ten minutes instead of on every
   tick. A tray icon mirrors the app: left click restores the window, the menu offers
   *open*, *run patrol for the current project* and *quit*.
2. **While the app is closed**, the exported OS schedule takes over. It requires the
   `dbcanon` CLI on the machine: the desktop writes the absolute path it detected
   (`DBCANON_CLI_PATH` or `PATH`) into the generated script and refuses to export
   anything when no CLI is found, so a broken schedule is never handed out.

The exported scripts call `dbcanon patrol run --project-dir <dir> --archive-dir <dir> --git`.

## Notification secrets

SMTP passwords and webhook URLs are stored in the OS keyring under the service
`dbcanon-notify`. The configuration file never holds them, and the desktop UI only
shows a masked URL such as `https://open.feishu.cn/…`.

Trigger policy defaults: notify on new issues and on structural changes, skip the
very first baseline so a fresh project does not send noise.
