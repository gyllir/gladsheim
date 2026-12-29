# Moving between the terminal and Mattermost

You can work entirely in the [terminal](../rooms.md#work-in-a-local-room)
or entirely in [Mattermost after host setup](../mattermost/setup.md#configure-on-a-linux-host-with-user-systemd).
To switch between them, use the **same running engine and home**. If the bridge
runs on a different computer, open the room there, preferably
[through herdr](../rooms.md#work-with-an-engine-on-another-machine). Reopen a
running terminal client after updating the executable. An old process keeps
its old menus.

| Goal | Terminal | Private Mattermost channel |
|---|---|---|
| Start a conversation | **g** | `!glad chat Question` |
| Get creative alternatives | **i** | `!glad brainstorm Idea` |
| Ask one model | **o** | `!glad solo Question` uses A |
| Get an opening plan | **F5** in the draft. Answer one clarifying question if asked, then apply, edit or discard order, roles and guiding question | `!glad advice B Thought` as a new post, optionally `Goal &#124; Thought`. `!glad clarify Answer` if asked, then `!glad adopt` or `!glad adopt Role &#124; Role`. |
| Summarize the discussion | **!** and choose a speaker. **;** lists agreement, disagreement, gaps and the next question or decision draft | `!glad forseti B` in the open thread. Optionally add a focus after the seat. Nothing is sent or decided. |
| Ask without taking a seat | **!** → **Independent moderator** or **Decide step by step**. In **c** select a paragraph and press **i** (excerpt) or **Shift+I** (include original code) | `!glad forseti fresh A` or `!glad step start fresh A`. For a check use `!glad quote B 1.1`, optionally `!glad original B`, then `!glad fresh Question` |
| Hear from a running session unasked | It appears in the room as “A reports” | It appears in the thread and mentions you |
| Review a change with its diff | **n**, revision `main..HEAD` | `!glad source NAME --base main Question` or open it on the command line with `new --base` |
| Settle a finding | **j** → Confirm, Reject, Defer or Fixed at a descendant commit | `!glad confirm P1 &#124; Evidence`, also `reject`, `defer`, `fixed` |
| Decide step by step | **!**, then **Decide step by step** below the seats. **!** again answers the open step with a number, a short text or `stop` | `!glad step start B` in the open thread, then `!glad step 1`, `!glad step ok`, a short text or `!glad step stop`. Nothing is decided. |
| Continue from a decision | **Shift+C** in a decided thread: question, choice of carried parts, preview, **Enter** starts. **Shift+K** jumps between decision and follow-ups | `!glad weiter Question` in the decided thread, then `!glad weiter ja` or `nein`. `!glad weiter` lists the linked threads. Only decisions recorded in the channel; no points, sources or commits. |
| Reuse people and roles | **z** → saved name | `!glad groups`, then `!glad group Name &#124; Question` starts a fresh text chat. For Git use `!glad group-review Project Name &#124; Question` |
| Download a configured public snapshot | **F8**, select the GitHub entry and check the commit before downloading | Paste the approved URL and question. Approval downloads the pinned commit before starting. |
| Manage repositories | **Shift+R**, also in an empty room, or **Ctrl+P** → **Repositories**. In a draft: **F8** → **Manage repositories** | `!glad repos` to list, `!glad repo` commands to change the list |
| Pick a known project | Outside Git, **G** or **n** opens the list. Inside Git, press **F8** in the message or repository field. | `!glad repos` and choose the project. Local history stays on the machine. |
| Discuss a commit | **G**, select the checkout, **F6** to preview | Approve the project card and ask a question. Use `!glad context` to verify the commit. |
| Get independent reviews | **n**, then **r** | `!glad source NAME Question`, approve, then `!glad reveal` in the thread |
| Continue together | Use **m** for the room order or **w** for one D20 round | Reply in conversation mode or use `!glad next Question` or `!glad d20 Question` |
| Set the standing order | **Shift+O** cycles together, round robin, D20. First in the action bar and in the **Ctrl+P** list | `!glad order round-robin`, `together` or `d20` |
| Let agents run commands in a VM | **Shift+V**, offered when the engine host has `sbx` | `!glad vm on` or `!glad vm off` |
| Ask a specific participant | **@** in a group | `@C Question` or `!glad c Question`. The answer stays shared. |
| Inspect another answer | **c** to cross-check | `!glad quote C 2.1`, then `!glad ask Question` |
| Share a local conversation with Mattermost | **Shift+M**, inspect audience and text, Enter to publish | Wait for the linked status and reply in the new thread. The same room keeps its remaining turns. |
| Check [provider limits](../reviews.md#provider-limits) | Look below the participant or open **8** for the assignment | `!glad status` for the current round or `!glad work` for the assignment |
| Find pending decisions | **7** opens Waiting for me across local rooms | `!glad inbox` lists linked threads in this private channel. Open one and use `!glad waiting` and `!glad why`. |
| Return to the keyboard | **/** to find the room. Open it and look for the shared message field. | A shared reply returns to its original thread. |
| Assign implementation and review | **8** in a revealed Git review | `!glad work Codex implement, Claude review` in that review. Check the preview and execution mode before authorizing. |
| Change one assignment role | Edit the draft with `writer H` | `!glad adjust writer H` uses the displayed seat in the original thread |

## Where the paths differ

- **Who speaks first?** A new terminal chat defaults to `together`. You
  can change the opening order in the draft. The CLI's `chat` and a
  standard `!glad chat` start with round robin. For later questions,
  chats and brainstorms default to simultaneous replies and reviews to
  round robin. **Shift+O** and `!glad order` change the same setting.
  In round robin and D20 rounds each later speaker sees earlier replies.
  For two independent assessments with an explicit reveal, choose a review.
- **Who can act?** The owner sets up client accounts, profiles, reusable
  groups and project permissions on the host. A saved group can be used
  in the channel. Invited readers can see all channel history. They cannot
  start turns or approve work through the bridge.
- **What can be shared?** Enable `desktop` and `conversation` in the
  bridge. Choose an open, unpaused room with time and turns left. Reveal
  any blind answers first. All jobs must be complete. Each seat needs a
  completed native reply or a reply from the session holding it. A Git
  room needs exactly one matching entry for the original checkout and
  commit. Inspect the preview for quotes from private material. The
  separate mobile watch feature shows a read-only snapshot.
- **Where is the context?** Local recent paths are suggestions. Registering
  a source on the bridge host makes it available to the channel. Keep
  unrelated local work in another home. A room on another engine does
  not appear here by signing in to the same provider.

## Updating code and integrating work

Use the repository picker, the CLI or [the private channel](../mattermost/projects.md#manage-repositories-from-the-channel).
In the terminal press **Shift+R** with the command keys, or **Ctrl+P** and
choose **Repositories**. Neither needs a thread or a draft.
If the picker opens automatically, choose **Manage repositories** directly.
If you are looking at a draft, press **F8** in its question field.
Use the same home in all clients. The bridge can take up to 30 seconds to
refresh its list.

| Intent | Host CLI | Mattermost |
|---|---|---|
| Inspect branch, commit and pin | `gladsheim source list` | `!glad repos` |
| Add a managed copy | `gladsheim source add NAME URL --branch BRANCH` | `!glad repo add NAME URL BRANCH` |
| Register an existing checkout | `gladsheim source local NAME PATH` | Register it on the host first |
| Refresh the source | `gladsheim source update NAME` | `!glad repo update NAME` |
| Keep new rooms on one revision | `gladsheim source pin NAME COMMIT` | `!glad repo pin NAME COMMIT` |
| Return to the recorded branch tip | `gladsheim source unpin NAME` | `!glad repo unpin NAME` |
| Follow another branch | `gladsheim source switch NAME BRANCH` | `!glad repo switch NAME BRANCH` |
| Preview removal | `gladsheim source remove NAME` | `!glad repo remove NAME` |
| Adopt accepted work as a branch | `gladsheim adopt branch REVIEW` | `!glad work adopt` in the work thread, optionally `\| Message` |
| Show push and pull request commands | `gladsheim adopt handover REVIEW` | `!glad work handover` |

In the terminal, **Manage repositories** offers **Switch branch** for a
managed copy, and **8** offers **adopt** and **handover** once work is
accepted. All three surfaces show the preview text of the core.

For a managed download, branch switch, removal or adoption, read the preview. Repeat the CLI command
with `--approve CODE` using the code it returned, or approve the current
card in Mattermost. Omit the branch option or final branch name to use the
remote default. A pin stays active across updates. Existing conversations
keep their original revision. Start a new room to discuss the new one.

- **Managed clone.** Update fetches and fast-forwards. If Git history has
  diverged or the copy contains edits, inspect it before trying again.
  Removal can delete Gladsheim's own clean, marked copy.
- **Registered local checkout.** Update rereads HEAD. Pull in your own
  checkout first if you need newer code. Removal unregisters it and leaves
  the checkout on disk.
- **Static bridge entry.** A project in `room.json` is read-only in the
  picker. Update the configured checkout and revision on the host, then
  restart the bridge. `!glad refresh` rebuilds a proposal. A software
  rollout does not advance a project pin.

### What happens if integration conflicts?

A [work assignment](../assignments.md#assign-the-implementation-and-review)
defaults to rehearsal. For native work the owner configures permissions
on the host and approves the plan separately from the decision.
Gladsheim commits the writer's changes in a private clone. The reviewer
gets that exact revision in a separate checkout. Inspect
`gladsheim work REVIEW status` for the retained copy and test result.

The owner accepts work locally and integrates it through the project's
normal Git process. Gladsheim performs no automatic push or merge into the
target branch. `adopt` puts the accepted content as one commit of the owner on a
new branch in a registered checkout and changes nothing else there. Its preview tries the
merge in a throwaway repository and lists conflicting files with the steps
to resolve them in a separate worktree. Test and review the resulting
revision. Earlier acceptance applies only to the content of the commit it names.
[Git handover](git-handover.md) has the full contract.

## Verification

- `tests/pilot.py` covers the chooser and retained drafts in
  `test_repo_picker`, sharing and restart in `test_terminal_to_channel`,
  and saved groups, mentions, quotes and speaking order in
  `test_channel_rosters` and `test_mobile_group`.
- The Ctrl+P list, kept drafts and ignored chords are in
  `test_palette_keeps_draft` and `test_chords_are_not_commands`, repository
  management without a draft in `test_repositories_without_draft`. These
  drive a Linux PTY. The Windows console is not covered by them.
- `integrations/mattermost/check.py` exercises the adapter with a simulated
  channel. These tests run locally with fixture clients. They do not prove
  that an installed bridge has the right channel, project pins or credentials.
- For an isolated, private deployment check, open **G** from outside Git.
  Verify the pinned commit, send a synthetic question, share the completed
  discussion, reply in the thread and continue in the terminal. Check the
  room ID, revision, remaining budget, single thread and absence of private
  notes. Publishing the existing history should consume no turns.
