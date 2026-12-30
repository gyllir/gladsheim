# Keep decisions and maintain a local home

Check outstanding deliveries before retrying. Back up the home before an
[upgrade](update.md) or a [retention change](data.md#apply-a-local-retention-policy).

**Contents**

- [Control and recovery](#control-and-recovery)
- [Save a closed review checkout](#save-a-closed-review-checkout)
  - [Recover unpublished Git work](#recover-unpublished-git-work)
- [Trust and data](#trust-and-data)
- [Back up and restore locally](#back-up-and-restore-locally)
- [Update the engine](#update-the-engine)
- [Retention and quarantine](#retention-and-quarantine)
- [Troubleshooting](#troubleshooting)
- [Reopen a room from an older build](#reopen-a-room-from-an-older-build)

## Control and recovery

- `history REVIEW` lists lifecycle events in review order. Use `--json`
  for stable event IDs, review positions, timestamps, job references and
  the initiating role. Roles label the local code path. They do not prove
  human identity. Older events have version 0 and an unknown actor.
  An addition shows its turn, current state and text after reveal.
  Original questions, answers and tool payloads stay out of this view.

- `pause REVIEW` prevents new starts. A running turn may finish.
  `resume REVIEW` cannot clear uncertainty.
- `lost JOB` marks a reservation uncertain and pauses the review.
  A pause after a delivery failure drops any waiting question.
  Resuming the room does not restore it.
  `recover JOB --mode manual` shows the review, commit, remaining budget
  and up to twelve recent job events in order. It omits prompt text,
  answers and session identifiers. Times are Unix seconds. The default native
  mode also checks the Codex thread when available. Claude live status
  remains unknown. Optional `--mode native-atuin` checks a captured user
  prompt against the harness, session, job and commit locally. A match
  cannot establish completion. Recovery never retries.
- Each line of the native client stream can contain up to 16 MiB including
  the newline. A final room answer can contain up to 64 KiB. Exceeding
  either limit stops the turn and reports that the output was too large.
- The engine saves a finished native answer in a private file before recording
  it in the room. It records the answer before waiting for Codex to finish
  saving the session. It retries a busy database. If the answer is still pending
  when the engine restarts, it records it once, provided the same job is
  still waiting and the room is open or blind and within its deadline.
  Recovery does not send the question to the client again. If recording fails
  again, the engine starts anyway, names the file in its log and marks the
  delivery uncertain. The file stays until you settle it with
  `gladsheim recover JOB --ended` and `gladsheim answer JOB`.
- On restart the local engine releases a queued turn only if the worker
  never claimed it and no session was recorded. The review stays paused.
  Inspect it before resuming. Claimed turns keep their budget charge.
  On restart the engine can mark a worker finished only if it stored the
  fresh client's answer and completed delivery. An interrupted turn with
  no answer leaves an active worker unknown. If `local_worker` is `unknown`,
  first verify that the client process has ended. The owner can
  then run `gladsheim recover JOB --ended`. This records the confirmation
  in the event log and marks the client as finished. It leaves delivery
  unchanged and never resends anything.
- Verify the original job, commit and transcript before entering a late
  answer with `gladsheim answer JOB - < checked.txt`. A running native
  turn rejects manual answers. After an interruption the export labels
  a manual recovery. For an unknown client, confirm its end with
  `recover JOB --ended` before entering an answer. Resume explicitly or
  stop the review.
- If no answer arrived, use `gladsheim pass JOB` after the client ends.
  In the terminal room press **k**. In the Mattermost thread use
  `!glad pass A` for seat A. An uncertain turn stays charged and is
  marked missing. It supplies no opinion or agreement. Resume the room
  explicitly. A ready turn can still be skipped for free.
- `stop REVIEW` closes the review to new answers and cancels running, queued
  or paused assignments. Published answers and points remain readable.
  Independent answers stopped before reveal stay private. After a client ends,
  use `pass JOB` to mark an uncertain answer missing, including a commissioned
  voice. The turn stays charged. The engine checks for a stop before
  completing the request to the client. If Codex confirms a start late,
  the engine asks it to interrupt that turn. It attempts to terminate
  the process group on Unix and the direct child on Windows. Detached
  helpers and remote activity may survive.
- `new --checkpoints off|manual|agent|automatic|hybrid` controls progress
  notes. Automatic snapshots record lifecycle metadata. Agent notes and
  proposals stay hidden until reveal. Use `notes REVIEW` to see them.
- Use `--json` for the versioned success envelope. Errors go to stderr
  with a nonzero exit status. Use `gladsheim help` for commands.

## Save a closed review checkout

Use a job ID from a decided, stopped or superseded review. Make sure all
writers have stopped, including any detached agent processes. Choose an
existing private directory outside the checkout and system temp storage.
The snapshot includes ignored files, which may contain secrets.

```sh
gladsheim checkout "$JOB"
gladsheim snapshot "$JOB" "$PRIVATE_BACKUPS"
# Keep the returned directory and SHA-256 receipt separately.
gladsheim verify-snapshot "$JOB" "$DIRECTORY" "$SHA256"
gladsheim restore "$DIRECTORY" "$SHA256" "$PRIVATE_RECOVERY"
```

Verification compares current worktree files with the saved copy. Later
edits or a damaged copy cause a nonzero exit. Git history, refs and
uncommitted index state are outside this comparison. Nothing is deleted.

Restore checks the manifest and file contents, then creates a fresh
directory. It never overwrites the original checkout. The result is a
file tree without Git history. The base revision identifies the original
review and may differ from edited files. Symbolic links, nested repositories
and special files are unsupported. Copies stay on disk until you remove
them. This local tool assumes trusted, idle files and private storage.
For the database and full workspaces use the offline backup command. Protect both types of copy with filesystem encryption.

### Recover unpublished Git work

When you need local commits, staged content or ignored files, use a full
rescue. `rescue list` shows checkouts of closed reviews and of stopped or
cancelled implementations. You can list and save idle checkouts while
other rooms are busy. Saving checks the tree before and after copying.
Stop writers first. Keep the original work root setting. Rescue also
recognizes review checkouts placed in the home by `restore-home`.
Choose private, durable storage outside the checkout. The copy
includes Git configuration, history, ignored files and potentially secrets.
Use only trusted, idle, self-contained repositories. Keep the returned
directory and digest in a separate location.

```sh
gladsheim rescue list
gladsheim rescue save "$JOB" "$PRIVATE_BACKUPS"
gladsheim rescue browse "$PRIVATE_RECOVERY"
```

Select a saved question by number to see its commit, changed paths and
destination. Enter cancels. **y** restores into a new directory and opens
the original review. The old checkout and the recovered files stay separate.
The picker uses receipts in the original home's `rescues/` directory.
On another machine use the independent receipt. The file restore also works
without the review database. Reopening the conversation needs that database.

```sh
gladsheim rescue restore "$DIRECTORY" "$SHA256" "$PRIVATE_RECOVERY"
gladsheim rescue quarantine "$DIRECTORY" "$SHA256"
gladsheim rescue purge "$DIRECTORY" "$SHA256"
```

These three commands preview changes. Repeat only the intended operation with
`--approve HASH` from its preview. Quarantine requires a closed review, an
idle engine, the original private home and a matching full copy. By default
it waits 90 days since the review's last event. You can save a writer's
checkout while the assignment waits for an answer. Quarantine keeps it
in place until you resolve or cancel the assignment. Both quarantine and
`retire` keep a source checkout for a queued or paused assignment until
the writer has its own copy. Purge verifies the independent
copy again and can remove only the unchanged quarantine after another 30 days.
Quarantine stays on the same file system as the working copy. You can
retry a failed move with the same rescue receipt.
Set `--days` independently on each command. Neither command deletes the rescue.
Retain the rescue, receipts and quarantine separately from offline home backups.
The operating system can evict temporary files earlier. Move important work
out of temporary storage promptly.

## Trust and data

The OS account is the trust boundary. Job scope limits cooperative clients.
Another process running as the same user can bypass that scope and read
the SQLite file. Private first answers are hidden in the ordinary interface.
[Codex file access](reviews.md#codex-file-access) limits fresh clients. Independent
model memory is never guaranteed. Each Git
working copy receives only the selected commit and its history. Local edits
stay out unless you select a snapshot that includes them. Use repositories
you trust. The pilot declines trees with submodule entries or Git LFS filter
declarations because it cannot supply those dependencies.

State lives under GLADSHEIM_HOME (default ~/.gladsheim on Unix) in plaintext.
Set this to a private absolute directory. Each reviewer gets a separate
clone under GLADSHEIM_WORK or the system temp directory. The pilot retains
these directories. Inspect them for local changes before removing them.
Temporary storage can disappear on restart. Keep all work read-only.

See [native tests and limits](development/verification.md) before trying the
experimental adapters. Results apply to the build, host and client versions
tested. Check the [Windows trial limits](install.md#windows-11-with-powershell) before
depending on a Windows build.

The pilot reports `trusted` isolation. Set GLADSHEIM_MIN_ISOLATION on the
engine or client to require a minimum. Any value other than `trusted`
(including `restricted` and `isolated`) blocks new work before cloning
or launching. This includes opening a follow-up room and starting queued
assignments. Existing reviews remain available for inspection and stop.
You can still inspect an assignment, read its history, pause it or cancel it.
This local setting assumes a cooperative owner. Turns in a [virtual machine](reviews.md#run-commands-in-a-virtual-machine)
do not change the reported level, because assignments and the engine still
run under your account.

## Back up and restore locally

Stop the engine with gladsheim shutdown and let all workers finish. Keep
the home and checkouts quiescent. Run gladsheim backup PARENT on a trusted
local filesystem outside the workspaces. Save the returned SHA-256 separately.
The private backup contains the SQLite database, global, project and retention
configuration, private Codex session history and registered Git checkouts
including implementation copies and ignored files. Protect it like the source
and conversation history. External notes and CLI credentials are excluded.
Backup and retention require idle workers. In open and blind rooms, resolve
uncertain turns first. Closed rooms may keep uncertain turns.
Backup excludes temporary answer files.
If an answer is pending, restart the engine to finish recording it first.
A missing working copy in an open or blind room stops the backup and
reports the room and path. For a closed room, the backup lists the room
and path under `missing`. The restored room keeps its history without that
copy. Implementation checkouts are still required. Links and special files
can prevent a complete backup. If a closed review copy blocks the backup,
save that directory separately with a tool that preserves links. With the
engine stopped, move the copy aside, run the backup and put it back at its
original path. The backup lists the missing copy.

Run gladsheim restore-home DIRECTORY SHA256 PARENT on the same platform.
Set GLADSHEIM_HOME to the returned new directory, inspect provider settings
and external paths, then start the engine. You can run offline maintenance
before the first start. Unfinished rooms and queued assignments start paused.
Restore clears scheduled continuations after usage limits and withdraws
queued follow-up questions. Chat deliveries awaiting publication are held.
Fresh clients start new sessions. Historical usage totals count each turn
once. Verify authority and grant note access and project work permissions
again. Use `source allow` for each project that needs it.
No previous home is overwritten. Verify with show ID before resuming.

## Update the engine

This build uses protocol 27 and database schema 16. Check the installed
binary with `gladsheim compatibility`. Follow the
[upgrade and rollback guide](update.md) before starting a new
engine. It migrates older
supported databases in a transaction on first open and refuses newer
schemas. Keep the previous binary and an offline backup together.
If an upgrade fails, keep the original files together, including SQLite
sidecars. Do not edit the version marker. Restore a verified copy to a
separate directory before retrying.

## Retention and quarantine

To trace a job or apply separate periods for conversations, decisions and
evidence, see [data flows and recovery](data.md). Start with
`gladsheim retention TICKET --inventory` while the engine is stopped.

For offline checkout quarantine, set GLADSHEIM_WORK explicitly and preview with
gladsheim retire --days 90. Only clean direct child checkouts of closed
rooms qualify. Copies that cannot be archived, including those with symbolic
links, count as skipped. Repeat with --approve HASH to move those directories into
quarantine and detach them from future backups. Room history is retained.
Keep a backup first. Inspect the quarantine before manually deleting files.
After an interruption, the next engine start or offline backup returns
working copies whose move did not commit. Leave `pending-moves.json` in
place for recovery. No timer removes working copies.

## Troubleshooting

Use `gladsheim doctor --paths` locally to locate settings, history and the default work directory for this account. Omit `--paths` before sharing diagnostics. Use `gladsheim --json doctor` in scripts.

Run gladsheim doctor before setup or while troubleshooting. It reports
local prerequisites, configuration validity, engine reachability and SQLite
header version without creating a home. If Codex is installed it runs a
local sandbox check without a login or model request. It creates a short-lived workspace
to check writing, renaming and deletion. Before cloning, the engine compares
space available on that host with an estimate for all copies. Each copy
includes the local Git store, the pinned tree, 4 KiB per entry, 20% headroom
and 2 MiB for metadata. Unknown sizes stop preparation. Actual allocation,
compression and quotas can differ. The check reserves no space. A failed
second clone discards the temporary copies before any reviewer starts. A binary on PATH does not establish
authentication. The header alone cannot verify a database or pending WAL.

## Reopen a room from an older build

Restart both the client and the engine after updating. Earlier versions
excluded individual answers from later prompts. Those exchanges remain
marked **outside room history** until the owner shares a specific one.
In an idle open thread, find its job ID with `gladsheim show THREAD_ID`.
Choose a completed exchange marked `room_reply: false`.

```sh
gladsheim share-reply JOB_ID
```

You can also use `gladsheim room --enable-native --share-reply JOB_ID`
when starting the room. This adds the question and answer to future
room history. It records the change locally without calling either model
or spending a turn. Already delivered prompts remain unchanged.
