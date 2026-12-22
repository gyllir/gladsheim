# One private Mattermost room on a local engine

This opt-in pilot takes text questions from one private channel. Its owner
and a dedicated service account work there; anyone else the owner invites
[reads along](#let-others-read-along). It uses HTTPS polling
and a local engine on the bridge host. The selected profiles run under the engine
owner's account. Use only a trusted personal test channel. A Mattermost
account with access to the owner's session can spend the owner's model turns.

**Mattermost can be your only front end.** [Set up the Linux host once](#configure-on-a-linux-host-with-user-systemd)
from a shell. The engine and bridge run as user services. No terminal UI
needs to be running. The host still needs working client logins and access
to the repositories you choose. To also use the terminal, connect it to
[that same home](#continue-on-the-desktop). See [what leaves the host](../../docs/data.md#what-leaves-the-machine).

## Use it

The channel supports [both ways to use Gladsheim](../../README.md#gladsheim).
Ask several participants from the start with the commands below. Or keep
working with one agent in its own session, give that session a seat and
[share the room](#continue-a-terminal-discussion-on-mobile). In the thread,
`!glad b Question` then asks the second participant alone.

Start with `!glad help` in the channel. This lists the profiles without
launching a model. By default only commands starting with `!glad` can
start a turn.

For a dedicated private channel you can set `"conversation": true` in
`room.json` and restart the bridge. **Every new ordinary text message
from the operator can then spend two turns and share its text with both
configured providers.** Enabling this leaves older messages alone and keeps
your existing discussions. Set it back to `false` and restart to return to
commands only.

- A closing phrase alone (`Danke`, `Danke dir!`, `Super, danke`, `passt`,
  `Thanks` or `👍`) starts no turn and stays out of the queue. The bridge
  reacts to that message when possible. A question such as
  `Thanks, what about X?` still goes through. Pending moderation steps,
  choices and questions keep their usual answer handling. While an assignment
  waits for you, the bridge answers that nothing was approved and names the
  next step. Use
  `!glad next Thanks` to send those words explicitly.
- Just type a question. Your first message opens a discussion. Further
  channel messages continue the latest topic. Both participants receive
  the shared context. A standard two-seat text chat opens in order.
  Chat and brainstorm follow-ups default to simultaneous answers.
  Use `!glad order round-robin` for sequential replies from now on or
  `!glad d20 Question` to roll for just one round.
- Replies appear under the message you sent. Reply inside any previous
  discussion thread to pick up that topic without changing the channel's
  current topic. One follow-up can wait for an open round to finish.
  Pause or stop cancels that follow-up. Edits and deletions invalidate it.
  If you edit or delete a question after the round starts, the bridge
  withholds any replies it has yet to post. You can ask again once the round ends.
- Use `!glad chat` with a question to start fresh. Use `!glad review` for
  independent answers. A plain message never reveals a blind review.
  A closed or exhausted topic needs an explicit new start.

| Message | Result |
|---|---|
| `!glad chat What would make a good rainy Sunday?` | Two participants answer in sequence. |
| `!glad review Does remaining >= 0 reject a zero balance?` | Two independent answers stay hidden until both are ready and you reveal them. |

### Find a repository and ask both reviewers

1. Ask “Which repositories are available here?” in conversation mode
   or send `!glad repos`. The bridge lists the channel's approved repositories
   and tells you whether this conversation already has a checkout.
   This also works when the current conversation has no turns left.
2. With one available repository, react with ✅ on the proposal. With several,
   reply with the number in that thread first (`!glad pick 2` also works).
   Check the commit, recipients and limits. You can use the displayed
   `!glad start CODE` instead of the reaction.
3. In conversation mode, if the card says channel and thread, ask your
   question in either place within ten minutes. For example, send
   `!glad d20 What changed overnight?` for a dice roll, or just ask
   the question for round robin. The first question opens a project
   discussion. Each reviewer gets a checkout of the displayed commit
   with history. Both answers appear in order. There is no reveal step.
   For questions about recent changes, Gladsheim can also supply up to
   40 dated commit titles. Titles are evidence to check against the code.
4. Keep writing in the channel to discuss that same revision. The status
   and answers identify the checkout. Older threads keep their own context.
   Use `!glad chat QUESTION` for a new text-only conversation.

A selection made inside an existing thread stays there. In command-only
mode use `!glad next QUESTION` in the selection thread. Remove the reaction
before sending the question or use `!glad cancel` to withdraw. The bridge
rechecks the approval, recipients and source before starting. During the
first day after an expired channel selection (including a previous version's
thread-only card posted in that channel), a new channel question may receive
a fresh proposal containing the question. It requires a new approval.
While that question is pending, `!glad status` and `!glad help` point to the
proposal. Further channel questions stay unsent. Approve the exact question
or use `!glad cancel` to return to the previous topic. Older threads still
use their own context.
An old reaction cannot authorize a broader audience or replay an old question.
The bridge does not impose OS-level read restrictions.

Use `!glad help` for the next step in this thread. `!glad help all` lists
commands by topic, one per line. An unknown word gets a suggestion and
never reaches a model. In a linked terminal room, **?** or **F1** shows the
commands next to the keys at 80 columns or more.
`!glad extend 20` adds 20 turns to an
idle conversation, `!glad extend 24h` adds 24 hours. A project conversation shows the commit in
`!glad status`. In a conversation-enabled channel a message such as
“Codex implements, Claude reviews” can open an assignment draft for the
current project decision. Reply to that message to edit the draft. Only ✅
on the current proposal authorizes work. Use the original review thread
for a decision that belongs to a different project.

In a shared Git review use the letters in the assignment draft to change
either role. For example, send `!glad adjust writer H` and then
`!glad adjust reviewer C`. A letter selects the completed profile for
that seat, including its model and effort. The bridge offers only profiles
matching the original thread selection. If a local follow-up has changed
a profile, check the draft in the terminal. Changes invalidate earlier
approval cards. The final preview still describes two work roles.

For an independent blind review stay in the proposal thread and use `!glad source NAME QUESTION`.
To review a change, use `!glad source NAME --base BASE QUESTION`.
For example, send `!glad source sample --base main What changed in the installer?`.
The preview shows the full commit IDs for the base and the project revision.
Approval covers both. Moving a branch after approval cannot change either commit.
As in the terminal, the change starts at the last common commit.
This needs local history. A single commit snapshot has none.
`!glad project NAME --base BASE QUESTION` opens the same preview.

The preview warns about likely secrets in the question, quoted sources and the supplied
diff. It skips binary files and checks no other committed history.
The warning shows a count and up to five locations. Only known forms
are detected, so silence proves nothing. The same warning appears for
quotes, a change of group and a follow-up from a decision. A preview
masks matches with `[removed]`. Approval covers the warning and sends
the original material to the model. Remove sensitive text and preview
again if needed. Plain messages have no new step.

Use `!glad project NAME --test QUESTION` or `!glad source NAME --test QUESTION`
to run the permitted project test once on the pinned commit. Check the
command and time limit before approval. This needs native clients. The
owner must first [grant a project test](../../README.md#review-a-change).

The thread shows **Project test running** while a worker runs the test in
the assignment test box. It checks permission again before starting.
The bridge posts the result once, even after a restart. The thread and
each reviewer get the command, result and quoted last lines of output.
The engine replaces likely secrets with `[removed]` before saving or
sharing test output. The result records the removal, also in assignments.
A failed test still starts the review. Room and client time limits start
after the test. Use `!glad pause` or `!glad interrupt` to end the test
and pause the room. Use `!glad stop` to close it. If the test is interrupted,
check `!glad status`. Nothing retries automatically. Resume and start the
ready turns in the terminal to continue without another test.

For a fault, try `!glad source sample --template Diagnosis Why does startup fail?`.
Two seats independently rank three to five possible causes. Each gives a
prediction and the cheapest check that could disprove it. Fixes wait for
evidence of a cause. The **Security** role checks access and data exposure.
**Documentation** checks for outdated README text, help and examples.

For two independent checks, send
`!glad source sample --template "Requirements and rules" Does this meet the plan?`.
You can add `--base main` before the question. The same options work with
`!glad project`. Quote template names that contain spaces.

Check the template, both roles and any acceptance criteria on the preview
before approving. Add `--criteria "Tests pass"` after the template to
override its criteria. Change the request and refresh the preview before
approving it. Only home templates can supply criteria.
Use separate lines inside the quotes for two to twenty criteria.
The reviewers see C1, C2 and so on. After reveal, the thread shows a table
by seat with disagreements first. Missing or unreadable lines count as
`not checked`. A single paragraph keeps the usual review.

Seat A checks requirements against your question, attached sources and
specification, issue or plan files. Seat B quotes written project rules
with their paths. It checks terms against `GLOSSARY.md` when present and
quotes the line for each conflict. Unwritten design concerns stay ordinary text.
Use `!glad reveal` to see the findings as numbered points. After reveal
the thread and `!glad points` flag places missing from the reviewed commit.
In a revised review the same path and line show an earlier rejection and
its reason. Neither note changes the verdict. Start a revision in the
terminal or with `gladsheim revise`. Its preview lets you omit rejected
points from the next prompts. A missing
specification or missing written rules get a point too. The built-in
roles' fixed paragraphs appear as **Not checkable** with the missing source.
They stay open in `!glad waiting` and count separately in `!glad tally`.
Close them like other points. The decision lists
unresolved points. If the roles or guide change, use `!glad refresh`
and approve the new preview.

After reveal, each project review shows what the reviewer says it checked
and what it left out. Use `!glad waiting` before deciding and `!glad why`
for the record. Missing coverage never prevents a decision.
If Claude reports a different model name, the answer shows it. A different
family triggers a warning. The tally keeps the requested profile.

The equivalent CLI for an ordered Git discussion is
`gladsheim project-chat --repo PATH --revision SHA --order d20 -- QUESTION`.
Upgrade the bridge, CLI and engine together before using project discussions.

`!glad context` adds details about the current participants and supplied
material. Use `!glad context sample` to select a specific project. A bare
`!glad link` shows available repositories unless it replies to a GitHub
link. Simple repository list questions in German or English, including
`!glad chat welche repos sind hier freigegeben`, are answered locally.
Use `!glad next` to address the models explicitly in an ongoing chat.

An operator can opt into local code review by adding a projects object to
room.json. Each name maps to an absolute path on the engine host and a
full commit ID. Example (replace the sample ID with a real commit) —

    "projects": {"sample": {"path": "/srv/sample", "revision": "0123456789abcdef0123456789abcdef01234567"}}

Use !glad project sample Check the installer as a new message. This
authorizes both configured reviewers to read their own checkout, including
local history. The project must already be on the list. A source
change requires an updated pin. With no projects configured only text is
available. If preparation fails, the private thread can show the hostname,
workspace path and free space. Correct the problem and reply with !glad retry.
The bridge checks the original message, commit and recipients again before
attempting the same request. An ambiguous launch has no such retry.

If the private bridge loses the engine reply while opening an approved
two-person Git review with desktop access, it checks the existing receipt
once. Both starts must be confirmed for that exact, still hidden review.
The bridge rechecks the audience, source, approval and settings before
connecting the thread. This check cannot start a job. If it cannot confirm
the review, inspect both jobs in the terminal before taking further action.
A bridge crash or an interrupted worker requires separate recovery.

### Manage repositories from the channel

The engine keeps one list of repositories for the channel, the terminal and
the CLI. A change in one place shows up in the others within 30 seconds.
Use an HTTPS or SSH remote for `!glad repo add`. The bridge refuses local
paths and `file://` URLs before asking Git for the branch or commit.
It checks the URL again when you approve a saved preview. The 15-minute
timeout for Git operations still applies while a change of readers holds
channel posts.

| Message | Result |
|---|---|
| `!glad repo add NAME URL [BRANCH]` | Shows URL, branch, commit, target folder and required free space. Nothing is downloaded yet. React with ✅ on that card within ten minutes to clone. Private repositories use the Git login (SSH key or credential helper) of the account running the engine. |
| `!glad repo update NAME` | Fast-forwards a managed copy. For a registered local checkout it reads the current HEAD without changing files. |
| `!glad repo pin NAME COMMIT` | New conversations use this commit while the branch moves on. `!glad repos` shows when a newer commit is available. |
| `!glad repo unpin NAME` | Follow the branch again. |
| `!glad repo switch NAME BRANCH` | Shows the new branch, its commit and what stays (pin, earlier conversations), then ✅ switches a managed copy. A new commit on the remote after the preview voids it. |
| `!glad repo remove NAME` | Shows whether a copy Gladsheim created will be deleted, then ✅ confirms. A checkout you registered yourself is never changed or deleted. |
| `!glad repos` | Lists every repository with branch, effective commit and pin. |

In a Git review, `!glad work --template "Build" Codex implement, Claude review`
takes acceptance criteria from the owner's template. The same options work
with `!glad fix`. Explicit `--criteria "Tests pass"` wins. Without either
option the draft uses the decision criteria or the review criteria.
Check the card and edit it with `!glad adjust criteria TEXT` before approval.
With separate criteria the acceptance card shows each reviewer's verdict
per criterion. It flags a `pass` with a `not met` criterion. The owner
can still accept the assignment.

For a bug fix, put `red-green` before the assignment in `!glad fix` or
`!glad work`. This option is off by default and needs a configured project
test. Check it on the proposal. Once the writer passes, the same test runs
on a private copy of the review base with only the changed tests.
**Red-green proven** means it fails without the change. A build failure
counts. A pass there or no changed tests uses a correction. With none
left, the assignment holds. If the test cannot run, review can continue.
Reviewers and the acceptance card show the result.

A running session can [hand over unfinished work](../../README.md#hand-over-unfinished-work)
with `gladsheim delegate`. The room stays local until the owner shares it
with **M**. As for other Git rooms, the channel needs the exact checkout
and commit. With `--with-edits` this is the snapshot commit. Check the task,
criteria, scope and recipients in the share preview. In that thread use
`!glad work` for the assignment. The acceptance card compares the reviewed
commit with HEAD before the session's edits. It includes those edits too.

While a delegated room stays local, the bridge mentions the owner in a new
channel post when the assignment is complete, held or uncertain. The post
gives only the state, the first eight characters of the room ID and where
to look. Open the room and press **8** or run `gladsheim work ROOM status`
with the full ID. A reply to the post only gets the same hint. The delegate preview
shows when to expect this notice. Use `--quiet` on both calls to skip it.
Other local assignments send no notice.

While an assignment runs, `!glad work` shows the current step and how many
seconds have passed since the client last reported activity. In a blind room
only the step count appears. The bridge updates the status post in place.
After a bridge restart, use `!glad work` to follow the assignment again.

In a linked room the bridge mentions the owner in the assignment thread
for the same three states. It shows the short task, writer, required
reviewers and verdicts, project test, reason for a hold or uncertain
outcome and the next step. Use `!glad work` for details. A correction
that returns to the queue, a pause, acceptance or cancellation stays silent.
Each new occasion gets at most one post. The bridge skips states reached
before the upgrade or more than a day ago. A changed or deleted original
holds the post. An uncertain delivery is never repeated.

The owner can add up to eight `--review-files PATH=PROFILE` rules to
`gladsheim source allow` on the engine host. For example,
`--review-files core=codex:gpt-6.3-astra:high` requires that permitted
profile for changes under `core/`. The assignment preview shows the paths,
profiles and maximum calls. The plan's reviewer and each distinct matching
profile review the tested commit independently. A correction starts a new
set of reviews against the original base. If the remaining calls cannot
cover all required reviews, the assignment stops before the first one.
Use `!glad work` to see each verdict, its reason and the reported coverage.
The acceptance card also shows coverage. Missing coverage leaves acceptance available.

The worker runs the configured project test on a separate copy of the base
before the first writer call. The thread flags a test that already fails.
The writer gets the command and output tail. A failure after a writer call
uses one correction and sends the evidence back to that writer. Only a
passing revision goes to review. A start failure, timeout or exhausted
limit holds the assignment. The owner sees the writer's summary in
`!glad work` and at acceptance. Reviewers do not see it.

When a writer or reviewer asks a question, read it with `!glad work`.
Only the owner can send `!glad work answer Text` in the original thread.
The same profile gets the question and answer. A writer keeps unfinished
edits. The answer uses one more approved call. Gladsheim refuses if the
remaining calls cannot cover the required work. It adds the wait for
the owner to the deadline. Ordinary `!glad work pause` and
`!glad work resume` keep the deadline. Answer the requirement or repair
the environment. For an unknown reason, read the question. To extend
permissions, stop and approve a new plan. Older assignments keep their
original rules.

After all required reviews pass, send `!glad work accept` in the original assignment
thread. Before the diff, check the list of added, changed or deleted test
files. It shows line counts and new skip markers. Deletions and files with
a net loss of lines come first. Reviewers get the same list. It never
blocks acceptance. The bridge posts the diff from the approved base to the reviewed
commit in up to four code blocks. If it needs more space, you get the file
list and the number of omitted lines. Read the full diff under **8** in the
terminal. The card still allows acceptance.

Use `!glad work accept | Reason` to include an optional reason. Check it on
the card. Approval records it with the acceptance. It appears in `!glad why`,
the export and the adoption preview.

Check the commit, base, files and line counts, project test, each reviewer's
verdict and reason, the end of each review and the limits on the card. Only the owner's ✅ on the latest
unchanged card within ten minutes accepts that revision. Editing the request
also voids the card. The engine checks the revision again. Nothing is pushed
or merged. Use `!glad work stop` to decline. After a lost reply, check
`!glad work`. The bridge never retries acceptance.

After you accept in the thread or terminal, the thread takes two more messages.

| Message | Result |
|---|---|
| `!glad work adopt` | Previews a new branch for the accepted commit in your registered checkout. ✅ on that card creates it. No file, other branch or remote changes. With several fitting checkouts name one: `!glad work adopt SOURCE [BRANCH]`. |
| `!glad work handover` | Shows the push and pull request commands for you to run. The pull request includes criteria, tests, verdicts and coverage, corrections, owner answers and the acceptance reason when available. The bridge runs none of them. |

Previews and commands appear complete and unchanged in a code block. A
preview too long for one post gets no card: the thread names the host
command that shows and approves it, for example
`gladsheim adopt branch ROOM --source app --branch topic`. A mistyped
`!glad work adopt` or one sent before acceptance is answered with the right
form and never starts an assignment.

Managed clones live in the `sources` directory configured in the engine
home's `config.toml`. Use an absolute path outside the home. The default
for a standalone Unix installation is `~/.gladsheim-sources`. The user
units below use `~/.local/share/gladsheim-mattermost/home-sources`.
Leave these copies clean for fast-forward updates. Work assignments use
separate clones. Register an existing checkout on the host with
`gladsheim source local NAME PATH`. Use the same engine home as the bridge.
Projects declared in `room.json` remain read-only in the picker.

Keep credentials out of URLs. For private repositories the service user
needs Git access in its service environment, including access to the SSH
agent if used. Clones and updates run in the background with a 15-minute
limit. After a bridge restart, the bridge keeps the output until it can
verify that the process has ended. If it cannot identify the process,
it leaves the operation pending and sends no stop signal.
[Updating a source](../../docs/surface-parity.md#updating-code-and-integrating-work)
keeps the commits of existing discussions intact.

### Bring text into a room

Send `!glad issue URL QUESTION` in the channel for a conversation.
Use `!glad source NAME --issue URL QUESTION` for a review of a configured
project. Use a public `https://github.com/OWNER/REPO/issues/N` or
`https://github.com/OWNER/REPO/pull/N` link. The host needs `curl`.
It reads the public API without credentials. A link alone never loads the
issue text. For a private or missing item you can paste text yourself.

The dated snapshot quotes the title, state, author, body and comments
in order. A pull request includes file names and line counts. The checkout
supplies the diff. The text reports omissions after a line cut or three
pages of 100 entries. It gives no permission to run commands or follow links.

The owner can attach up to four UTF-8 text files to a question in the
paired channel. Use `!glad chat QUESTION`, `!glad review QUESTION` or
one of the commands above. Check the names, sizes, SHA-256 digests and
secret warning. Approve with ✅ on the card or `!glad start CODE` in its
thread. Approval sends the exact snapshot in the preview. Changing the
post or file list invalidates it. All room sources together have a limit
of eight items and 64 KiB.

In a running conversation, attach files to `!glad next QUESTION`, a
question for one participant or a plain question in conversation mode.
They go with that message only. The question and files together fit
in 64 KiB. The answer record names the files. A reply can quote them.
The bridge checks the content regardless of file name or media type.
One invalid file stops the whole message. Describe images in text.
Gladsheim keeps file text in the state database with the other evidence.
Mattermost and model providers have their own retention policies.

### Propose a repository

A GitHub link for a new repository, including a pull request, issue or file
link in a request for a repository, can trigger an anonymous HTTPS lookup. Inspect the proposed branch,
commit and destination. The link alone does not establish which changes
are under review. Approve with ✅ to download that commit, use
`!glad cancel` to drop the offer or `!glad link` to check again. For a
private source, use the offered command to add it through the host's Git
account.

### Download a public commit on first use

To start without a local clone, add a separate entry under `projects`.
Use a trusted public repository and an approved full commit. For example,
replace the example commit and path below and restart the bridge.

    "projects": {"pilot": {"path": "/srv/gladsheim/sources/pilot",
      "github_snapshot": "example/demo",
      "revision": "0123456789abcdef0123456789abcdef01234567", "reserve_mib": 128}}

Create only the private parent directory. On Linux and macOS it must be
owned by the current account with mode 0700. On Windows provision a
private ACL for the account running Gladsheim. Check any additional ACLs
yourself. Use a fresh target for each revision. An existing unrelated
directory or changed checkout blocks the operation.

1. Paste `https://github.com/example/demo Can this install offline?` in
   conversation mode, or send `!glad source pilot Can this install offline?`.
   For multiple allowed links, pick a number. The preview checks the
   destination, free space and recipients. No repository is downloaded yet.
2. Check the host, commit, question and recipients. Cancel with `!glad cancel`
   or approve the exact preview. With `!glad repos`, selection alone also
   waits for a question. The bridge checks consent again after the download.
   Removing a reaction during transfer can leave a local checkout. It
   prevents the model start if detected at the second check.
3. Gladsheim fetches only the pinned commit over anonymous HTTPS. It keeps
   the clean shallow checkout for reuse. Earlier commits are unavailable.
   This option does not move branches or apply a later upstream change.
   For a saved group, download first via **F8** on the host.

The reserve is an operator estimate in MiB. The transfer size is unknown
and can exceed the estimate. Set a filesystem quota where a hard cap is
required. After fetching, Gladsheim checks the tree before checkout and
checks the combined workspace estimate before starting reviewers. On a
failure check the directory and permissions, then reply `!glad refresh`
to review the retained question. Inspect interrupted staging directories
named `gladsheim-fetch-*` before manual cleanup.

### Move a conversation to a specific revision

- In the thread, send `!glad source sample Can this install offline?` for
  a preview of the configured local commit. Omit the question to reuse the
  opening question of that room.
- To allow a public GitHub source, add `"github": "owner/repository"` to
  the matching project entry. Maintain a dedicated clean copy on the host.
  Its Git history can reach both reviewers. Keep private refs out of it.
  In conversation mode paste the repository URL. The bridge looks up public
  HEAD for that exact approved name over anonymous HTTPS. It verifies
  that commit in the local copy. It never fetches missing files, moves
  branches or contacts an arbitrary pasted URL. Sync a stale copy and
  use `!glad pick 1` to recheck without retyping the question.
- For a private repository or a development branch, map its GitHub name
  to a fixed local commit using `github_pinned`. Choose either `github`
  or `github_pinned` and use each repository name only once. The pinned
  form never looks up GitHub HEAD. The operator supplies a local copy
  with approved history and updates the revision when needed. For example,

      "projects": {"pilot": {"path": "/srv/pilot", "revision": "0123456789abcdef0123456789abcdef01234567", "github_pinned": "example/private"}}

- Send `!glad link https://github.com/example/private Check the installer`
  or post the link and question as plain text in conversation mode.
  If the project is missing, the bridge retains a reference to the original
  post. A short follow-up such as “What does that mean?” in the same thread
  or directly after the rejected channel post gets a local explanation.
  After the operator adds the mapping and restarts the bridge, reply
  `!glad refresh` in the original thread. To retrieve an older rejected
  link without a saved proposal, reply `!glad link` to an unchanged
  top-level link post. The bridge only prepares a preview. Neither a
  configuration change nor a restart approves it. Use `!glad cancel` to
  discard the proposal. Changing access does not refill an old discussion.
- For two links in one message, choose `!glad pick 1` or `!glad pick 2`.
  The preview shows the selected commit, recipients, question and limits.
  Within ten minutes react with ✅ (white_check_mark) on the exact
  preview, or send the `!glad start CODE` shown there in the same thread.
  The service checks the owner's identity, source message, recipients,
  revision and preview again. Bare `!glad start` cannot authorize a review.
  A later default branch change cannot replace the pinned commit.
- If the proposal changed or expired, use `!glad refresh`. The bridge
  rebuilds the preview from your original message, including an edited
  question. Inspect the changes before approving. The old check mark
  cannot approve this replacement. `!glad cancel` drops the proposal.
  The private service polls reactions while previews are open.
- Reviewers start fresh with the requested question. No earlier discussion
  is copied. Use `!glad reveal` to compare both reviews. After delivery
  `!glad back` returns to the parent conversation in that thread.

### Follow a round

Watch the reactions on your question. 👀 means A is working and 🧠 means B
is working. A single status reply shows both profiles and who is waiting.
In a discussion you can read the first answer while the second participant
works. In a blind review both can work at once and neither answer appears
before reveal. A working participant's line names its current step, such as
the file it reads or the command it runs. A blind review shows only the
number of steps. Status follows the engine on a roughly three-second poll.
In an open room the status quotes the last 600 characters as the participant
writes. The quote is unfinished. It can change completely after a tool call.
The bridge edits it only when it changes and at most once every three
seconds. It posts the answer separately and clears the quote. Everyone
in the channel can read it. Mattermost may retain earlier edits.

Once all answers in a blind review arrive, the bridge mentions the owner
once, even across a restart. Use `!glad reveal` to publish the answers together.

Long answers, reports and records arrive in numbered parts of up to 3,500
characters each. The bridge prefers a paragraph break, then a line break,
then a space. It cuts a word only if needed. Each part closes an open code
block and the next repeats its fence and language. Records keep their indentation.

After delivery the status shows turns left, one command for what needs
you and reported context per seat when available. The next round replaces
that status once the bridge records the new post. It only deletes its own
unchanged status after all answer parts have receipts. Additions, stops,
limit notices and failures stay in the thread. An assignment keeps its own
status. If the service cannot delete a post, it leaves it in place and
continues without retrying the deletion.

Short jobs may finish between polls. The service needs permission to edit
its own posts and manage its own reactions. If a status update fails,
answers can still arrive. Use `!glad status` for a fresh snapshot.
After reveal it shows reported context use and window size per seat.
A dash marks missing data. A turn shows when its client reports compaction.
Gladsheim never requests compaction.
The bridge names empty answers, timeouts and sign-in failures when known.
A tool error adds a warning to the published answer. It can limit the
review. The bridge never retries the turn automatically.
The status post and each answer show the Git revision supplied to that turn.
A recheck can use a different commit. An excerpt alone is marked
“claim only, no Git working copy”.

The progress post and `!glad status` show provider warnings for the current
round, including a reported reset in UTC. A warning allows an answer to
arrive. A refusal names the participant and the affected window if known.
Check delivery on the engine host before trying again. The bridge never
retries a refused turn on reset. A provider can omit the reset or the
entire notice. The bridge receives no account balance in these notices.

Send the following as **thread replies**. With conversation enabled, you
can also send them in the channel for the current topic. Webhooks and
edited messages do not start turns. The command prefix is literal.
Only questions accept [text files](#bring-text-into-a-room). Other commands
with files get one refusal in the thread. The bridge replies in English by default.

| Thread reply | Result |
|---|---|
| `!glad reveal` | Publish both initial reviews to this thread. |
| `!glad next Which assumption would change your answer?` | Use the room order. Chats and brainstorms default to simultaneous replies, reviews to round robin. |
| `!glad d20 What happens exactly at the boundary?` | Roll for speaking order. The second participant sees the first answer. |
| `!glad order round-robin`, `!glad order together` or `!glad order d20` | Short forms include `rr`, `rotate` and `dice`. Set the order for every later question to the group, here and in the terminal, until you change it. `!glad order` and `!glad status` show it. `!glad d20 Question` stays a one-off. |
| `!glad a Check the example` or `!glad b Check the example` | Ask one participant. The reply is shared history. |
| `!glad add Zero is valid.` | In the thread only. Add to every fresh client currently working in this room. No new turn. |
| `!glad add B Check Windows too.` | Send the addition only to seat B. A single letter from A to H at the start always names a seat, so don't begin a text for everyone with the word “A”. |
| `!glad correct Consider Windows too.` | Save a correction in this thread. No model call. Replaces the previous draft and cancels any queued automatic follow-up. |
| `!glad next` or `!glad d20` | Send that draft to both participants once the room is ready. Use the normal order or roll for order. |
| `!glad discard` | Drop the correction without removing the original chat message. |
| `!glad interrupt` | End outstanding replies in an open discussion and pause. Spent turns stay spent. Remote requests can still finish. |
| `!glad status` | Inspect the phase, active participants, pause state, turns, draft and gaps in posted answers. |
| `!glad pause` or `!glad resume` | Control new starts. A running request may finish. Resuming alone sends no question. |
| `!glad stop` | Close this thread. Calls already sent might keep running. |

These commands require an owner reply in the thread itself.

| Terminal key | Thread reply | Result |
|---|---|---|
| **y** before reveal | `!glad reveal partial` | Confirm with the displayed command within ten minutes. Unstarted opinions are marked missing permanently. |
| **,** | `!glad catch-up` | Read new shared replies and unresolved points. Moves the bookmark up to the first private reply. |
| **;** | `!glad highlights` | Read questions, objections, proposals and repeated lines. |
| **N** | `!glad name B Skeptic` | Rename a participant in an open chat or brainstorm. The seat keeps its history. |
| **j** | `!glad points` | Read all points, including closed ones. Use `!glad waiting` for open decisions. |
| **=** | `!glad compare` | Compare the revealed review with its preceding revision. |
| **y** after reveal | `!glad adr P1 P2` | Post a draft without saving a file. Use `!glad adr` for a decision without separate claims. |
| **e** | `!glad export` | Post the detailed decision record to everyone in the channel. Private exchanges block this export. |
| **4** | `!glad export reader` | Post a reader copy without private exchanges or internal identifiers. Long records span several posts. |

Use `!glad guide NAME` for **h**, `!glad why` for **1** and `!glad continue`
for **K**. The letters A to H always select seats. Use `!glad c Question`
for **f** (Ask C). For **r** or **c**, select the author or another participant
with `!glad quote A 1.1` or `!glad quote B 1.1`, then send `!glad ask Question`.

An addition waits for each client's confirmation. The progress post shows
which clients took it in and which were too late. Nothing is retried.
After the round you can send missed text with `!glad next Text`.
Ordinary messages keep their usual behavior. Only the owner's unchanged
command counts. Check `!glad status` after an uncertain reply.

In a blind review, omit the seat to reach all active reviewers.
A targeted addition stays out of the other reviewers' prompts until
reveal. Channel members can still read your post. Later participants see
confirmed additions with the question in shared history. For a running
session or a manual turn, ask in the next round. For assignments and checks
tied to approved material, prepare a new correction or check.

Use `!glad d20 Question` to roll once.
The progress post shows the rolls and actual speaking order. A draft belongs
to the current thread and last turn. Changing or deleting its source or
advancing the room invalidates it. A draft is visible to channel members.
Use the separate private notes in the terminal for personal material.

If a reply vanishes, status reports its position. Check the original in
the terminal. The bridge can recover a lost acknowledgement by matching
one unedited post in the same thread. It never silently reposts a missing
answer. This check covers answers tracked since this bridge upgrade.

Check `!glad defaults` before starting and `!glad status` in the thread.
With shared defaults a new room starts with 20 turns and 24 hours unless
configured otherwise. Legacy profile pairs in `room.json` use 12 turns and
24 hours. Limits apply to the room. There is no global spending limit.

## Configure on a Linux host with user systemd

These steps cover a **new** installation. For an existing service see
[rollout](#roll-out-a-new-build-on-the-host). Use a normal account with
user systemd, LoadCredential support, Git, Python 3.11+ and your chosen
native clients on the service PATH. Sign in as the engine owner. Check
that the services can run while you are away from the terminal.

For Codex, run `gladsheim doctor` with the service environment. The engine
needs a ChatGPT file login and a working permission profile. Each seat in
each room and each assignment step has a private Codex home. The bridge
receives no login copy. See [Codex file access](../../README.md#codex-file-access).

### Install the host files

Run these commands in one shell from the root of an extracted Linux
pilot ZIP. For a source build, set `binary=./target/debug/gladsheim`
instead after [building](../../README.md#try-it-offline).

```sh
umask 077
binary=./gladsheim
lib="$HOME/.local/lib/gladsheim-mattermost"
cfg="$HOME/.config/gladsheim-mattermost"
state="$HOME/.local/share/gladsheim-mattermost"
units="$HOME/.config/systemd/user"
export GLADSHEIM_HOME="$state/home" GLADSHEIM_WORK="$state/work"
mkdir -p "$lib" "$cfg" "$GLADSHEIM_HOME" "$GLADSHEIM_WORK" "$units"
"$binary" compatibility
install -m 700 "$binary" "$lib/gladsheim"
cd integrations/mattermost
install -m 600 bridge.py addressing.py assignment.py projects.py sources.py fresh.py steps.py successor.py transport.py texts.py de.json "$lib/"
install -m 600 gladsheim-engine.service gladsheim-mattermost.service "$units/"
python3 "$lib/bridge.py" --help
"$lib/gladsheim" setup
"$lib/gladsheim" defaults --global
```

Choose two profiles in `setup`. You can repeat a number to use the same
model twice. Check that the output of `defaults` names both seats.
If setup finds no usable profiles, check sign-in on this host and repeat
setup. For an existing config use `configure`. The prompt to open
`room` after setup is optional. The units start the native engine for you.

### Connect one private channel

Create a private channel with only the owner and a separate service
identity. Give that identity a limited-lifetime access token and store
only the token in `$cfg/access` with mode 0600. Keep it out of Git, logs
and command arguments. Save the following as `$cfg/room.json`. Replace
the origin and IDs with your own immutable Mattermost IDs.

```json
{
  "url": "https://mattermost.example.org",
  "team": "TEAM_ID",
  "channel": "PRIVATE_CHANNEL_ID",
  "owner": "USER_ID",
  "language": "en",
  "conversation": false,
  "bot": "SERVICE_ACCOUNT_ID",
  "shared_defaults": true
}
```

The optional `language` setting controls channel messages. Omit it or use
`"en"` for English. Set it to `"de"` for German and restart the bridge.
Existing rooms stay linked. The terminal and command line stay English.
The bridge leaves questions, answers and code as written.

Both languages accept the German aliases. For example, `mehr`, `neu`,
`wechsel`, `punkte`, `vergleich` and `weiter` correspond to `extend`, `catch-up`,
`change-group`, `points`, `compare` and `continue`. You can still use
`teil`, `jetzt`, `lesbar`, `bis`, `ohne`, `ja`, `nein`, `frisch`, `frage`,
`kriterium`, `rot-grün`, `reihum`, `gleichzeitig` and `w20`.

To add a language, put a UTF-8 file named `xx.json` next to `bridge.py`.
Use two lower-case letters for `xx` and set `language` to that code.
Copy the English keys from `de.json` and translate the values. Keep all
placeholders such as `{name}` and use working commands. Missing entries
use English. The bridge refuses an invalid code or a missing catalog.
The engine supplies English handover text for languages other than German.

Run the read check first. It verifies the channel and service identity
and reports additional readers. Resolve any unexpected audience before
enabling the bridge.

```sh
python3 "$lib/transport.py" "$cfg/room.json" "$cfg/access"
```

### Start and check the services

Enabling the bridge allows the owner to spend turns on these accounts.
The first poll starts at setup time. Leave `conversation` off to require
explicit commands.

```sh
systemctl --user daemon-reload
systemctl --user enable --now gladsheim-mattermost.service
systemctl --user is-active gladsheim-engine.service gladsheim-mattermost.service
```

Look for two `active` lines. In the channel, send `!glad help` and
`!glad defaults`. Check the replies and profiles before spending turns.
Then try a text-only review entirely in Mattermost.

1. Post `!glad review Does remaining >= 0 reject zero?` in the channel.
2. In its thread, wait for both replies to be ready and send `!glad reveal`.
3. Send `!glad b Evaluate the expression at zero.` in that thread.
4. After the answer, send `!glad decide Require a positive balance | 0 >= 0 is true`.
   Inspect the result with `!glad why`.

The review uses two model turns and the follow-up uses one. The decision
records your conclusion. For missing replies, inspect
[status and delivery](#recovery-and-limits) before retrying.

### Roll out a new build on the host

From the root of a source checkout on the host that runs both units,
run the rollout script. It is only available in the source tree.

    scripts/rollout.sh

It builds the checkout, stops the bridge and waits up to 15 minutes for
the engine to become idle. With both units stopped, it saves the programs
and checks SQLite backups of both databases under
`~/.local/state/gladsheim-rollouts/`. The new engine opens each room on a
copy of the backup with native work disabled. If this fails, the previous
services restart. Otherwise the script installs the new engine and the
bridge files from the commit. After a successful rollout it keeps the
newest five of its backups and removes older ones.

The engine service can start approved turns immediately. If either service
fails its checks, keep the new programs and both databases. The bridge
stays stopped. Check the [rollout
recovery steps](../../docs/update.md#recover-from-a-failed-rollout).

With `--detach` the script runs as its own user
unit, so a turn inside the engine can ask for the rollout and end before
the engine restarts. Clients that wait with `turn --follow` keep waiting.

## Record the outcome in a private thread

Channel copies of an ADR, an export or a pull request command include
the warning and mask matches. Local decision exports keep the original
text. Use `gladsheim --channel-report export ROOM` to inspect the masked
copy locally.

Send `!glad board` in the channel for one overview you can pin. It links
questions to their threads. Due items come first, followed by other items
waiting for you, running rounds and assignments with their start time and
step, and up to five recent completions from the last 24 hours. Blind
reviews show only step counts. The card fits 15 entries. Use `!glad inbox`
for more pending decisions.

The bridge checks once a minute and edits the same post when needed,
including after a restart. Edits are silent. Mentions continue as usual.
Repeat `!glad board` to move it. Use `!glad board off` to end it.
Deleting the card stops updates silently.

Dates and times in the channel use the time zone of the host. To choose
another one, run `systemctl --user edit gladsheim-mattermost` and the same
for `gladsheim-engine`. Add `Environment=TZ=America/New_York` under
`[Service]` and restart both. The same local time appears as
`2027-01-15 21:09 CET` in English and `15.01.2027 21:09 CET` in German.

Send `!glad inbox` in the private channel to see pending decisions. Follow
a thread link, read the evidence with `!glad why` and use `!glad waiting`
to see the current references. Each page inspects up to eight bound
threads. Rooms with due items come first, then the newest rooms. `!glad inbox 2` checks the next page. If a thread
cannot be verified, the page reports an incomplete result. A point that
was deferred stays on the list. Refresh the list after deciding.

The overview links the first 60 characters of the room question and the
date to the thread. It shows point references and status.
Both lists include open Forseti questions, assignments that need the owner
and blind reviews ready to reveal. The answers stay hidden.
Each entry shows its age. Open the thread and use `!glad step`
or `!glad work` for details.
Everyone in the channel can also read up to 160 characters of each listed
point or Forseti question from its thread.
The bridge checks dates only for bound room IDs. It never requests a global list from the engine. Resolve points in their
original threads. These commands do not call a model.

- `!glad waiting` shows the current open and deferred points. Review changed
  criteria or evidence with `!glad why` before deciding. A reassessed point
  uses its current version, for example `!glad confirm P2v2 | Tested on Windows`.
  P2 by itself always means the first assessment. If the evidence changes
  after the list appears, the bridge shows the current list and records
  no verdict.
- `!glad recheck P2 B criterion Windows` asks seat B to check just P2.
  Use `!glad recheck P2 fresh B criterion Windows` for an independent fresh
  client with B's profile. A finding starts from its original answer and
  commit. Check the preview and repeat the command with the code shown.
  The point keeps its number and earlier assessments.
- `!glad defer P1 | Missing upgrade test | Does Windows require elevation?`
  keeps P1 open. Use `confirm` or `reject` in place of `defer` to settle it, or `fixed`
  once the room reviews a descendant of the commit where the point was reported.
- `!glad defer P1 until 2027-01-15 | Reason` keeps the point visible with its date.
  `!glad decide Decision until 2027-01-15 | Evidence` brings a decision back
  only when due. Both commands accept `2027-01-15` and `15.01.2027`. Use today or a
  later date on the engine's local calendar. Check dates in `!glad why`,
  the export or the ADR for the selected points.
  From that date, look for **due** in `!glad inbox` and `!glad waiting`.
  Follow the link to open the room. Use `!glad continue Question` to continue,
  `!glad revisit 2027-03-01` to move the decision or `!glad revisit none`
  to clear the date. Nothing starts or posts by itself.
- `!glad decide Document setup | INSTALL.md line 2 | Windows upgrades still open`
  closes the conversation. The last field is optional. Include the evidence
  in the second field. The checked revision comes from the room.
- `!glad continue Question` in a decided thread previews a follow-up
  conversation: your question, the decision with its recorded evidence,
  objection and follow-up, the recipients and the answer limit. Nothing has
  started. Send `!glad continue yes` after the latest preview appears. The
  preview must stay unchanged. Approval opens a thread linked both ways and starts
  its first round. `!glad continue no` cancels. `!glad continue` alone lists the
  linked threads. The decided thread stays unchanged. Only decisions recorded
  with `!glad decide` in this channel can be continued here; the approval code
  stays on the bridge host and is never posted.
- `!glad why` posts the decision, evidence, quoted findings and their history
  in the private thread. This includes human findings recorded in the terminal.
  A later assessment leaves earlier reasons and objections in the history.
  Use **1** for the same view in the terminal or **y** for a local ADR draft.
- Only the owner can request `!glad tally` or `!glad tally 30` for the last
  30 days. Everyone in the channel can read the tables. They cover all rooms
  in the engine home. They show profile names, counts and reported usage.
  Room names, questions, paths and finding text stay out. Long tables continue
  in more posts. See [how the tally counts findings](../../README.md#tally-contributions-by-profile)
  and [usage](../../README.md#tally-usage).

## Start with one person or a group

### Ask Forseti

* For a plan before you start, send a separate message such as
  `!glad advice B Compare two queues`, or with a goal
  `!glad advice B minimize data loss | Compare two queues`. Choose A or B
  from `!glad defaults`. Only the chosen profile receives the thought and
  goal with the built-in role names. The model gets a fresh workspace without
  project files or history. The reply proposes an order, a role per default
  participant and a guiding question. Regular channel messages continue
  the previous topic.

  ```text
  !glad advice B Compare two queues
  !glad clarify For the homelab        (only if Forseti asked one question first)
  !glad adopt                          (or: !glad adopt Architect | Skeptic)
  ```

  `!glad clarify` takes only your answer and returns the plan. `!glad adopt`
  starts the conversation with the plan's order and roles. Its first message
  is your thought followed by the guiding question. With your own roles it
  starts with your thought alone. A reply that is no usable plan says so and
  names both ways on.
* To get a summary, reply in the open thread with `!glad forseti B` or
  `!glad forseti B focus on failover`. Choose a seat free of a running session. That participant
  gets the shared context and spends one of the thread's remaining turns.
  It starts fresh, without its earlier session or notebook. The reply names
  agreement, disagreement and missing evidence, then one next question or a
  decision draft. Neither takes effect automatically. Send the question
  yourself with `!glad next`, or decide with `!glad decide`.
* If a session holds the seat, keep it. Use `!glad forseti fresh B` for
  one summary or `!glad step start fresh B` for the next question. B
  selects a model profile for one turn. The client sees the shared
  discussion. Decision steps also receive the room's selected source
  snapshots. Both turns run without a Git working copy by default.
  In a Git room, use `!glad step start fresh B --checkout Question` or
  `!glad forseti fresh B --checkout Focus`. Check the commit and confirm
  with `now CODE` as shown. This grants read-only access to the snapshot
  and history for one turn. Use `!glad step --checkout 2` for the next turn.
  With access, Forseti checks facts there first and cites the file and line.
  A session, notebook and vote stay with their owner.
  `!glad step 2` continues a step with that profile. A step opened on
  the desktop with a profile outside the thread must be answered there.
  If a start is uncertain, check `!glad status`. `!glad unrequest`
  withdraws the outstanding request and keeps a started turn charged.
* To get to a decision step by step, reply in the open thread with
  `!glad step start B` or `!glad step start B Your question`. B names only the
  next question you can decide, with options and a recommendation, or the one
  missing fact. Answer with `!glad step 1`, `!glad step ok`, a short text of
  your own, or `!glad step unknown` for a fact you do not have.
  In conversation mode the bridge checks a plain thread reply in this order.
  A selected paragraph (`!glad quote`) comes first. Then an open decision step
  takes a number, `ok` or `yes` for the recommendation, or `no` for an option
  named No. `stop` ends an open step. Other text follows the usual rules.
  Without an open step, `2` reaches the participants as usual.
  A number outside the offered options shows the valid numbers and spends no turn. `!glad step`
  alone shows the open step again. `!glad step stop` closes the step in
  the terminal and the thread. It sends nothing and costs no turn. Use
  `!glad step start B` to begin again. `!glad stop` stops the whole room.
  Each step spends one of the room's remaining turns. An entry that fits no
  open step sends nothing.
  [More on steps, limits and errors](../../README.md#decide-step-by-step).

### Choose participants

Start a new channel topic with `!glad solo Question` for profile A alone,
`!glad brainstorm Idea` for the default brainstorming pair, or
`!glad chat Question` for an ordinary conversation. Use a saved group to
pick other profiles. Replies in a shared thread stay visible to everyone.
Address a single participant with `@C Question` or `!glad c Question`.
Use `!glad context` to see which letters, profiles and roles apply.
A normal reply asks everyone in conversation mode. Use `!glad d20 Question`
to roll for speaking order. A full round needs one turn per participant.
The progress post lists each participant. Only A and B have reactions on
the original question.

## Ask one role about a paragraph

Save a group with `z` after everyone has answered in the terminal. In Mattermost,
`!glad groups` lists groups of one to eight with complete profiles. Start a new thread
with `!glad group Installation | Can I update without administrator rights?`.
This reuses the saved roles, model profiles and speaking order. It starts
with fresh history and no previous source attachments.

To change the group in this thread (**2**), reply with `!glad change-group Installation`.
Check the recipients, question, published history and limits. Repeat the
displayed command with its code within ten minutes to start the first
round. The new room takes over this thread. The old room, files and
sessions stay intact. A changed preview needs a new approval.

For independent reviews, send `!glad group-review sample Installation | Does the installer need root?`
as a new message. Pick a pinned project from `!glad repos` and a saved
group from `!glad groups`. Each member gets a fresh copy including local Git
history. The saved group supplies roles and profiles. The selected project
supplies the commit and, with shared defaults, the time and turn limits.
A limit below the group size prevents the entire start. Use `!glad reveal`
to publish the answers together. A preparation retry checks the saved
group version, checkout, commit and recipients again.

In that thread use `!glad quote Operations 2.1` to preview the first paragraph
of answer 2. `!glad quote Operations` picks the first paragraph of the latest
answer. A seat letter works if two roles have the same name. The preview
shows the exact text, participant and audience. The selection takes effect
only for questions posted after the preview. If delivery is uncertain,
the bridge checks for one exact copy of the preview. Until it finds one,
a plain reply starts no turn. No turn is spent on previews.
Use `!glad ask What is your evidence?`, or simply write the question as a
reply in conversation mode. Only Operations answers. Everyone in the group and
the private channel can see the exchange. Use `!glad cancel` to discard the
selection. A new turn or ten minutes invalidate the selection.

To ask about several open points, send `!glad ask P1 P3 P4 | Question`.
Omit `| Question` to keep each point's own question. Seat A answers by
default. Use `!glad ask B P1 P3` to choose B. Check the preview and repeat
the command with `now CODE` at the end within ten minutes. One approval
covers up to five points in one turn. The participant gets the selected
paragraphs and questions. The reply links each point to its numbered
paragraph or to the whole answer if unclear. Use `!glad points` to find
these links again. The points stay open.

With one statement the checker tries to refute it. To compare two, wait
for the first preview and send `!glad quote + 1.2`. This adds paragraph 2
of answer 1 as the opposing statement. Both paragraphs must already be
published in this thread. Check the new preview before asking. The checker
gets quoted text without author labels and weighs the evidence for each
statement. It may conclude that neither holds. The point keeps both sources.

For an independent check, use `!glad fresh What is your evidence?` after
the preview. The selected profile checks the excerpt in a new client without
the role or the participant's session. Everyone in the thread sees the result.
A request to a participant who holds the seat can draw on their own session.
A regular native quote check includes the seat's role brief.
If the same commit, material, question and criterion already have an answer
in this room, the preview names the earlier turn. Only case and surrounding
whitespace are ignored. Confirm with `!glad ask Question | now`.
In `!glad ask What do we do now`, the last word stays in the question.
For a fresh client, repeat the message with `now CODE` as shown.
A recheck still needs a change to its current basis.
For `!glad recheck`, the preview names the fresh client. Release the
seat first if a running session holds it. Changing the profile requires
a new approval.
In a code review, use `!glad original Operations` to preview a check against
the pinned checkout. Use `!glad argument Operations` to switch back. These
checks use fresh sessions without unrelated attachments or room history.
Immediately after a published check you can switch modes or roles and
use `!glad ask` to repeat the same question. The first assessment remains
visible. To include room history, use a regular directed reply such as
`!glad @Operations What about upgrades?` or ask both with `!glad next` and
your question. Avoid channel-wide mentions that may notify people.

## Choose the same checkout in the terminal

The running bridge writes the approved project names, paths, fixed revisions
and destination metadata to `mattermost.json` in its private engine home on
startup. Restart the bridge after changing project pins. No login token is
copied. In the same home, **G** (chat) and **n** (review) open the chooser
outside a checkout. From the message field press **F8** to change projects.
Local history is separate and never changes the bridge's allowlist.
Choose **Manage repositories** in that chooser to add, update, pin, unpin
or remove the same repositories as `!glad repo` in the channel.

## Continue a terminal discussion on mobile

Use the engine home of the running bridge with desktop and conversation
enabled. Open **g**, **G** or **n**. For **n**, reveal both independent
answers first. After the round ends, press **Shift+M**.
Check the destination, exact text, profiles and remaining turns. **Esc** backs
out. **Enter** publishes to the configured private channel. Wait for the
linked status. Reply in the new thread or continue the current topic in the
channel. Sharing starts no models. Your next question uses the original
room, history, budget and deadline. To continue from another computer run
the terminal client on this host over SSH. Other homes stay separate.

Linking disables notebook permissions that you granted locally. Previewing
or cancelling before publication leaves them intact. Review access in the
terminal with **6**. If necessary, grant access again before starting a
fresh turn. Previously proposed notebook edits cannot be approved after
linking. Review the messages for quotes from private sources before sharing.

Only open, revealed groups with remaining time and turns are eligible.
Every seat needs a completed reply, from a model start or from the running
session that holds the seat. Such a seat shows as `A Name (session)`. A
message in the thread then gives the session a turn. No fresh client starts for that seat. The
status card names such a seat `Session`. It reads "waiting for the session"
while the session waits for its turn with `gladsheim turn`, and "disconnected,
will answer after reconnecting" while nobody does. The turn
stays open for the session. Direct questions and quote checks need no
fresh client for that seat. In an ordered round the engine starts the
next free seat after the session answers.

This indicator measures recent polling. While a session writes a reply to
a one-shot `turn`, it can appear disconnected. See [what the session flags mean](../../README.md#seat-a-running-agent-session)
before requesting another answer.

A session can also speak up by itself with `gladsheim report`. The thread
then shows "**A reports**" and mentions you, so Mattermost notifies you.
Nobody is started and no turn is used.

Git requires exactly one approved pin for the
original local Git root and the full commit. If two names match, keep one
and restart the bridge. A different clone at the same commit cannot take
its place. For a room created before schema 9, start a new review from
the approved checkout. In the thread, use `!glad context` to see whether
the first answers were independent or the second speaker saw the first.
The export excludes private notes, isolated exchanges and files. Published
replies may still quote sensitive sources. Previews cover up to 128 KiB.
The request expires after 60 seconds. A changed preview needs a new approval.
If delivery is uncertain, check the channel and bridge records. Some posts
may already be visible. The bridge never automatically creates a second
thread for that room. Back up the bridge database with the engine.

## Continue on the desktop

For the supplied units run the following on the bridge host. Substitute
`attach` for `room` for a read-only view.

```sh
GLADSHEIM_HOME="$HOME/.local/share/gladsheim-mattermost/home" \
  "$HOME/.local/lib/gladsheim-mattermost/gladsheim" room
```

From another device, [open this room through herdr](../../README.md#work-with-an-engine-on-another-machine).
It stays open on the bridge host when you disconnect.

Search with `/` and open the result to see
the latest unread answer. Press `.` for a private note stored on this
engine. Anyone with owner access to its data can read it. Notes stay out
of prompts and chat. Use `m` to ask everyone or address one reviewer.
The shared message field tells you when your question and replies will go
back to the original private Mattermost thread. Send once with Enter.
Keep the initial reveal in chat. CLI submissions, earlier jobs, hidden
answers and other rooms are never automatically posted by this path.
Use a separate home for unrelated private work. Shared room history can
enter later prompts.

The status below each desktop answer survives restart. Queued means the
bridge is waiting to publish. A changed or deleted original, changed
audience or replaced thread can hold a message. After a lost receipt the
bridge looks for one matching, unedited service post in the same thread.
It never automatically retries an ambiguous post. Check the thread before
taking any manual action. This also applies to individual parts of long replies.

[Upgrade the engine, clients and bridge together](../../docs/update.md).
Check for protocol 24 and engine schema 16 with `gladsheim compatibility`.
Stop the bridge, let outstanding work finish and stop the engine. Preserve
the engine home and the separate `bridge.db` before restarting. Use matching
backups for a rollback only before the new engine can start work. Upgrading alone
does not publish room history.

## One settings file for the terminal and chat

With the service home selected, use `gladsheim configure` to change
`[profiles]` and `[limits]`. In a checkout, `gladsheim configure --project`
edits the full project override. Compare `gladsheim defaults` with
`!glad defaults sample` in chat. For text-only questions the bridge uses
home settings. `!glad defaults` previews those settings without starting a
turn. An invalid pair blocks new sends. Use `!glad status` in an existing
thread to see its pinned profiles and remaining turns.

For a legacy room.json containing profiles, keep the same binary directory,
service home and bridge database. Stop the bridge and run

```sh
export GLADSHEIM_HOME="$HOME/.local/share/gladsheim-mattermost/home"
gladsheim configure --import-room "$HOME/.config/gladsheim-mattermost/room.json"
gladsheim defaults --global
```

Restart the bridge. The import keeps the previous pair and limits
(12 turns, 24 hours) and enables shared settings. If home settings already
differ, the command refuses to overwrite either file. Compare the values
and explicitly opt into the desired defaults by setting `shared_defaults`
to `true` in room.json. Keep the legacy profiles there unchanged. They
keep existing threads assigned to this channel. The bridge no longer starts
without `shared_defaults`. Verify project overrides
before creating project reviews. The engine stores the recipients, limits and
project of every conversation when it opens, so existing conversations keep
their choices across restarts.

## Recovery and limits

- Verify the channel membership before use. The bridge checks exact IDs,
  a private channel and the current source before starting and publishing.
  Membership checks and remote posting are separate network requests.
  Previously posted messages remain on the server. Adding another member
  can expose history. Local processes under the same OS identity remain trusted.
- Keep one bridge per channel and one state directory per configuration.
  Changes to legacy profile IDs or audience require a fresh bridge database and new
  threads. Preserve the previous state. For a token rotation replace only
  the protected access file, then restart the bridge and verify access.
- Check `journalctl --user -u gladsheim-mattermost` and the engine view after
  interruptions. The local bridge.db records incoming IDs and outbound
  intents. The bridge looks for an exact match when a round notice loses
  its receipt. It never posts a second copy. A missing notice does not
  block reveal. Check the thread and engine before retrying.
  An interrupted or blocked command may require a new message.
  Avoid replaying an old database. There is no guaranteed delivery.
- The bridge reads the backlog in pages, oldest first. It saves its place
  and skips handled posts. If a channel or post check fails before the
  command takes effect, the bridge can retry within two minutes of the post.
  It checks the original message and room again. For controls such as
  `!glad stop` and `!glad pause`, it records the engine's last turn when
  it first sees the command. If the turn is unknown or has changed, send
  the command again. This includes rounds started in the terminal.
  The bridge never repeats a start after an uncertain reply.
  It refuses model commands older than two minutes when it first reads them.
  A question accepted in time can wait longer than two minutes. The bridge
  checks the post again and sends it when the running round finishes.
  Keep both host clocks synchronized.
  Stop intake with `systemctl --user disable --now gladsheim-mattermost`.
  Inspect active jobs before stopping the separate engine.
- Working files, command arguments, provider histories and chat data can
  contain sensitive text. Gladsheim is single-user: it does not implement
  delegation to other people or independent approvals.

## Rehearse

On Linux with a debug build from the repository root, run
`PATH="$PWD/target/debug:$PATH" python3 integrations/mattermost/check.py`.
This drives the actual engine with local fixtures and a simulated channel.
For a live rehearsal use a separate two-account private test channel.
Open two unrelated topics with distinct markers, restart the bridge, check
that an unrelated reveal leaves the first review hidden, pause in the TUI,
inspect status from chat, resume, reveal and compare the answers in attach.
Run one D20 follow-up. Count provider turns and unresolved receipts.

### Read a terminal review on mobile

Use the running bridge's account, configuration, state database and engine.
Preview locally with the same three paths you use to run the bridge.

```sh
python3 bridge.py CONFIG STATE CREDENTIAL --follow "$REVIEW" --with-reply
```

Omit `--with-reply` for status alone. Check the destination and preview.
To share with everyone in that private channel, post the printed
`!glad watch` command as a new message from the configured owner within
ten minutes. The code works once. Keep replies in this thread.

- `!glad status` refreshes the checkpoint, revision, remaining turns and deadline.
- `!glad read` shares only the previewed published answer. If the latest
  answer changed, make a fresh preview.
- `!glad unwatch` closes the view early. It expires 24 hours after issue.
  Existing channel messages remain visible.

This thread cannot send questions, change the review or start models.
After losing a connection, compare the checkpoint with the terminal
before taking any further action. A chat delivery can lag behind the engine.

Use `!glad waiting` inside a linked thread for open and deferred points,
Forseti questions and assignments that need you. `!glad flag P1 environment | Need a runner` records the
reason and identifies the responsible role. Other categories are `criterion`,
`scope` and `defect`. This leaves the verdict open and triggers no job.
Reasons can appear in `!glad why`. Keep private details out of this record.

## Let others read along

Gladsheim works for one person. To let colleagues follow, invite them to
the channel in Mattermost and send `!glad readers`. The reply names the
readers the service now accepts.

- Readers see **everything in the channel, including its earlier history**:
  questions, answers, previews, project names and paths.
- Only the owner's posts and reactions count. A reader's `!glad` command, ✅
  or plain message starts and approves nothing.
- Any change of members holds the service ("Channel or audience changed")
  until the owner sends `!glad readers` again. This includes changes made
  by an administrator or while the bridge was offline. The bridge checks
  the owner's post and thread before accepting the new readers.
  If that check fails, send `!glad readers` again. The bridge never retries
  this command on its own.
- Platform administrators remain trusted, and a reader can copy a post.

Letting other people ask or steer an agent is outside Gladsheim; see
[One person, their agents](../../docs/scope.md#one-person-their-agents).
