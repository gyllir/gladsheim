# Sources and notes

Check the recipients and the material before sending. Use a source for
a snapshot or grant a seat access to a note in your knowledge base.

**Contents**

- [Bring an existing project into the conversation](#bring-an-existing-project-into-the-conversation)
- [Limit what you share](#limit-what-you-share)
- [Bring one question from Atuin](#bring-one-question-from-atuin)
- [Use a Markdown knowledge base](#use-a-markdown-knowledge-base)
  - [Let reviewers use different parts of a notebook](#let-reviewers-use-different-parts-of-a-notebook)
  - [Choose what to remember](#choose-what-to-remember)

## Bring an existing project into the conversation

Suppose you want ideas for a product that already has a design document.
Press **i** and write “Which problem is still unsolved? Check the design
before proposing features.” While writing, open **F4** (or **Ctrl-O**).

1. Press **t** and choose **Idea workshop**. The first seat explores
   possibilities and the other tests them against a user's daily work.
   Use **Shift** with a seat letter from **A** to **H** to change its role.
   Lowercase **a**, **b** and **c** work too. **s** swaps roles A and B while
   keeping the same models, effort settings and speaking order.
2. Press **f** to select a file or vault note. Leave the line range empty
   for the whole file, or enter e.g. `12-35`. Check the preview and press
   Enter to attach it. Use **g** for one Git file at a specific commit,
   **r** for a previous conversation, or combine several sources.
3. Enter returns to your draft. Nothing has been sent yet. **Send** in the
   message field starts the conversation. Esc in setup undoes setup edits.
4. In an existing conversation, press **m** or **w**, then **F4** to change
   roles or sources from your next shared message onward. Press a source
   number to inspect it and Delete to drop it from future prompts. Earlier
   replies keep their original role labels.

For a public GitHub issue or pull request, press **u** in **F4**. Enter
`https://github.com/OWNER/REPO/issues/N` or `https://github.com/OWNER/REPO/pull/N`.
Gladsheim uses `curl` to read the public API without signing in. Check the
last update time and the quoted text before attaching it. The snapshot includes
the title, state, author, body and dated comments in order. A pull request
also lists changed files and line counts. The snapshot includes conversation
comments and says that it omits review comments. Use the checkout for the diff.
Gladsheim reads up to three pages of 100 files and comments each. It cuts
at a line boundary, removes control characters such as terminal colors and
reports omissions. Paste private material yourself
only if you want to share it.

In [Mattermost](mattermost/use.md#bring-text-into-a-room),
use `!glad issue URL QUESTION` or `!glad source NAME --issue URL QUESTION`.
Attach up to four text files to your question. At the start they become
room sources. Later they go with one message only.

**h** offers a moderator question to the group. With no guide
selected, choose a sequence first. Edit the question and send it, or press
Esc to leave it untouched. Free messages do not advance the guide. Inside
F4, **m** changes the question sequence independently of the roles.
The guide uses configured questions and optional branches. It runs locally
without another model. Each question you send starts a full round.
The guide cannot evaluate answers, detect agreement or decide for you.

Press **2** to start with a different group of up to eight. Profiles use
keys a through h. Custom role instructions cover seats A through H.
Choose empty context or inspect a copy
of the published conversation. Edit the new profiles and roles before sending.

**Who receives what?** Attached snapshots go to all participants and
remain in subsequent prompts, including individual follow-ups. Only the
assigned participant gets their role instructions. Everyone sees role names.
A prior conversation contributes published opening answers, room
questions and replies (including mentions), and the decision if present.
Isolated checks, unreleased older exchanges, notes and original
attachments stay out of that import. Published text
may itself quote sensitive material. Check the preview and the recipients
before sending, especially when changing providers.

The local database retains snapshots. Removing one does not erase
history, model sessions or previous quotes. The limit is eight sources
and 64 KiB of selected UTF-8 text in total. Individual input files may be
up to 2 MiB. Sources do not update automatically. Reattach to refresh.
`gladsheim room-setup THREAD_ID` prints the active settings **including
source text** with likely secrets masked. The decision export lists source labels and SHA-256 digests.

## Limit what you share

Previews warn about likely secrets in the question, selected sources,
quotes and history sent to a new group. The project test confirmation
also checks reviewer role instructions. If an independent check contains
a possible secret, the terminal asks for confirmation before sending it.
Press **Esc** to return to the form. Check the count and up to five
`path:line kind` entries. Gladsheim looks for private keys, common
provider tokens, JWTs, passwords in URLs and random-looking literal
credentials. It detects only known forms, so silence proves nothing.

A preview hides matches with `[removed]`. Approval covers the warning
and **sends the original material**. Remove anything you want to keep
private and preview again. A plain message has no extra step.

While writing, press **F6** to inspect recipients, roles, source labels,
byte counts, the selected quote and shared history. An address such as
`@B` limits the preview to the immediate recipient. F6 lists applicable
notebook grants and checks the current note text for secrets. In the
moderator form (**h**), F6 omits grants because sending advances the
guide and invalidates them. Follow-ups include the pinned Git diff when
present. The opening review question
stays visible and is checked even when you exclude all earlier answers.
So does the proposal of a topic room when it differs from the question.
For a decision step, F6 also shows the points, sources and earlier answers
that Gladsheim adds to the request. If a running session holds a seat, F6
names the session and the client profile that starts if the session ends
before you send. That client gets no notes until you grant them again.
The preview distinguishes the temporary text brief from a project
checkout. In an editable draft,
press **F4** there to select sources. Press **1** to **8** in the context
preview to read the exact attachment retained in the draft. This works
even if the file on disk has since changed. A Git preview resolves the selected
ref without cloning. A branch may move before you send. The material field
in the CLI show result identifies the supplied project commit, if any.
Read-only instructions leave other client capabilities unknown. Byte counts
describe text size. Before sending a group question, use Right to
omit older turns and Left to include them again. Enter keeps that selection
for subsequent messages when you send. Esc abandons the preview edits.
This controls the history supplied to fresh prompts. The opening brief,
checkout, earlier disclosures and existing provider sessions are separate.

All participants see shared sources. In an independent review, Gladsheim
withholds first drafts until reveal. In ordered rounds each speaker sees earlier
answers from that round. In a simultaneous round, those answers enter
the shared history for the next turn. A shared account, tool or external memory may expose data
outside Gladsheim. Review the committed revision with **F6**. If a note
is unavailable, Enter returns to your message without attaching it. To
remove an attachment, press **F4**, its number, Delete, then Enter.

For a new audience, open a **new** conversation, press **F4**, then **e**.
Choose the old thread and a published paragraph. Read it before attaching.
Only that paragraph is imported. The old title, other replies, files and
sessions stay behind. Check the proposed roles and recipients separately.
Later messages stay in their respective rooms.

## Bring one question from Atuin

To bring just one question into a discussion, start a draft and press
**F4**, then **i**. Choose Atuin, a Claude Code JSONL file or a Codex JSONL
file. Select a message or record, text block and line range. Check the
recipients and passage. Esc takes you back to the same selection. For
example, select `2-8` and omit `3,5-6` to share only lines 2, 4, 7 and 8.
Esc again cancels. Enter attaches the preview to the draft. Check **F6**
again if you change recipients. Sending the main draft shares the selection.

The label records prior discussion and the source client when known.
It does not establish that the current model personally saw the material.
The source file path, session identifier and omitted lines stay out of
the attachment. Removing the source with **F4**, its number and Delete
stops attaching it to new prompts after sending the updated setup. Earlier
copies and replies quoting it can remain. Start a fresh room if you need
to exclude that history. To keep a decision locally use **d** then **e**.
Publishing to a vault is a separate choice.

To review a Git project with the passage as your opening question,
from a trusted Git repository run `gladsheim excerpt SESSION_UUID 2 3-5`.
This previews lines 3 through 5 of the first text block in message 2.
Use `--block N` to choose another block. Numbers start at one. Only user and
assistant text is accepted. Atuin returns the thread to the local client.
The client shows the selected lines, repository, commit and SHA-256 digest.

Inspect the preview. Repeat the command with `--approve DIGEST` to create
a local review with that text as its question. The digest covers the selected
text, coordinates, working directory and exact commit. If HEAD moves before
approval, preview again. Both checkouts use the approved commit.
This step sends no model request and never imports the rest of the thread.

## Use a Markdown knowledge base

Configure an existing directory in your owner config.toml. Both permissions
default to false. These permissions apply to the knowledge commands. They
are not a sandbox for the operating system account or a file picked by hand.

    [knowledge]
    root = "/absolute/path/to/notes"
    read = true
    write = false

Use gladsheim knowledge read note.md to read one file. With write enabled,
gladsheim knowledge publish ID decisions/name.md previews the exact export
of a human decision. Repeat with --approve HASH to create a new note. Existing
directories must be trusted and stable. Existing files are never replaced.

### Let reviewers use different parts of a notebook

In a local owner room press **6**. Choose **Set note access**, a seat, one
Markdown file and a profile. A grant applies to this room only. For example,
to let A propose a replacement while B can only consult the same file, set
both global switches above to true and use the following commands with the
profiles you actually run.

    gladsheim knowledge grant ID a claude:sonnet:low plan.md propose
    gladsheim knowledge grant ID b codex:gpt-6.3-astra:medium plan.md read
    gladsheim knowledge rights ID

Select a grant to change or remove it. In the CLI repeat the grant with
`none` to revoke it. An agent needs the current room, seat, provider, model,
effort, job scope and checkout. Check-only excerpts do not get notebook
access. The engine reads the ceiling from the owner's home configuration.
Choose a fresh session after changing rights. A new group gets no grants.
Changing the session ID on a seat or linking the room to Mattermost
disables prior grants. Check **6** and grant access again only where needed.
On upgrade, an already linked room or a room with an identified session
also requires fresh grants. An old proposal stays rejectable, but it can
no longer be approved. A fresh turn is required to use new rights.
Do not paste confidential material into a shared reply. Revocation cannot
withdraw copies already seen. The engine checks grants and the audience
again before sending the prompt. If they changed during startup, the turn
returns to the ready state.

| Permission | What a scoped helper can do |
|---|---|
| read | Consult this one file |
| propose | Read and submit a replacement. Press 6 after reveal to compare the original, target and new text. Keep pending, reject or save. |
| append | Read and add exact text at the end after reveal, without a separate human approval |
| write | Read, create or replace the entire file after reveal, without a separate human approval |

A grant sends the note's full text with the prompt of every started turn of
that seat and profile in this room: the text leaves the machine to the chosen
provider. Point checks of a selected excerpt get no note. A started client
hands in a change only as a block with this turn's marker at the end of its
answer; quoted or unmarked blocks are ordinary text, a broken block saves
nothing. If `config.toml` cannot be read at that moment, the change is refused
and the answer stays. If the note changed after the client read it, append and write
become a proposal for owner review. The same happens to an answer that
arrives before reveal or while the room is paused. The engine handles changes to each
note one at a time. If two clients read the same version, the second
change goes to the owner for review.
Grants do not unlock shell tools inside a read-only model client or isolate
processes that already have direct OS access. Use a private, trusted exchange
directory with a single writer. A check before replacement catches intervening
edits but cannot exclude a concurrent external filesystem change. A replacement
uses a new file, so keep external ACLs and synchronization in mind.

For CLI review, use `knowledge inspect TICKET` from the owner terminal. Repeat
with `--reject` or `--approve HASH`. Check `knowledge rights ID` after a lost
response. An uncertain change needs manual inspection of the file. Changes stay
listed after you stop a revealed room. Giving a seat to a session or back
disables the grants of the room until you grant them again. The engine
accepts one submission per job and note. Changing the original or revoking the
grant invalidates approval. Job receipts and submitted text stay in local state.

### Choose what to remember

Press **6**, then **Checkpoints**, or use `gladsheim checkpoints ID MODE`.
The default `off` keeps job receipts for recovery. `manual` lets you save
a local checkpoint. `agent` lets assigned reviewers save progress. `automatic`
records status on pause, uncertainty, reveal, decision and stop. `hybrid`
combines all three. Switching modes retains earlier notes. `gladsheim notes ID`
and **Saved checkpoints** show reviewer notes only after reveal. These records
remain local even if a notebook is enabled.

For Obsidian set root to the vault or one of its folders. In the composer
press F4 then f and type vault:Folder/Note.md. Select a line range and review
the excerpt. No automatic traversal of links, embeds or other notes occurs.

To reuse a previous decision in a new room use F4 then d. Select a decided
thread and inspect the snapshot. It includes the revision and supporting
evidence. The original conversation, owner field and worktree stay behind.

Preview a single session excerpt with gladsheim import claude FILE 7 --lines 2-4.
For claude or codex, 7 selects the physical JSONL record. For atuin supply
a session identifier and a message number. Use --block for a different text
block. Use --omit 3,5-6 to exclude original line numbers within the range.
Inspect the selected lines for sensitive data. Repeat with --approve
HASH to create a manual topic. This starts no models and imports no checkout.

To supersede a published decision, use knowledge publish NEW_ID new.md
--supersedes old.md. This requires both permissions. Each version records
the predecessor path and its SHA-256. A changed predecessor needs a new
preview. The original file stays intact. Concurrent successors can coexist.

Use knowledge digest ID digest.md for a short summary of shared turns.
Private answers stay out. Each excerpt links to its turn. The decision field stays
empty until a human decides. Read the preview before repeating with
--approve HASH. The summary creates no model calls.
