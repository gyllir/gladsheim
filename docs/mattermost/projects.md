# Mattermost projects

Use a [private channel](use.md#use-it) to choose a repository, check the
revision and approve a review. For host settings see [setup](setup.md#configure-on-a-linux-host-with-user-systemd).

**Contents**

- [Find a repository and ask both reviewers](#find-a-repository-and-ask-both-reviewers)
- [Manage repositories from the channel](#manage-repositories-from-the-channel)
- [Propose a repository](#propose-a-repository)
- [Download a public commit on first use](#download-a-public-commit-on-first-use)
- [Move a conversation to a specific revision](#move-a-conversation-to-a-specific-revision)
- [Choose the same checkout in the terminal](#choose-the-same-checkout-in-the-terminal)
- [Assign work in a thread](#assign-work-in-a-thread)

## Find a repository and ask both reviewers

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
before sending the question or use `!glad cancel` to withdraw. After you remove
the reaction, the bridge does not send the next question and says so. Later
questions continue the previous topic. The bridge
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
owner must first [grant a project test](../reviews.md#review-a-change).

If the permission has a [setup command](../assignments.md#prepare-a-fresh-checkout),
the preview shows it too. It runs before the test.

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
If a client reports a different model name, the answer shows it. A different
family triggers a warning. After reveal, `gladsheim usage ROOM` lists the
names too. The tally keeps the requested profile.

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
attempting the same request. For files and issues, `!glad retry` creates
another preview for approval. An ambiguous launch has no such retry.

If the private bridge loses the engine reply while opening an approved
two-person Git review with desktop access, it checks the existing receipt
once. Both starts must be confirmed for that exact, still hidden review.
The bridge rechecks the audience, source, approval and settings before
connecting the thread. This check cannot start a job. If it cannot confirm
the review, inspect both jobs in the terminal before taking further action.
A bridge crash or an interrupted worker requires separate recovery.

## Manage repositories from the channel

The engine keeps one list of repositories for the channel, the terminal and
the CLI. A change in one place shows up in the others within 30 seconds.
Before a direct review or approval of a group review with files, the bridge
checks the current project path and revision. If they changed, check
`!glad repos` and send a new request.
Use an HTTPS or SSH remote for `!glad repo add`. The bridge refuses local
paths and `file://` URLs before asking Git for the branch or commit.
It checks the URL again when you approve a saved preview. The 15-minute
timeout for Git operations still applies while a change of readers holds
channel posts.

If Mattermost temporarily cannot return a check mark or the card it
belongs to, the bridge checks again until the card expires. This applies
to repository changes and assignments. The bridge reports a failed check
or an expired card in the thread.

| Message | Result |
|---|---|
| `!glad repo add NAME URL [BRANCH]` | Shows URL, branch, commit, target folder and required free space. Nothing is downloaded yet. React with ✅ on that card within ten minutes to clone. Private repositories use the Git login (SSH key or credential helper) of the account running the engine. |
| `!glad repo update NAME` | Fast-forwards a managed copy. For a registered local checkout it reads the current HEAD without changing files. |
| `!glad repo pin NAME COMMIT` | New conversations use this commit while the branch moves on. `!glad repos` shows when a newer commit is available. |
| `!glad repo unpin NAME` | Follow the branch again. |
| `!glad repo switch NAME BRANCH` | Shows the new branch, its commit and what stays (pin, earlier conversations), then ✅ switches a managed copy. A new commit on the remote after the preview voids it. |
| `!glad repo remove NAME` | Shows whether a copy Gladsheim created will be deleted, then ✅ confirms. A checkout you registered yourself is never changed or deleted. |
| `!glad repos` | Lists every repository with branch, effective commit and pin. |

Managed clones live in the `sources` directory configured in the engine
home's `config.toml`. Use an absolute path outside the home. The default
for a standalone Unix installation is `~/.gladsheim-sources`. The [user
units](setup.md#install-the-host-files) use `~/.local/share/gladsheim-mattermost/home-sources`.
Leave these copies clean for fast-forward updates. Work assignments use
separate clones. Register an existing checkout on the host with
`gladsheim source local NAME PATH`. Use the same engine home as the bridge.
Projects declared in `room.json` remain read-only in the picker.

`source add` checks the downloaded copy before registration. `source local`
checks HEAD in a temporary copy and leaves your edits alone. Git may report
an unchanged CRLF file as modified because of line ending rules. Gladsheim
accepts that case. If the checkout differs for another reason, the error
names the file so you can check its rules in `.gitattributes`.

Keep credentials out of URLs. For private repositories the service user
needs Git access in its service environment, including access to the SSH
agent if used. Clones and updates run in the background with a 15-minute
limit. After a bridge restart, the bridge keeps the output until it can
verify that the process has ended. If it cannot identify the process,
it leaves the operation pending and sends no stop signal.
[Updating a source](../development/surface-parity.md#updating-code-and-integrating-work)
keeps the commits of existing discussions intact.

## Propose a repository

A GitHub link for a new repository, including a pull request, issue or file
link in a request for a repository, can trigger an anonymous HTTPS lookup. Inspect the proposed branch,
commit and destination. The link alone does not establish which changes
are under review. Approve with ✅ to download that commit, use
`!glad cancel` to drop the offer or `!glad link` to check again. For a
private source, use the offered command to add it through the host's Git
account.

## Download a public commit on first use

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
and can exceed the estimate. The first download has a 100-second
timeout, because the channel waits for it. Add a larger repository with
`!glad repo add` first.
Set a filesystem quota where a hard cap is required. After fetching,
Gladsheim checks the tree before checkout and
checks the combined workspace estimate before starting reviewers. On a
failure check the directory and permissions, then reply `!glad refresh`
to review the retained question. Inspect interrupted staging directories
named `gladsheim-fetch-*` before manual cleanup.

## Move a conversation to a specific revision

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
- If the proposal changed, expired or could not be verified before launch,
  use `!glad refresh` in the proposal thread. The bridge
  rebuilds the preview from your original message, including an edited
  question. Inspect the changes before approving. The old check mark
  cannot approve this replacement. `!glad cancel` drops the proposal.
  The private service polls reactions while previews are open.
- Reviewers start fresh with the requested question. No earlier discussion
  is copied. Use `!glad reveal` to compare both reviews. Wait for all replies,
  including replies to `@Name?`, before using `!glad back` to return to the
  parent conversation in that thread. Return
  before you open another review there or open it from the channel.

## Choose the same checkout in the terminal

The running bridge writes the approved project names, paths, fixed revisions
and destination metadata to `mattermost.json` in its private engine home on
startup. Restart the bridge after changing project pins. No login token is
copied. In the same home, **G** (chat) and **n** (review) open the chooser
outside a checkout. From the message field press **F8** to change projects.
Local history is separate and never changes the bridge's allowlist.
Choose **Manage repositories** in that chooser to add, update, pin, unpin
or remove the same repositories as `!glad repo` in the channel.

## Assign work in a thread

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

A running session can [hand over unfinished work](../second-opinion.md#hand-over-unfinished-work)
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

A long report arrives in numbered parts. The criteria table masks the same
credentials as the assignment plan.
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
holds the post. An uncertain delivery is never repeated. After `!glad back`
the result appears as a new post in the channel.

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

A setup command runs in each fresh copy before the writer and the test. If
it fails, the assignment holds and the thread names the setup as the reason.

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
| `!glad work adopt` | Previews a new branch with the accepted work as one commit in your registered checkout. ✅ on that card creates it. No file, other branch or remote changes. With several fitting checkouts name one: `!glad work adopt SOURCE [BRANCH]`. Add `\| Message` for your own commit message. |
| `!glad work handover` | Shows the push and pull request commands for you to run. The pull request includes criteria, tests, verdicts and coverage, corrections, owner answers and the acceptance reason when available. The bridge runs none of them. |

The commit carries the Git name and address set in that checkout. Choose
another author on the host with `gladsheim adopt branch ROOM --author "NAME <ADDRESS>"`.
The card shows author, message and the reviewed commit with the same content.

Previews and commands appear complete and unchanged in a code block. A
preview too long for one post gets no card: the thread names the host
command that shows and approves it, for example
`gladsheim adopt branch ROOM --source app --branch topic`. A mistyped
`!glad work adopt` or one sent before acceptance is answered with the right
form and never starts an assignment.
