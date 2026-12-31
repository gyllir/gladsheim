# Follow a question from the keyboard to the decision

Follow the shared material, stored copies and recovery steps for one room.

**Contents**

- [What leaves the machine](#what-leaves-the-machine)
  - [Before inviting a fresh client](#before-inviting-a-fresh-client)
  - [Who can see a provider limit](#who-can-see-a-provider-limit)
- [What survives a decision](#what-survives-a-decision)
- [Start with one ticket](#start-with-one-ticket)
- [Where to look](#where-to-look)
- [Check the project picker and outstanding shares](#check-the-project-picker-and-outstanding-shares)
- [Apply a local retention policy](#apply-a-local-retention-policy)
- [Lose a machine, keep the discussion](#lose-a-machine-keep-the-discussion)
- [Rotate access without replay](#rotate-access-without-replay)
- [Local Git identity](#local-git-identity)

## What leaves the machine

One OS account runs an engine for one private home. The terminal UI, CLI
and optional Mattermost bridge are clients of that engine. The terminal
can be closed while the bridge works. An engine on another machine has
its own rooms, even if you sign in to the same model accounts there.

```mermaid
flowchart LR
  owner[Owner] --> terminal[Terminal UI or CLI]
  owner --> channel[Private Mattermost channel]
  channel <-->|HTTPS posts and reactions| bridge
  subgraph host[Engine host]
    bridge[Bridge] <--> receipts[(bridge.db)]
    terminal <--> engine[Gladsheim engine]
    bridge <--> engine
    engine <--> state[(state.sqlite3)]
    engine --> copies[Private working copies]
    engine <-->|Prompts, replies and limit notices| cli[Fresh native clients]
    copies --> cli
  end
  cli <-->|Client requests and replies| providers[Model providers]
  engine <-->|turn and reply via CLI| sessions[Existing sessions]
  sessions <--> providers
```

**Reading the diagram.** Choose either entry point. The arrows show
possible paths. A manual engine can collect answers without making
provider calls. An existing session can still use its own provider and
tools. If that session is on another computer, its prompt crosses that
connection too. The bridge polls Mattermost over HTTPS. The supplied
setup needs no inbound webhook and exposes no engine port to channel users.

| What you do | Who can see what |
|---|---|
| Type a question locally | The engine stores it in the owner's home. A fresh client receives the prompt, selected context and access to its working copy. A client may send material it reads to its provider. |
| Ask two running sessions | Each retrieves a job with `turn` and submits an answer with `reply`. The room receives their contributions. Their earlier private conversations and tool sessions stay separate unless they quote them. |
| Let a session report by itself | `report` adds its text to the room. In a linked room it is posted to the thread and mentions you. A Stop hook with `stopped` hands over the session ID; Gladsheim keeps it with the seat and posts a fixed sentence. |
| Watch a client work | The room and the linked thread show the file or command of the current step. A command can contain what the client searches for. Gladsheim keeps it in memory only. The thread's status post shows it while the turn runs; Mattermost may keep earlier versions of an edited post. In a blind review only the number of steps and the time since the last one are shown. |
| Let agents run commands in a VM | The VM gets a clone of the working copy with its Git history. Commands there can reach every site your `sbx` network policy allows, so project content can leave the machine that way too. Gladsheim deletes the VM after the answer. |
| Request an independent review | The first reviewers do not receive each other's answers. The engine holds replies locally before reveal. The owner and anyone with access to the underlying data remain trusted. |
| Continue a discussion | In a simultaneous round, participants see the earlier shared history. In an ordered round, later speakers also see earlier replies in that round. A directed question can still be shared with the room. |
| Start in Mattermost | The channel already has a copy of your question. The bridge checks the owner and channel, submits the request and posts visible replies. Readers can see earlier messages too. |
| Link a local room | The approved history becomes a new thread. Check the preview for sensitive quotes. Private notes and isolated exchanges are excluded from that export. Future shared messages travel back to the thread. |

A private channel controls the audience on Mattermost. It cannot retract
a provider request or an excerpt someone has already copied. Check client
settings, account terms and permission to disclose the material before
sending it. Use [the context preview](sources.md#limit-what-you-share)
to inspect the planned inputs.

### Before inviting a fresh client

A [one-off check](moderation.md#ask-for-one-independent-turn) can send a claim to
a different provider. The reviewer gets the selected quote, your question
and any assigned role. It receives no room history. In a Git review,
requesting the original code gives the client a checkout at the reviewed
commit, including Git history. Read the preview before granting that access.

An independent moderator sees the published discussion and the brief.
Decision steps can also include shared source excerpts. A fresh client
takes no permanent seat, but its contribution stays in the room. In a
linked thread, check the channel audience before requesting a reply.

### Who can see a provider limit

The engine stores [limit notices](reviews.md#provider-limits) in
`provider_limits` in `state.sqlite3`. Each row identifies the room, job or
work step, provider, usage window, status and optional reset time. These
rows contain no account identifier, diagnostic text or remaining balance.
The terminal and CLI can display the notice. In a private Mattermost
thread, readers may also see it in progress messages or work status.
Removing local evidence cannot remove those posts or the provider's logs.

## What survives a decision

```mermaid
flowchart TD
  repo[Git source at a chosen commit] --> clones[Review copies with history]
  clones --> review[Replies and evidence]
  inputs[Selected notes or transcript excerpts] --> review
  review --> record[Owner records a decision in the room]
  record -->|Explicit export| files[Markdown record or ADR draft]
  record -->|Separate work approval in native mode| writer[Private writer clone]
  writer -->|Local commit| test[Project setup and test]
  test -->|Result and exact revision| check[Separate reviewer copy]
  check --> result[Owner checks the result]
  result -->|Owner accepts exact revision| accepted[Accepted commit]
  accepted -->|Separate adoption approval| branch[New branch in registered local checkout]
  branch -->|Owner initiates integration| integration[Push or merge outside Gladsheim]
  record -->|Approve selected context| next[Linked follow-up room]
  next -->|New question and copied evidence| recipients[New participants]
```

A Git question starts at a resolved commit. Uncommitted edits stay in the
original checkout. `second --repo DIR --with-edits` hands them over on
request, as a commit without a branch in your repository. With a base the
diff since then is part of the prompt. Files Git ignores
stay out; read the list in the preview for anything else that is private. History in the copy can expose older files, including
deleted ones. Use a trusted repository whose history you can disclose.
A text question can use a generated brief without importing the project.
The room database, working directories and exported files have separate
lifetimes. The working directories stay in the home until you remove them. A
directory of your own must exist before you set `GLADSHEIM_WORK` to it.

A [work assignment](assignments.md#assign-the-implementation-and-review)
defaults to rehearsal. Actual changes require explicit host permissions
and approval of the plan. Inspect the test result and reviewed revision
before integrating. If a merge changes the result, test and review the new
revision. A decision record alone cannot prove that anything was deployed.

**Follow-up rooms.** [Continuing a decision](decisions.md#continue-from-a-decision)
copies the decision and the selected supporting material into a separate
room. A commit reference carries no files. The engine links the rooms
through `successors` and the send receipt. It records labels and hashes
of the carried items. The retention inventory lists both directions for
follow-ups and revised reviews. Use `gladsheim linked ROOM` to find related rooms and
inspect each when tracing copies. Expiring the original cannot clear text copied to another
room. A terminal follow-up stays local until shared. In Mattermost the
preview itself is already visible to the channel, even if you cancel.

**Git branches.** [Adopting accepted work](development/git-handover.md) adds a branch
in a registered local checkout and records the adoption in the engine. The new commit
carries your Git name and address and the message from the preview. By default that is
the first line of the assignment, with likely secrets and local paths masked. The
commits of the private checkout stay there.
The working files and current branch stay in place. The owner chooses
whether to push or merge. Check the local branch, any remote copies and
pull requests separately when retiring a room. Clearing the private
writer clone does not delete the adopted branch.

Use [backup and restore](maintenance.md#back-up-and-restore-locally) for the
engine. Preserve the matching bridge state separately. The inventory below
helps trace copies for one ticket, including systems outside your control.

## Start with one ticket

A colleague has a ticket for an installer change. The author fixed the first
proposal and a reviewer checked it again. The laptop has since been replaced.
To answer a request for access, deletion or recovery, use the ticket from
`gladsheim work ROOM status`, a step ID, a review job ID or the room ID.

1. Identify the OS account, original engine host and private home. Run `gladsheim doctor --paths` in the same environment to see the home, config, database and default work directory. Existing rooms may have other paths. Keep this output private. A
   Mattermost thread normally belongs to the bridge host. An ordinary
   developer home on a different computer is a separate store.
2. Pause intake, finish active calls and stop that engine with
   `gladsheim shutdown`. Run the following in the same owner's environment.
   For a lost host use a restored copy in isolation.

       gladsheim --json retention TICKET --inventory

3. Use `room` to locate the discussion, `systems.jobs` for replies,
   `assignments` and `steps` for work, and `checkouts` for local copies.
   One writer and two reviews can account for three implementation
   directories because the writer reuses a checkout for corrections.
   The report contains IDs, paths and status. Treat it as private.
   Check the [project picker and pending shares](#check-the-project-picker-and-outstanding-shares) separately.
   Inspect each related room independently. A later review may contain
   an earlier quote. An empty list cannot rule out manual copies.
4. Use the table below to identify custodians. Check the original
   owner and audience before disclosing anything. With the engine running
   locally, compare `gladsheim show ROOM` and `gladsheim work ROOM history`
   against the request. Limit any copy to the relevant material. Exclude
   private notes, unrelated people and credentials. Keep a separate record
   of outstanding external requests and holds.

## Where to look

| Custodian and store | What may be there | Retention and action |
|---|---|---|
| Engine owner, GLADSHEIM_HOME | Plaintext state.sqlite3, job IDs, questions, answers, decisions, checks, assignments, notes, delivery metadata, config and saved groups | Local records persist until explicit action. Use the procedure below. Inspect config and reusable presets separately. |
| Engine owner, `GLADSHEIM_HOME/answer-*.txt` | Finished native answers awaiting delivery to the room, private to the owner | Removed after delivery or when the job is no longer waiting. Room deletion and conversation expiry also remove these files. Backups exclude them. |
| Workspace owner | Private Git clones in GLADSHEIM_WORK or the folder `work` in the home, restored clones in the new home, and implementations under the home | Full history, ignored files and synthetic BRIEF.md files may be present. Temp space can vanish on restart. The evidence rule covers registered copies. Review the source repository and any unregistered copies separately. |
| Engine owner, `GLADSHEIM_HOME/codex` | Private Codex homes per room and seat or assignment step. Session files can contain prompts, replies, tool output and notebook excerpts. | Room deletion and the first approved expiry of any category remove the room's private homes. Backups include session history and exclude the login copy. |
| Operator of each native CLI | Session files, tool output, login material and caches under that client's account | Unknown. Match recorded clients and jobs with local records. Use the client's own controls to revoke access and manage history. |
| Provider or gateway administrator | Submitted prompts, selected context and any content the CLI read and sent, including code and prior answers | **External, period unknown.** Check actual account, endpoint, terms, logging and deletion options. A client label cannot identify every downstream service or establish delivery. |
| Mattermost and bridge administrators | Messages, attachments, membership history and server backups. The bridge keeps its own bridge.db with thread mappings, pending input, previews, responses and receipts. Check service logs and the access file separately. | **Separate stores, periods unknown.** Use room and job IDs to identify the thread in the bridge state. Compare delivery with the server. Handle deletion in each system. Never erase a cursor and replay incoming history. |
| Note and history owners | A selected excerpt can become local input. Original Atuin or CLI records, Git repositories, Markdown vaults, previous versions and sync replicas remain independently managed. | **External copies, periods unknown.** Review each source and destination, including accepted writes and Git history. |
| Recipients and backup administrators | Exports, ADRs, terminal logs, rescues, quarantines, snapshots and backups, possibly containing the entire project | **Independent copies, periods unknown.** Track recipients, restrict access, expire or replace copies with their custodians and reapply deletions before a restore returns to use. |

Fresh Codex clients use [a private configuration](reviews.md#codex-file-access).
The engine reads the owner's file login for each start. If the access token
will expire within six hours or by an earlier deadline, it first asks the owner's Codex client to
refresh it without a prompt. The private copy has no refresh token or
other sessions. It lasts until process exit or engine startup after a crash.
Old session files copied for continuation also remain in the original store.
Owner login checks, model lists and running sessions use the owner's settings.

Manual operation has no built-in provider call. Native execution is opt-in.
A local reviewer can have access to more files than the selected excerpt.
Check the actual OS identity and client configuration. Protect the home and
workspace roots with OS access controls and storage encryption. Keep tokens
out of questions, source files, command arguments, configuration and reports.

## Check the project picker and outstanding shares

Use the room ID from the inventory. Stop the bridge and close the terminal
UI before inspecting these files under `GLADSHEIM_HOME`. A bridge that
is still polling can publish a pending request while you investigate.

| File | Who uses it and what it reveals | Lifetime and cleanup |
|---|---|---|
| `mattermost.json` | The bridge writes the destination, channel ID, scope, interactive flag and project pins including local paths and commits. The terminal reads the catalogue. It contains no bot token. | Persists after shutdown. Change the bridge configuration and restart it to rebuild the catalogue. Removing this file alone leaves both the bridge configuration and engine source registrations in place. |
| `NAME` in the sources folder, outside the home | The folder is `sources` in the home `config.toml`, otherwise `HOME-sources` next to the home (`~/.gladsheim-sources`); `gladsheim doctor --paths` shows it. Clones Gladsheim made for `gladsheim source add` or `!glad repo add`. Each carries `.git/gladsheim-source` with its remote URL. The engine database holds the list in `sources` and every change in `source_events`. | Remove with `gladsheim source remove NAME`, which deletes only a marked copy without local edits or retained submodule repositories. The history in `source_events` stays. Registered local checkouts are never deleted. |
| `recent-repos.json` | The terminal remembers up to twelve distinct local Git roots across conversations. | A new entry displaces the oldest at the limit. The owner can remove the file to clear all suggestions. This keeps the checkouts and project configuration. |
| `share-ROOM.request` | The terminal records the approved preview digest, scope and expiry for the bridge. The filename identifies the room. | Valid for 60 seconds. The file can outlive that window while the bridge is offline. The bridge normally consumes it and writes a status. Never recreate the request from a backup. |
| `share-ROOM.status` | The bridge records the latest outcome for the terminal. | Persists until replaced or removed. Compare it with the bridge database and the actual thread before cleanup. |

If the status is `uncertain`, any part of the thread may already be public
to that channel. Check the header, replies and receipts with the bridge
operator. A missing status also leaves delivery unresolved. A `changed`
status calls for checking the preview and destination again. For `linked`,
check the room binding and the actual thread. Preserve the bridge's
deduplication records. After reconciliation, the owner can remove the
room's stale request and status files while the bridge is stopped. Removing
a file cannot recall a message already sent.

Local retention leaves these four types of files alone. Inspect them
separately even after all three retention categories have expired.
The built-in backup excludes them. Whole-disk backups may contain them.
After restoring a home, reconcile the original bridge state and destination
before restarting intake. Let the bridge generate a fresh catalogue and
let the terminal rebuild local history as you select projects.

## Apply a local retention policy

Keep all three categories unless the owner sets a period. A trusted operator
can deploy a private `retention.toml` in the home. This example is illustrative.

```toml
conversation_days = 30
decision_days = 365
evidence_days = 90
```

Omit a field to retain that category. Zero makes it eligible immediately.
While the file is installed the command rejects overrides. An OS account
that can replace the policy or SQLite database remains trusted. Use a
managed service account if the organization must control the settings.

| Category | Content cleared |
|---|---|
| Conversation | Opening and follow-up text, answers, participant labels, title, role instructions including commissioned roles, local notes and the original work request |
| Decision | Decision text, ownership and acceptance details, point verdicts in the room and its history, objections and revisit dates including those on carried points, accepted revision marker and structured implementation instructions |
| Evidence | Supporting text, excerpts, saved citations including expired ones, attached sources, check history including generated check and recheck prompts, quotes of points in decision steps, provider limit notices, recorded usage, session references including seat ownership, note grants and proposed changes, assignment findings and registered Git copies including implementation commits |

Retention class follows the stored field. A quote in a retained decision,
a task derived from a message or the text in a retained Git snapshot can
outlive the original. For a request covering all occurrences, inspect each
category, descendants, settings and independent copies. A room stub, routing
IDs, event times, hashes, phase, client names and delivery state remain to
explain the workflow and prevent duplicate work. This is not anonymization.

Stop the bridge and engine first. Set GLADSHEIM_WORK as for the engine. Rooms
from before v0.1.0-beta.2 without that setting have their copies in the
temporary directory, name it then.
Check for holds or unmerged work and preserve any material still required.
A clean writer checkout can contain the only copy of an accepted commit.

    gladsheim retention TICKET
    gladsheim retention TICKET --approve HASH

Without a policy file, supply the same options on both calls, for example
`--conversation-days 30 --evidence-days 90`. Check each KEEP or DELETE line, pending deliveries and related rooms.
A period of zero only allows deletion after closure. An omitted period
keeps that category. Use `gladsheim --json retention TICKET` for the full
machine-readable preview, including `delete` and the last activity timestamp. Use only
the returned hash. A mismatch requires a new preview. The engine never
runs a scheduled deletion. Repeat for each affected room when due.

Only closed rooms without unfinished assignments or queued chat deliveries
qualify. Compare held or uncertain deliveries externally before approval.
Age is measured in whole 24-hour periods from the latest recorded room event,
note or assignment update. Missing, shared or edited copies can prevent
evidence removal. Inventory and rescue them before proceeding. The command
checks the checkout and stages it under an adjacent .expire- name, commits
the database change and removes the staged directories. After interruption
keep intake stopped and inspect the inventory. Restore moved names for paths
still registered, otherwise inspect and finish cleanup separately. SQLite
compaction and file removal do not erase snapshots, old media or cloud copies.

## Lose a machine, keep the discussion

1. Disable intake and isolate the old host. Revoke lost credentials. Find
   the most recent protected backup and its separately stored digest. An
   offline backup covers the home database, global, project and retention
   configuration, registered workspaces and assignment checkouts.
   Keep the chat database, identity mapping, credentials, work policy,
   note stores, rescues and team backups separately. Store the recovery
   instructions and deletion records outside the lost host.
2. Use a verified binary on the same platform. Follow the
   [separate home procedure](update.md). If a backup predates inclusion of
   implementation workspaces, obtain the original workspaces or a newer
   backup. Never infer a missing commit from its review summary.
3. Inspect the new home with native execution disabled. Compare question,
   revision, answers, budgets and accepted or pending work with the external
   record. Check held deliveries and active sessions. Restored open rooms
   and queued assignments start paused. Queued chat deliveries are held.
   Restore withdraws waiting follow-up questions and clears project work permissions.
   Reauthorize any required note access and reinstall a separately verified
   work policy only after the comparison.
4. Reconcile with each provider and chat custodian. Check the exact thread,
   receipt, bot, original unedited text and audience. Missing, edited,
   duplicated or inconsistent receipts remain unresolved. Keep that
   path stopped. Never automatically repeat a model call or post, or treat
   a backup as proof that no downstream action happened.

## Rotate access without replay

For planned rotation pause intake. Replace the protected bridge access file
atomically with a new credential for the same bot. Revoke the old token,
restart the bridge and check identity, private channel and membership
using the [bridge instructions](mattermost/setup.md#recovery-and-limits).
Keep the state directory and IDs. A changed identity or channel needs
fresh state. For a change of readers, [confirm the readers](mattermost/setup.md#let-others-read-along). For a suspected leak revoke first. Rotate native CLI logins,
database access and any vault credentials separately with their custodians.
Check access with the replacement, verify that old access fails and inspect
the logs for ambiguous calls before reopening intake.

From a source checkout, run the following with a debug build and Git. The
HTTPS test needs OpenSSL on PATH. It issues temporary credentials for a
loopback fixture.

    python3 tests/pilot.py Pilot.test_assignment_restore Pilot.test_restore_home Pilot.test_retention Pilot.test_retention_work
    python3 integrations/mattermost/check-recovery.py

The rehearsal uses synthetic replies and local infrastructure. It cannot
establish an external provider's retention period, guarantee deletion by a
chat operator or certify a particular organization's recovery time.


## Local Git identity

For new Git reviews and revisions the engine stores a SHA-256 digest of the
canonical Git root in the local database. The same key selects the private
project configuration. This key is linkable across rooms on the same host.
It is removed with expired evidence. The channel receives the approved
project name and commit. It receives neither the key nor the local path from
this mapping. Answers can still contain paths. Check the preview.

Two clones at different paths stay separate even at the same commit.
A replacement at the same canonical path is the same local project for
this purpose. Check the approved commit when replacing a checkout.
