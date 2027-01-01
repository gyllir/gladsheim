# Changelog

## Unreleased

- On Windows a path can also start with `~\`.
- A byte order mark that PowerShell puts before piped text is left out of the answer.
- The ZIP contains the rollout script, so a host with the Mattermost bridge can update without a source checkout.
- If the engine was restarted during an answer, the bot names the command that ends the uncertainty and `!glad status` shows participants who had not started.
- `transport.py --settings` finds the Mattermost IDs from the names of the channel and the owner. A failed read check says what to correct.
- If a message is edited or deleted after it was sent, the bot says that its answers stay out of the thread.
- A second bridge on the same state refuses to start.
- A Gladsheim home with a path that is too long for a socket is named as the cause.

## v0.1.0-beta.2

Restart the engine, the clients and the bridge together. The protocol (28) and the databases stay as they are in beta.1.

- Working copies are in the folder `work` of the Gladsheim home when `GLADSHEIM_WORK` is not set. Before, they were in the temporary directory, which many systems empty at a restart, and then a room could not go on. Existing rooms keep their place. `gladsheim retire` and `gladsheim retention` need `GLADSHEIM_WORK` set to the temporary directory for them.
- A room without models shows the command that prints the text for the agent.
- In a Git review the repository can start with `~/`, and a wrong path is named.
- Errors name a missing client, repository or Gladsheim home instead of `No such file or directory`.
- Before a decision the room marks points that are confirmed but not fixed.
- The installation guide covers a room without models, the download of an update, PATH on macOS and what stays behind after removal.

## v0.1.0-beta.1

The first beta. The planned functions are in place, from here on mainly fixes follow. Restart the engine, the clients and the bridge together. The protocol (28) and the databases stay as they are in alpha.5.

- The first error now names what is missing: Git, a running engine, `codex` or `claude`, a profile, a repository or a commit.
- `gladsheim doctor` recognizes a Git that is too old, shows why the Codex sandbox check failed and warns when working copies are in the temporary directory. Many systems empty it at a restart, and a room cannot go on without them.
- In the terminal room the cause of a failed send comes before the instructions, so a narrow window no longer cuts it off.
- The [installation guide](docs/install.md) covers PATH, updates, removal and checking a download without a GitHub login.

## v0.1.0-alpha.5

Restart the engine and the bridge together. The protocol (28) and the databases stay as they are in alpha.4.

Changes to know about:

- Known credentials appear as `[removed]` in the texts and diffs of an assignment.
- A reviewer's verdict counts only when it stands alone. Text such as `My verdict: {…}, because …` holds the assignment.
- A private question with a Mattermost destination is refused.
- Grant note access once more in rooms where a session took its seat after its first answer.

Mattermost

- After a usage limit the thread also gets the answer of the repeated question and of everyone who waited for it, wherever the owner scheduled the repeat. It says so when the question could not start again. A new question, another room in the thread or the end of the room ends the wait.
- A failed start or a usage limit of one participant no longer hides the answers of the others, also when a running session gives them.
- Answers that finish while you interrupt or stop a round are posted, also when you stop the room in the terminal.
- `!glad status` leaves out failures, usage limits and scheduled repeats of private exchanges. Known credentials are masked in `!glad why`, in points and in the reasons of earlier rejections.
- After a repository selection, `!glad reveal` checks that the first question is unchanged.
- Approving a review checks the current source list. A source removed in the terminal no longer starts one.
- An assignment notice or a shared room waits when Mattermost fails before the post. It no longer counts as uncertain.
- When the engine does not answer in time after a message was taken, the thread says so.
- `!glad inbox` and `!glad board` keep a room whose opening thread moved on to another room.
- `!glad board` counts only answers the thread can read as new and keeps the start time of a round while its speakers change.
- `!glad guide` offers the next question after a missing answer, while a question among participants has not started and when the turns do not cover the whole guide. `rounds --template` names what prevents approval as `blocked`.
- `!glad pass A` works after a stop. `!glad resume at reset` finds a held assignment in a decided room.
- `!glad cancel` says what it ended. A download that already finished still reports its result.
- A selected repository that expired in a thread no longer blocks replies there. A deleted selection is answered once.
- A quote needs every part of the answer. A question about a quote may contain a GitHub link. `!glad fresh now CODE` checks the code against the question shown.
- `!glad argument` and `!glad original` without a quote repeat only a check whose answer was posted in the thread.
- An adoption with a long commit message can be approved with ✅.
- Replies name the reason more often: a refused verdict, missing turns, a deleted room, a recheck without disk space, a failed link check, a wrong base next to attached files and a seat without a model profile.
- `!glad help` shows the profiles, `!glad defaults reset` the time limit, `!glad context` running sessions and `!glad status` a readable last step.
- Known credentials are also masked in `!glad compare`, in `!glad guide` and in the question of a check of several points from the terminal.
- `!glad recheck P1 commit SHA` checks the current source list. A source removed in the terminal is no longer read.
- After `!glad a` or another new turn, a selected quote is reported as expired. The next plain reply no longer goes to everyone. An expired quote no longer blocks questions with files, and `!glad quote B` finds the latest answer of its own thread.
- Answers from the terminal still arrive when the room was stopped meanwhile. An assignment notice also checks the question of a review inside a conversation.
- `!glad continue yes` can be repeated after a failed check or a refused post. The follow-up room gets its thread.
- A question that waits for the round still runs after a switch to commands only.
- A blind review tells you when the repeat after a usage limit completes it. A review without any answer says so, and the status no longer asks for a reveal that already happened.
- A closing phrase such as `Thanks` never uses up a selected repository. It names a waiting assignment from every thread of the room.
- A repository that is missing for a while keeps the question, the order and the numbers of the list. An edited proposal with files can be refreshed.
- A question approved with `!glad guide`, or with **h** in the terminal, is not sent once a session took a seat or the VM setting changed. After such a change no further speaker of its round starts by itself. `!glad status` says when a one-off request was never sent.
- `!glad guide` works with a running session, `!glad export` after a repeated question, `!glad help all` with a limit of one turn and `!glad adjust writer NAME` with a participant name.
- An assignment names a missing answer, an expired sign-in and a paused room in German too. A withdrawn turn no longer shows as waiting, and a download that took too long keeps that reason.
- "Thanks" after Forseti handed the dialogue back ends the exchange without another round.
- A one-off request that was never sent is reported as such, no longer as an uncertain delivery.
- `!glad link` keeps angle brackets in your question, such as `<EOF>`.

Rooms and points

- A question among participants that nobody started no longer blocks a check, a resolution or a new round of questions.
- The approval of a question to one participant stays valid while their session starts or stops waiting. Another session on the seat needs a new one.
- A point carried into a later room keeps the commit it was last checked on. A check without an answer is named as such and no longer replaces the last answer.
- `recheck --repo` also works after the working copies of the room were removed, as long as their folder exists.
- The reader copy no longer contains the supplement of a question that was asked again.
- A saved correction stays valid when participants ask each other or report in the same round.
- An answer that a client finished while it still saves its session is kept when you interrupt or stop.
- `wait` no longer counts reports of a session as answers.
- Private text for a recheck stays behind when a point moves into a revised review. The next recheck no longer offers it to another reviewer, also in reviews you revised before this update.
- A password at the cut of a long rejection reason no longer appears in the preview or in the request to the new reviewers.
- `revise` asks for `--again` when the point was already answered with the same criterion on that commit.
- A recheck that waits for its answer is no longer named as evidence in an ADR draft.
- `why` works in a review you stopped after its reveal, names an expired decision and keeps its evidence. It shows the criteria of checks from earlier reviews.
- The numbers of two compared statements stay known after `revise --point`.
- The reader copy no longer contains the ID of an older review.
- Two decision questions that differ only in `<`, `>` or `=` count as different.
- `rounds` stops at once when a client cannot start, and its preview says when the time of the room is over.
- The history of a carried point names the commit that was checked, also when the quotation comes from another one. The terminal and `why` do the same for earlier reviews of a point.
- A one-off request the provider refused no longer counts as withdrawn by you.
- `gladsheim pass JOB` settles a one-off request whose client has ended at once. The room can then be deleted.
- An independent review repeated after the reveal keeps its instructions, and its findings become numbered points.
- A moderator refused by a usage limit gets no newer answers and no exchange you shared since without a new preview. A session that took the seat meanwhile does not receive the request.
- When everyone answers at once, nobody sees an answer to the same question first.
- A session no longer misses shared answers after a private exchange or a check of selected material.
- A question to a participant who was busy with a private question starts once that is answered.
- A repeated turn takes the place of the refused one: in the round's order and start, the exchange limit, the reading copy, guides, series, Forseti plans and the board.
- A repeat of your own turn goes first. A question among participants that nobody started gives way to it.
- A participant's question that nobody started no longer blocks guides, checks, rechecks, commissioned replies, moderation or scheduling a repeat.
- A question from a participant that arrives in a paused or expired room is recorded as not asked.
- `gladsheim pass JOB` withdraws an unstarted turn in a paused or expired room. It also settles an interrupted turn, so the room can be deleted.
- A running session gets the full history until it has answered. Turns it never answered no longer count.
- An independent second opinion is not repeated once your own answer is known.
- Decision records name the checked original commit, list open objections of resolved points and stay readable after their evidence expired.
- Decision records count a turn whose question reached a VM, also when it was repeated without one.
- Shared histories say who asked a question, keep the question of a passed first turn and can be shared after a passed turn.
- The title post of a shared room masks known credentials in names and mentions nobody.
- Passwords with an `@` are masked when you share a room.
- A private question is refused with a Mattermost destination instead of appearing in the channel. One that an earlier version queued is no longer posted.
- `quote` without an answer number uses the latest published answer. Names that end in a number work.
- Forseti replies with bold names are read, `*` inside the text is kept and capital letters do not matter in any language.
- Decision steps leave out the questions and answers from before the selected history, also in the requests of earlier steps.
- `--step answer stop` ends the step. `--step` and `--forseti` find the saved turn when you repeat a command with the same send ID.
- A blind review is listed for its reveal once nothing is pending. Paused and stopped ones are not.
- A notification says when a reply is missing.
- Suggested and saved profiles come from turns that were answered. A saved group keeps the room's order and the brainstorm.
- Search finds published answers of stopped rooms and no longer matches internal field names.
- Search also finds what you added to a running turn, once its answer is published.
- `gladsheim rounds` ignores missing replies from before the series, waits for long turns and stops when participants, a session on a seat or the VM setting change.
- `gladsheim source pin` accepts a tag of the remote. Files with a backslash, a leading space or bytes outside UTF-8 in their name no longer block updates and removal.
- `gladsheim source remove` keeps a downloaded copy that is also registered as a local source.
- The check for a public GitHub repository no longer uses a login from `~/.netrc`.
- `gladsheim tally` counts repeated assignment steps correctly and dates all steps of an assignment by its start. Answers given after a session left its seat count as yours.

Follow-up rooms

- The preview names duplicate participant names and a budget that is too small before you approve. It shows the exact time limit.
- A point that compares two statements takes both along, with the numbers its checker was sent. Shared sources with the same label can be chosen one by one.
- `continue --cancel` says when there was nothing to cancel and names a follow-up room that is already open. In the terminal, **Esc** now withdraws the preview.
- A newer preview also replaces one whose room failed to open.
- `continue --approve` in the terminal names a client that could not start.
- `--room-profiles` works with broken home settings when the room knows its clients.
- The preview masks known credentials in source labels.

Assignments

- Without file rules the calls follow the corrections you choose, up to eight. A budget you set stays as it is.
- Approval in a paused room names the pause and keeps the draft.
- A profile the provider refused is no longer offered for its seat.
- A missing or changed working copy no longer stops an assignment if the room has another clean one.
- A client that ends without an answer holds the assignment and names the reason. Before, the receipt counted as uncertain.
- No setup or project test starts after you stop the work or its time ran out.
- `--red-green` reports **could not run** when the test changes tracked files on the base.
- A reviewer's verdict counts only as one object of its own. A second or nested verdict, an unclosed bracket or a list around it holds the assignment.
- A writer that changes nothing after a finding or a failed test holds the assignment. The unchanged commit gets no second test or review.
- Known credentials are masked in every text of an assignment, also in answers, findings, diffs and test output. The local record keeps them.
- An added comment or text with `#[ignore]` is no longer reported as a skipped Rust test.
- A `work-policy.json` for another commit is named as such.
- `retire` and quarantine keep a clean working copy for an assignment whose writer has not started. An edited or missing copy no longer counts.
- With a `work-policy.json` for the commit of a point you can start a draft and then choose that point.
- A review only needs the sign-in of its own client. An expired login of the writer no longer holds it.
- A failed check of a file with "uncertain" in its name no longer counts as an uncertain receipt.
- Stopping the room ends an open question of its assignment.
- "Make sure that Codex does not implement this" is no assignment for Codex.

Handing work over

- `delegate --with-edits` goes on to test and review when your edits already complete the task. It refuses unresolved conflict blocks in them and checks large deletions for secrets.
- `delegate` names the assignment in its adoption command, the way to continue after a usage limit, and when an answer cannot continue the work.
- `delegate` shows a verdict only for the current commit. Repeating an approved command also shows unmet criteria.
- `adopt` completes a missing record while the branch is checked out, if you name the target with `--onto`.
- `adopt` uses the author settings of the target checkout even if `GIT_DIR` names another one. The suggested worktree command works when a tag has the name of the branch.
- The handover hides local paths in compiler options such as `-I/home/…` and names the repository your remote fetches from.
- The adoption preview keeps a space at the start of the first file name.
- The next adoption command always names the assignment you previewed. The suggested branch for a conflict avoids names Git would refuse.
- The handover hides IPv4 addresses next to punctuation. Its title skips blank lines.
- `adopt handover` works after the evidence of the assignment expired.

Second opinions and follow-ups

- The preview of a second opinion in a topic room also checks the proposal for likely secrets and names it.
- Repeating an approved second opinion no longer starts the other agent when the room does not hold the answer of yours that you approved.
- A saved second opinion can be fetched after you stopped the room. A room opened by a follow-up is shown again without a signed-in client.
- When a client is signed out, `second --test` pauses the room and its project test instead of leaving the test running.
- Repeating an approved second opinion returns the answer that came after a usage limit.
- A second opinion on code that is asked again after a usage limit keeps its review instructions, the test result and the coverage line.
- A second opinion in a review works when the working copy of another participant is missing and after a new version without changes.
- `second --with-edits --base` refuses edits that leave no difference before you approve.

Notes and sharing

- A note change from a turn that finishes before reveal or during a pause becomes a proposal for you. Before, it was lost.
- Giving a seat to a session or back turns the note grants of the room off until you grant them again.
- Proposals and `knowledge digest` stay available after you stop a revealed room.
- `turn --all` keeps the note grants of the room. In rooms where a session took its seat after its first answer, grant access once more after the update.
- An answer over 64 KiB no longer changes a note.
- A change to a note whose name starts with a space no longer replaces the note without it.
- The first note grant while a client starts returns the turn to ready, as other changes of access do.
- Known credentials in the names of attached files are masked in the Mattermost approval.
- `knowledge publish` returns the SHA-256 of the written file.
- `import --omit` can leave out lines with control characters.
- `room-setup` masks likely secrets in criteria, roles, guide questions and source names. The channel report of `catch-up` masks them in the history of points.
- Broken settings stop the sharing of a conversation before anything is posted. They no longer matter when both clients are known.
- A new project preview in Mattermost names changed attachments and issues. It no longer warns about template criteria you replaced.
- The settings of a room show a time limit such as 90 minutes exactly.

Clients and engine

- An answer of Codex that quotes a provider notice and goes on is kept.
- An answer with a failed tool call is no longer lost when the database is busy. The note about the failed call stays too.
- Claude sign-in refused by the provider holds an assignment and names the command. Before, the receipt counted as uncertain.
- Models without a usable effort level are no longer offered. If none is left, `doctor --clients` says so.
- `setup` and `doctor --clients` offer no Codex models when the login is only in the keyring, and say how to change that.
- `doctor --clients` shows the state of each configured profile, `doctor --paths` the folder for Git sources.
- The current step of a Claude reviewer in a VM shows its command.
- `recover --mode native-atuin` finds Codex sessions that Atuin lists as `codex-cli`.
- `resume ROOM --cancel` works with a stricter `GLADSHEIM_MIN_ISOLATION`.
- An engine started on a restored home leaves the VMs of the original home alone. VMs have new names for this. If the engine was killed during a turn in a VM before the update, look for `gladsheim-JOB` in `sbx ls` and remove it with `sbx rm --force`.

Settings, copies and retention

- The first `configure --project` leaves out `[vm]` and saves nothing if you change nothing. A draft that is too large is kept for correction.
- `doctor` and error messages name the project settings when those are invalid.
- `configure` and `doctor` reject a `sources` folder or a VM size that cannot be used.
- Quarantine keeps the working copy of an assignment that waits for a usage limit.
- In a restored home, rescue and retention accept the working copies of later checks.
- Evidence can expire when Git only reports different line endings in a working copy.
- Expiring evidence also clears the prompts of ordinary checks and of turns that were asked again. Decisions on points carried from an earlier room stay until decisions expire.

Terminal

- The header names a differing engine build at every window width.
- A participant's question without a turn names the turn budget as a possible reason.
- Tabs in answers, code and original text appear as spaces.
- A review of one claim shows the request its reviewers receive.
- When a room closes elsewhere, all its unsent drafts appear for copying together with your message.
- **m** and **Enter** return to the input field while a round runs or the room is paused, also with a kept draft. Pasted line breaks stay in the text.
- **k** withdraws a one-off moderator or check that is already running.
- **l** adds time or turns before an independent review starts and before its reveal. **m** asks one participant with the last turn of a review.
- **s** starts several pending questions from participants. A seat that still answers is left out. **F8** names the two seats it copies between.
- **Shift+U** appears only when a turn is left and the provider named a reset time.
- After a passed turn every form proposes the client that last answered for the seat. A session that ran in a VM is never offered for resuming.
- Kept drafts belong to their question: another decision step or highlight opens empty or with its own text, and a changed group keeps its draft when the conversation goes on.
- Switching the checkout loads its roles and settings and keeps only what you changed.
- "Continue from decision" uses `GLADSHEIM_WORK`, withdraws its preview on **Esc** and keeps your question when a preview is refused. Without clients the preview says that approving only opens the room.
- The private passage preview names a running session that holds a seat. **F6** leaves out findings that earlier decision steps only listed.
- Opening advice ends with the reason when the client could not be started, and shows a long question in full.
- Alerts say that the open room needs you when its client failed, stay silent when a background question brought no reply and no longer count deleted rooms.
- The alert about complete replies waits for a running session that still answers in the same round.
- **F6** also checks source names and the proposal of a topic room for likely secrets, and masks both.
- **+** keeps the history range, sources and profiles of a message draft you saved from its form.
- **!** can stop an open decision step after the time ran out or while a session holds the moderator's seat. Only the open step offers an answer.
- A one-off request whose client gave no answer no longer appears as withdrawn. A participant's question keeps the name of the client that asked it.
- Revealing without all opinions says how many are there and how many will be missing. A review is complete again once a repeated turn was answered.
- A recheck that is refused on approval keeps its form. Its session is no longer offered for resuming, which was always refused.
- The list counts confirmed but unfixed points as unresolved and shows your titles in narrow windows too. A renamed thread leaves the full-text hits of its old title.
- With `GLADSHEIM_ROOM_INPUT=commands`, `room --review` also opens a chat at the first unread reply.
- The input field, the guide and the opening advice name the keys, speaking order and settings that really apply.
- **Ctrl** or **Alt** with a letter does nothing in the leave dialog. After archiving, the selection stays in place.

## v0.1.0-alpha.4

Restart the engine and the bridge together (protocol 28). No database migration is needed. The bridge extends its own database when it starts.

New

- On Linux, Claude can run commands while it writes an assignment. Its shell has no network, cannot see your home and cannot change `.git`. It needs `bwrap`, `socat` and Claude Code 2.1.345. `doctor --clients` names what is missing.
- `gladsheim source allow NAME --gjallarhorn CONFIG` checks every command and edit of the writer against your Gjallarhorn rules, for Claude and Codex. It is off by default.

Changes to know about:

- Restoring a home clears project work permissions and waiting follow-up questions. Grant permissions again with `source allow`.
- A draft assignment for a point that compares two statements must be chosen again before approval. Approved work goes on.
- The private status feed with `--with-reply` no longer offers private exchanges.
- A thread that already continues in another room refuses a further review until `!glad back`.
- Stopping a room also cancels its assignments. Pausing it holds the next assignment step until you resume.
- A new version waits until open turns and assignments are finished. It keeps the acceptance criteria.
- Assignments with the default text-only scope refuse binary changes.
- Adoption previews that are open during the update must be requested again. An approval is void if the steps shown in the preview have changed.
- A reviewer reply with malformed JSON or a repeated field holds the assignment instead of passing it.

Speed

- Opening a room or a new version from a large repository no longer holds up other windows, agents and Mattermost. The history is fetched once and copied for each seat, so such rooms also open sooner. While a room is being prepared, `shutdown` is refused.

Terminal

- A view whose terminal vanished without a signal now ends. It used to keep one processor core busy.
- A linked room no longer claims that the Mattermost thread shares an answer that stayed local. The delivery line below a turn says what was sent.
- An answer repeated after a usage limit counts as the opening answer of its participant, in the room, the criteria table, exports and Mattermost. A repeated recheck keeps its points and what it may read.
- Notes, names, checkpoints, questions about marked points and answers to a writer stay in their form until they were accepted.
- What you type while the engine is unreachable stays in the input field.
- If a room is closed elsewhere, your unsent message appears once for copying.
- When an answer is missing, the notice names the key that settles it.
- The word at the cursor stays visible in a long line, and the input field in a window of 8 rows or more.
- Resizing the window keeps the passage you are reading.
- `kill` leaves a usable terminal. Moving the mouse no longer delays the keys.
- `gladsheim configure` keeps a rejected edit in a file and names it.
- `gladsheim adopt` and `gladsheim work ROOM accept` print text with the next command. `--json` stays as it was.
- `gladsheim second` states what was checked only once.

Mattermost

- When one participant fails, the finished answers of the others still appear, also if you decided the room in the terminal first.
- Replies to `@Name?` appear in the thread, under the message that led to them. They are withheld if you edit or delete that message.
- Answers name the model a client reported if it differs from the requested one. They also say when a question to another participant got no turn.
- If Mattermost loses an answer or a test result and a search does not find it, the thread says so and the round goes on. An interrupted long answer continues where it stopped, also across the update. Nothing is posted twice.
- A waiting question keeps its place during a connection failure. It is dropped with a notice if its thread moves to another room.
- A follow-up also waits for a round started in the terminal, and `!glad interrupt` ends such a round. `!glad interrupt` and `!glad discard` work as channel messages.
- `!glad step` and `!glad step stop` work in a paused or expired room.
- A question about a quote no longer reaches the whole group when it has files. Expired quotes and repository selections no longer hold back later questions.
- `!glad work` posts a long report in full. Credentials in the task, criteria and scope stay masked after approval.
- Editing or deleting the approval of a review with a project test no longer blocks its thread.
- If you edit or delete a project question after approving it, answers and test results not posted yet stay out of the thread, also with `!glad reveal`. You can read them in the terminal.
- The result of a repository operation is posted later if the connection fails at the end.
- The channel overview, open points, catch-up and highlights mask recognized secrets. Status, overview and decision records leave out private exchanges.
- Interrupting or stopping a round still posts the answers that are already finished.
- A changed opening post or a deleted conversation explains how to start again. Repository choices survive closing words such as “thanks”.
- After you edit a project proposal sent in the channel, `!glad refresh` in its thread shows the new preview. Messages sent there before the refresh stay invalid.
- If preparing files, issues or a follow-up fails, the thread says why. Your approval or proposal is kept for another try.
- Links to an assignment open the thread where you can act. Its controls ignore capitalization.
- Downloading a public repository for the first time may take up to 100 seconds. Add larger ones with `!glad repo add` first.
- In the channel, `!glad next`, `!glad d20` and `!glad help` follow the current topic, also if its correction or review sits in another thread.
- In the channel, `!glad status` looks for missing answers in up to three threads of the topic, newest answers first. If it leaves any out, it says how many it checked.
- `!glad context` says whether the working copies of a new project room contain earlier history.
- Only answers posted in the same thread can be quoted there.
- Links to a conversation find reviews inside another thread. The inbox leaves out deleted rooms.
- Assignment notices wait for a short outage. After your check mark the proposal's card becomes the status post, and a check mark that gets no reply in time says so.
- Revealing the available answers from another thread ends the waiting round. The project test result still appears if the first answer was left out.
- `!glad stop` in a closed room says that it is closed. A closing phrase links the assignment that still waits for you.
- If a client is signed out, the proposal stays and `!glad refresh` continues after you sign in.
- A diff that would need more than four posts appears as a file list.
- A project test that timed out, was stopped or could not run is no longer reported as failed. Notices show the full reason why an assignment holds.
- `!glad change-group` keeps a saved brainstorm a brainstorm.
- A result of an assignment still reaches you after `!glad back`, as a new post in the channel.
- If the engine or Mattermost fails right after a message was taken, the thread says so. It used to disappear without an answer.
- Code blocks sent from the terminal and in a shared history keep their `@` and `![`. A shared history is German throughout if the channel is.
- Mattermost's rate limit delays a post instead of marking it as uncertain.
- `!glad status` describes the last step and the state in the language of the channel.
- `!glad work Answer …` answers the open question whatever its capitals.

Assignments and points

- Answers and usage counts are kept when the database is busy as a step finishes.
- If a correction undoes the whole change, the assignment holds before a test or review.
- A writer that a usage limit stops halfway through a change starts again from the last recorded version. The half change used to end up in the commit.
- Replacing a link with a file, or a file with a link, needs your decision like any other link.
- Stopping a room also closes an assignment that is held, finished or still a proposal.
- A text that only names the first line of a private key keeps what follows it. Everything up to the end used to be removed from exports and copies.
- Writer and reviewer follow the verb in each name's own clause and respect "not". Unclear sentences leave both fields open.
- An assignment for a point that compares two statements includes both.
- With `--red-green` you can choose between the point and room commits later. A budget you set stays.
- Caches permitted with `--test-read` are found at their usual place in the home, so `cargo test --offline` works.
- The list of changed tests no longer reports `.skip(1)` on a Rust iterator.
- A decision no longer names a commit as checked if the check was skipped. Exports show the commit of the quotation and of the latest check separately.
- An exported decision no longer counts turns whose virtual machine could not be set up.
- Points carried into a revised review can be rechecked after the old room lost its working copies.
- Forseti can cite a confirmed finding that is not fixed yet, and sources whose names contain commas. A decision step quotes the findings behind its point numbers. A reply that mixes a missing fact with a recommendation is shown in full.
- The writer keeps your earlier answers during the whole assignment. Reviewers see them as requirements, and receive the complete diff up to 512 KiB.
- Previews name the files a writer may not change and say that waiting for other assignments uses up time.
- Switching an assignment to the decision uses its scope and criteria and keeps your own edits.
- Carried points keep their question and criterion. A claim you left out no longer returns through the inherited question.
- Your checks and decisions go ahead of participant questions that nobody has started.
- Stopped reviews keep their published answers readable and refuse late manual ones. After a client ends, `pass` settles its uncertain turn.
- Decision options named “Cancel” or “Abbrechen” can be chosen by name.
- A verdict on a carried point names the new commit only if a reviewer answered there, otherwise the last commit it was checked on.
- Repeating a check with the two statements swapped asks for confirmation.
- Cancelling an assignment, or reaching its deadline, also interrupts the running Codex turn. A new assignment can start after an earlier one expired.
- Rejected findings are remembered across several revisions, and the reviewer sees which review each came from.
- Exports include the criterion verdicts of held and cancelled assignments and name their state. Replies to a point appear under the assessment they answered.
- The assignment record says how many further ignored entries were removed. Overlong lines of a test output are reported as “Long lines removed” instead of possible secrets.
- A review test that cannot start in the sandbox is reported as “Test could not run”.
- Deleting a tracked link or submodule holds the assignment, like adding one. The review prompt keeps trailing spaces of the patch.
- Assignment text and answers accept tabs and Windows line endings. The secret warning of a draft also counts the listed choices.
- Status offers an answer to an assignment only if enough calls are left. The commit of a point is offered as a base only if its working copy is unchanged.
- Coverage lines are recognized with bold keywords, headings and lists.
- Decision steps tell C, C++ and C# apart, accept a bold tag with the colon outside, refuse numbers such as `-1` and close when the room is decided.
- “Do you have sources for that?” goes to the participants, “Do you have my sources now?” is still answered locally. Reports such as “Codex finished implementing it” open no draft.

Repositories and handover

- `adopt handover` follows a separate push address and names the owner of a fork in the pull request. Titles, texts and addresses hide local paths and recognized secrets.
- Accepted work can be adopted for branches with umlauts or special characters, and a branch adopted again counts as the latest.
- A registered checkout that lost its Git folder no longer passes its work permission to the repository around it.
- Suggestions for GitHub repositories use no Git settings or login of this computer.
- A downloaded source with an SSH address can be updated and removed after its remote branch was rewritten.
- Work can be adopted in a shallow checkout after its target branch moved. Suggested pushes send no tags.
- Previews of adoptions and new versions mask recognized secrets. A provider token used as the user name in a Git address is masked too.
- Removing a source is refused while it still holds submodule repositories. A branch switch names a remote branch that is in the way.
- Adoption uses the branch when a tag has the same name, and the approval command keeps `--ticket`. The preview refuses a branch name Git cannot create next to an existing one.
- The handover shows how many earlier commits the target branch lacks.
- Repositories such as `.github` work for issues, links and handovers. Issues with control characters can be attached, and the preview counts what was removed or left out.
- A source counts as newer only if its branch is ahead. A missing copy is reported with the command that removes it.

Terminal and second opinions

- **F6** shows what is really sent: the recipient of an addressed message, notebook grants, the opening question and the Git diff of a follow-up. It checks all of it for secrets. `second --room` checks the same material.
- Changing the VM setting of a room requires a new preview of `second --room`. If a VM cannot start, the room pauses and the same command continues later.
- A second opinion can be fetched after the room stopped or a session took the seat. Cancelled turns are reported at once.
- Independent checks, moderators and decision steps keep your text after Esc or a failed send, and warn about a possible secret the first time.
- Esc in the preview for marked points returns to the question and keeps the text and the selection.
- An addition the running client did not take in returns as its own draft for the participant who missed it. **m** lists such drafts with their recipients and sends one only after you confirm. The message you are writing stays as it is, and Enter sends only that message.
- **+** keeps the seat of an addition that was saved or refused, and takes it from an `@name` at the start of the text. An unknown seat or an unclear name keeps the form open instead of reaching everyone.
- The message form and **+** show who gets the text while you type. If the participant you address is renamed in another window meanwhile, you are asked to check the recipient before anything is sent.
- Switching chats keeps the first unread answer. Enter in a paused or expired chat explains how to go on.
- Passing a turn keeps the seat's client. Saved brainstorms keep their purpose and size.
- Rejected decisions and assignments keep your text. Cross-checks and Git reviews keep separate drafts with their test setting.
- Unread starts at the earliest new answer. Deleting the open chat returns to the list.
- A question between participants can be started, passed or answered before you decide.
- Without frames, pasted text keeps its first line break and Tab inserts spaces. With NO_COLOR the selection stays visible.
- New conversations keep the saved speaking order and profiles.
- Calling an unfinished second opinion again warns before the other agent would read your answer.
- The `voice` preview names the `--client` needed for sending.
- Changing the group of a room from the channel explains a problem with the directory.
- **F6** and the message form name the running session that holds a seat, and the client profile that starts if it ends before you send. For a decision step it also shows and checks the points, sources and earlier answers added to the request.
- `@Codex` and `@Claude` address the seat that client is working for, otherwise the seat it answered for last. The @ picker replaces an address you already chose.
- Chats open at the first unread reply or at the end. The view jumps to a new turn and otherwise stays where you were reading.
- Refused dates and verdicts, and rechecks with a wrong path or revision, keep the filled form. “Fixed” is offered only when the point was checked on another commit.
- The desktop alert no longer reports complete replies when a client failed.
- The full form asks only for the profile of the participant you address. In narrow terminals the footer shows the typing keys while you write.
- Repeating an approved second opinion with `--issue` after ten minutes says that the code was already used.
- **F8** and failed sends name the actual reason and the key that reopens your draft. The guide explains a decision step without turns left.

Clients, VMs and maintenance

- Stopping a Codex turn while it starts reaches that turn. Shutdown waits for VM cleanup and for a cancelled base test.
- An answer from a VM is saved before the VM is removed. A session from a deleted VM can no longer be continued by mistake.
- Live answer previews stop before private notebook changes.
- `pair` starts both seats of a discussion with `--order together`.
- Interrupting a round returns turns that no client has claimed yet.
- Quarantine and retirement keep every checkout that an unfinished assignment needs. Rescue also works while another room is busy and in a restored home.
- Expiring evidence or decisions removes them from history and carried points too. Exports mark the gap.
- `scripts/rollout.sh` installs exactly the build it checked, keeps local language files, uses `CARGO_TARGET_DIR` and no longer lets failed runs displace usable backups.
- If the engine does not reply in time, the message says how to check for a new room before you repeat the command.
- Watchers reconnect after an interrupted connection and announce a turn only when time and budget remain.
- Codex answers are saved before its session is cleaned up. Notebook access is checked again before each prompt.
- Retirement skips checkouts it cannot archive. A failed backup names the room and path.
- Expiring evidence also removes the prompts of later rechecks, and works in restored homes.
- `gladsheim turn` names the turn its prompt belongs to, even if a newer message replaced it. Shutdown is refused while an answer is still starting the turn it asked for.
- An unreadable `config.toml` refuses a note change and keeps the answer. Revealing with a missing answer saves the automatic checkpoint.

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
