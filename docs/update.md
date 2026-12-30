# Test an upgrade in a second home

Keep the previous binary, home, workspaces and credentials available.
Give each engine a separate home and work directory. Stop the chat bridge
and let active providers finish before switching. Inventory every machine
using the current client. An earlier client without this command is legacy.

    gladsheim --json compatibility
    gladsheim compatibility --peer server --peer laptop=12/9 --peer desktop=legacy

A bare host name is asked over SSH (BatchMode) for its own report. It shows
`unreachable` without an answer, `missing` without `gladsheim` on that host's
PATH and `legacy` for a client without this command. All three block.

## Check Codex before the first turn

Run `gladsheim doctor` as the engine owner. Update Codex if the sandbox
check fails. Use a ChatGPT file login as described in
[Codex file access](reviews.md#codex-file-access). Fresh clients no longer
load the owner's `~/.codex/AGENTS.md`, skills or MCP servers. When you
resume a room, Gladsheim updates its private Codex config to keep skills
from `~/.agents/skills` out of the prompt. Fresh Claude
clients no longer load `~/.claude/CLAUDE.md`, user settings or any hooks. Commit
[project instructions](reviews.md#project-instructions) instead. When you continue an older session,
the engine copies only its matching session file from the owner's
`CODEX_HOME` (default `~/.codex`) if present. The original stays there.

## Check the versions before switching

Expect **protocol 28 and schema 16** (`28/16`) from this build. The report
describes the binary. Use `gladsheim --json doctor` to inspect the selected
home's database header. A new home may have no database yet.

Protocol 28 adds the [Gjallarhorn check](assignments.md#check-commands-and-edits-with-gjallarhorn)
of a project. An older engine refuses a permission with one. Before you go back to an
older build, withdraw such permissions: it would ignore the check.
After this update Claude also has a [sandboxed shell](assignments.md#what-the-writer-can-run)
in assignments you approved earlier. Cancel them first if you do not want that.

Protocol 27 lets the Mattermost bridge check a waiting question before it takes
it. Restart the engine and the bridge together. An older engine refuses the
request, and the question stays in place.

Protocol 26 records the commit made when you [adopt accepted work](assignments.md#take-accepted-work-into-your-repository).
Restart the engine before adopting. An older engine refuses the record, and the new branch is
removed again. Branches adopted earlier keep their commit and can still be handed over.
It also adds the [setup command](assignments.md#prepare-a-fresh-checkout) of a project.
An older engine refuses a permission with one.
Scheduling a [continuation after a usage limit](reviews.md#provider-limits) needs it too.

Protocol 25 adds `gladsheim vm`. Update the engine before switching a room to
[virtual machines](reviews.md#run-commands-in-a-virtual-machine). Rooms you do not switch
run as before. The database stays on schema 16. An older engine ignores the choice and
starts every turn without a VM.

Protocol 24 lets a check compare two published paragraphs. Update the engine before using `--against`.

Protocol 23 adds `gladsheim delegate`. Update the engine before handing
over work. Finish active assignments before switching binaries. Keep the
matching build for review and adoption of a session's snapshot.

Protocol 22 adds `gladsheim add`. Update the engine before sending an
addition to a running fresh client. The engine must also give the running
session seat A and disable questions between participants when opening a
second opinion.
Update the engine before using `gladsheim second` with this client.

Keep the previous programs and matching backups of both the engine home
and the bridge database. Update engine, clients and the complete bridge
together, including `fresh.py`, `steps.py` and `successor.py`. Follow the
[host rollout instructions](mattermost/setup.md#roll-out-a-new-build-on-the-host)
for an existing systemd installation.

The engine migrates supported older databases on first open. There is no
need to install each intermediate build. Schema 13 introduced one-off
reviews, decision steps and linked follow-up rooms. Schema 14 adds
[provider notices](reviews.md#provider-limits) to turns and work steps.
Old turns have no retrospective usage information. A protocol match alone
cannot distinguish 17/13 from 17/14.

Protocol 18 and schema 15 move the rules of a conversation from the bridge
into the engine: who a room was opened with, which action is possible now,
the one waiting question, quotes and project approvals. The bridge keeps
threads, cards and wording. Let the running round finish before updating:
a waiting question, an open quote and an open preview from the old bridge
are not taken over. The new bridge hands the recipients, limits and project
of its older rooms to the engine on its first run.

Schema 16 lets a room take over more than one point from the previous
version and stores the base of a review. Older programs refuse the migrated
database, so a rollback needs the backup made before the update.
The bridge now requires `shared_defaults` in `room.json`; see
[one settings file](mattermost/setup.md#one-settings-file-for-the-terminal-and-chat).

Protocol 12 and schema 9 introduced local checkout identity for reviews.
An existing Git room without
a recorded checkout remains readable. To share it as a new channel thread,
open a fresh review from a pinned checkout. Old rooms already linked to a
channel keep their link. An older client can still read basic conversations. A newer room displays
`Engine mismatch` when attached to it. Finish any active work, close the
room, run `gladsheim shutdown` for that home, back up, and reopen with the
new build. To try the new version without changing the existing installation,
use a separate private home and workspace.

The report checks local Git support for `--no-lazy-fetch` and names
incompatible devices. If the check fails, update Git on that machine first.
For instance, Git 2.43.0 on Ubuntu 24.04 failed this check. Only named devices are compared.
An old client may read basic discussions while the newer engine rejects
its implementation commands. Keep using the previous installation for work
until the named devices have matching clients. Never share SQLite over a
network.

## Recover from a failed rollout

`scripts/rollout.sh` stops both units before it backs up the databases
with SQLite. It checks both backups and starts the new engine on a
temporary copy of the engine backup without `--enable-native`. It opens
each room and shuts down the test engine before switching programs.
If the rollout fails or is interrupted before the new programs are in
place, the script restarts only the services that were running before.

The engine service can start approved work before it accepts commands.
If its check fails, the script leaves the bridge stopped. Keep the new
programs and both databases. Do not restore the backups. Check the logs
and delivery records, fix the cause and start the engine before the bridge.

The script starts the bridge only after the engine passes its checks.
It waits for the bridge to replace `mattermost.json` after checking the
private channel. It checks each unit separately. If this fails, the script
stops the bridge and keeps the new programs and both databases. The bridge
may already have sent messages or started turns. Keep their receipts.

    journalctl --user -u gladsheim-mattermost.service -u gladsheim-engine.service

Check the channel and delivery records. Fix the cause of the failure.
Then run `systemctl --user start gladsheim-mattermost.service`.

## Verify the build before extraction

For an internal build the operator pins an OpenSSH allowed-signers file
outside the archive, with one entry such as
`gladsheim-build ssh-ed25519 PUBLIC_KEY`. Obtain that file and the verifier
independently. The signer attests to the archive and target label. This
does not establish reproducibility or the identity of every contributor.
If no trusted signer is available, treat the archive as unverified.

    ssh-keygen -Y sign -f /private/build-key -n gladsheim-zip gladsheim-macos-arm64.zip
    python3 /trusted/verify-update.py gladsheim-macos-arm64.zip /trusted/signers macos-arm64

The first command runs only on the builder. Transfer the detached .sig next
to the archive. Run the second on the recipient with the appropriate target.
Verify the printed digest again if the archive has moved. Extract the verified
file to a fresh directory, retain the previous installation and use chmod 700
on the Unix binary if extraction dropped the mode. Keep executables and their bridges together.

## Preserve an open discussion

1. Save a status report for the open room. Check its ID, pinned revision,
   replies, budget and preferences. Finish pending provider work. Shut down
   the old engine. Use its binary for `gladsheim backup PRIVATE_PARENT`.
   Keep the directory and digest separately. Preserve local rescue receipts,
   work in progress, external chat state, policy files and secrets separately.
2. Run the new binary with `restore-home DIRECTORY SHA256 NEW_PARENT`.
   The original home stays on its original schema. Point GLADSHEIM_HOME at
   the returned directory. Use a new private GLADSHEIM_WORK. Start the new
   engine without native execution. Compare the room with the saved status.
   Check the preferred profiles and inspect any external receipts before
   resuming. Active rooms deliberately restart paused.
3. For rollback, stop the new engine. Select the previous binary, home and
   work directory. Verify the same room and settings before reattaching a
   bridge. To test disaster recovery instead, restore the original backup
   into a third private directory using the previous binary. Never open
   upgraded data with the old executable. Changes made in the new home
   remain there. Review and reconcile them before resuming the earlier copy.

Run `scripts/check-update.py` on each target with the prior executable,
signed archive, pinned signers file and target label. The rehearsal uses
a disposable conversation to test mixed clients, the v12 channel preview
and rollback. It compares turn IDs, seats, states, questions and answers.
It checks each restored `answer_seq` against the completion event in the
room history. It distinguishes legacy builds from protocol 10 and later.
It asks the prior client to check assignment status and try a plan only
if its help lists the `work` command.
