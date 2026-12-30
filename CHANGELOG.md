# Changelog

## Unreleased

Restart the engine and the bridge together (protocol 27). No database migration is needed.

Changes to know about:

- Restoring a home clears project work permissions and waiting follow-up questions. Grant permissions again with `source allow`.
- A draft assignment for a point that compares two statements must be chosen again before approval. Approved work goes on.
- The private status feed with `--with-reply` no longer offers private exchanges.
- A thread that already continues in another room refuses a further review until `!glad back`.

Speed

- Opening a room or a new version from a large repository no longer holds up other windows, agents and Mattermost. The history is fetched once and copied for each seat, so such rooms also open sooner. While a room is being prepared, `shutdown` is refused.

Mattermost

- When one participant fails, the finished answers of the others still appear, also if you decided the room in the terminal first.
- Replies to `@Name?` appear in the thread, under the message that led to them. They are withheld if you edit or delete that message.
- If Mattermost loses an answer or a test result and a search does not find it, the thread says so and the round goes on. An interrupted long answer continues where it stopped. Nothing is posted twice.
- A waiting question keeps its place during a connection failure. It is dropped with a notice if its thread moves to another room.
- A follow-up also waits for a round started in the terminal, and `!glad interrupt` ends such a round. `!glad interrupt` and `!glad discard` work as channel messages.
- `!glad step` and `!glad step stop` work in a paused or expired room.
- A question about a quote no longer reaches the whole group when it has files. Expired quotes and repository selections no longer hold back later questions.
- `!glad work` posts a long report in full. Credentials in the task, criteria and scope stay masked after approval.
- Editing or deleting the approval of a review with a project test no longer blocks its thread.
- The result of a repository operation is posted later if the connection fails at the end.

Assignments and points

- Answers and usage counts are kept when the database is busy as a step finishes.
- If a correction undoes the whole change, the assignment holds before a test or review.
- Writer and reviewer follow the verb in each name's own clause and respect "not". Unclear sentences leave both fields open.
- An assignment for a point that compares two statements includes both.
- With `--red-green` you can choose between the point and room commits later. A budget you set stays.
- Caches permitted with `--test-read` are found at their usual place in the home, so `cargo test --offline` works.
- The list of changed tests no longer reports `.skip(1)` on a Rust iterator.
- A decision no longer names a commit as checked if the check was skipped. Exports show the commit of the quotation and of the latest check separately.
- Points carried into a revised review can be rechecked after the old room lost its working copies.
- Forseti can cite a confirmed finding that is not fixed yet, and sources whose names contain commas. A decision step quotes the findings behind its point numbers. A reply that mixes a missing fact with a recommendation is shown in full.

Repositories and handover

- `adopt handover` follows a separate push address and names the owner of a fork in the pull request. Titles, texts and addresses hide local paths and recognized secrets.
- Accepted work can be adopted for branches with umlauts or special characters, and a branch adopted again counts as the latest.
- A registered checkout that lost its Git folder no longer passes its work permission to the repository around it.
- Suggestions for GitHub repositories use no Git settings or login of this computer.
- A downloaded source with an SSH address can be updated and removed after its remote branch was rewritten.

Terminal and second opinions

- **F6** shows what is really sent: the recipient of an addressed message, notebook grants, the opening question and the Git diff of a follow-up. It checks all of it for secrets. `second --room` checks the same material.
- Changing the VM setting of a room requires a new preview of `second --room`. If a VM cannot start, the room pauses and the same command continues later.
- A second opinion can be fetched after the room stopped or a session took the seat. Cancelled turns are reported at once.
- Independent checks, moderators and decision steps keep your text after Esc or a failed send, and warn about a possible secret the first time.
- Switching chats keeps the first unread answer. Enter in a paused or expired chat explains how to go on.
- Passing a turn keeps the seat's client. Saved brainstorms keep their purpose and size.

Clients, VMs and maintenance

- Stopping a Codex turn while it starts reaches that turn. Shutdown waits for VM cleanup and for a cancelled base test.
- An answer from a VM is saved before the VM is removed. A session from a deleted VM can no longer be continued by mistake.
- Live answer previews stop before private notebook changes.
- `pair` starts both seats of a discussion with `--order together`.
- Interrupting a round returns turns that no client has claimed yet.
- Quarantine and retirement keep every checkout that an unfinished assignment needs. Rescue also works while another room is busy and in a restored home.
- Expiring evidence or decisions removes them from history and carried points too. Exports mark the gap.
- `scripts/rollout.sh` installs exactly the build it checked, keeps local language files, uses `CARGO_TARGET_DIR` and no longer lets failed runs displace usable backups.

## v0.1.0-alpha.3

- After a usage limit, the owner can schedule one more turn with `resume ROOM --at-reset`, `work ROOM resume --at-reset`, the TUI or `!glad resume at reset`. Check the time in status and cancel with `resume ROOM --cancel` or by pausing.
- `gladsheim source allow NAME --setup "npm ci"` stores a command that prepares each fresh private checkout before the writer and before the project test. It has the rights and time limit of the test, so in the sandbox it has no network. Previews show it in the terminal and in Mattermost.
- A failed setup holds the assignment with its own reason and output and never counts as a failed project test. A setup that changes files Git does not ignore, such as a lockfile, is refused with their names.
- Adopted work becomes one commit with your Git name and address and a message from the assignment. Change them with `--author` and `--message`, in the form under **8** or with `!glad work adopt | Message`. The preview shows that its content and parent match the reviewed work. Without a Git identity in the checkout nothing is created. Restart the engine after the update (protocol 26). Branches adopted earlier keep their commit. Adopt again under a new branch name to replace it.
- You can still accept finished work after confirming another point or recording the room decision.
- An answer saved before a crash is kept even if the room's time ran out before the restart.
- The status of a running or finished assignment hides secrets in its test command.
- After a failed test the writing agent no longer sees secrets in the test command.
- Withdrawing a project's permission stops an assignment before its next command.
- Pull request text also hides IPv6 addresses and Windows paths with forward slashes.
- A long line of code split across two posts no longer turns `@name` into a mention.
- Use `pass JOB`, **k** or `!glad pass A` to record a missing answer after an uncertain turn ends.
- Backup and retention allow uncertain turns in closed rooms and explain how to resolve them in active rooms.
- Backup lists missing working copies of closed rooms and names the room and path when an active copy is missing.
- If a client or VM fails before sending, the same turn stays ready at no cost.
- Login failures name the client and host and keep the turn budget.
- Provider errors, refusals and empty replies use one turn and leave a missing answer. The room shows masked provider messages.
- The suggested `adopt branch` command includes the assignment ticket.
- The suggested `source add` command keeps the free space requested with `--reserve-mib`.
- Numbered and consecutive `FINDING` lines each get a point.
- The tally recognizes `file.rs#L41` and `file.rs:41:5` as references to line 41.
- If a rollout fails or is interrupted before installation, it restarts the services that were running.
- Mattermost retries temporary errors when checking assignment approvals and reports failed checks in the thread.
- Mattermost retries temporary errors when checking source approvals and tells you when it cannot verify a check mark.
- Mattermost preserves mentions and image syntax in inline code and fenced code blocks.
- Deleting a room turns on SQLite's `secure_delete` setting.
- GitHub pull request snapshots say that they omit review comments.
- Secret checks catch tokens after escaped newlines and values in `accessToken`, `clientSecret`, `DB_PASS` and `_authToken`.
- Secret checks skip variable references such as `token = response2_token`.
- Forseti selects an option named Yes or Ja when you type its name, even if it recommends another option.
- Forseti leaves a fact open when you answer “don't know”, “keine Ahnung”, “weiss nicht” or “weiß nicht”.
- Pull request titles now hide local paths, IP addresses and room IDs just like the body.
- Pull request text also hides file URLs and paths under /srv, /opt, /mnt and /var.
- The terminal keeps decision entries and selects the field that needs correction.
- You can paste a single line into repository fields in the terminal.
- A negated request no longer proposes an assignment.
- Assignment profile selection accepts participant names with capital letters.
- Native turns accept tool output lines up to 16 MiB and report when client output is too large.
- Assignment diffs mark binary and non-UTF-8 files and preserve the original bytes in Git.
- Assignments allow trailing spaces, CRLF and heading underlines while still blocking unresolved conflicts.
- Checkouts accept unchanged files that Git would normalize and keep them out of assignment changes.
- `source add` and `source local` check the commit before registration and name files that differ after checkout.
- Mattermost retries replies when a connection fails before posting and still avoids duplicate posts.
- After 40 seconds, Mattermost reports a slow room start in the thread and follows up with the result.
- Mattermost accepts any capitalization of `!glad`, including `!Glad stop`.
- Mattermost tells you when a command expired before it could run.
- The bridge logs which service failed and why, then logs when it recovers.
- Preparing a checkout for a fresh voice or a recheck lets other rooms save answers while Git runs.
- The engine saves finished native answers before booking them, retries a busy database and recovers pending answers once on restart.
- Fresh Codex clients no longer list skills from `~/.agents/skills` in the prompt, even when resuming a room.
- Claude Code retries keep the turn running and show the attempt number when the provider is overloaded.
