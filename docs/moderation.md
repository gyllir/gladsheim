# Forseti and guides

Ask Forseti for a plan, a summary or the next question. A guide follows
prepared questions without a model. You decide what to send.

**Contents**

- [Ask Forseti who should join](#ask-forseti-who-should-join)
- [Ask Forseti for a summary](#ask-forseti-for-a-summary)
- [Ask for one independent turn](#ask-for-one-independent-turn)
- [Decide step by step](#decide-step-by-step)
- [Optional guide branches](#optional-guide-branches)
- [Approve a short series](#approve-a-short-series)
  - [When a guide needs your decision](#when-a-guide-needs-your-decision)

## Ask Forseti who should join

In a new draft with native clients enabled, type your thought and press
**F5**. A goal is optional. For example, when comparing queues you might
care most about recovering messages after a restart. Tab lets you change
the moderator profile independently. Sending requests **one additional
model turn** in its own local thread. The request contains your thought,
the goal, the seat count and built-in role names. Gladsheim leaves out
attached documents, project files and history. Esc before sending costs
nothing. Esc while waiting returns to your draft and leaves the request
running.

Forseti replies with a plan, or first with one clarifying question:

```text
Order · together     Independent first voices.
A · Operations       Tests recovery.
B · Skeptic          Doubts the claim.
Guiding question     Which queue survives a restart?
```

Enter applies the order and roles and puts your thought with the guiding
question into the draft. Esc keeps the draft as it was and **F4** replaces
individual roles, including with your own. Reviewers and attachments stay
in place. A clarifying question takes only your answer. The second request
carries the thought for you and returns the plan. A reply that fits neither
form is shown as written and changes nothing. The advice thread remains
available in search. Its model does not replace your usual reviewer
defaults. Only sending the main draft starts the discussion. Skip F5 to
work without a moderator.

The same steps from the shell. Each line is one explicit call:

```sh
# 1. Ask for a plan. One model turn in its own thread. Note its id from the output.
gladsheim --send-id plan-1 --profile claude:sonnet:high --advice-goal "minimize data loss" \
  chat --budget 1 "Compare two queues"

# 2. Read the reply: a plan, one clarifying question, or "not usable".
gladsheim forseti THREAD

# 3. Only after a clarifying question: answer it once, then read the new thread.
gladsheim --send-id plan-2 --profile claude:sonnet:high --advice-goal "minimize data loss" \
  --clarified "Homelab or work?" "Homelab" chat --budget 1 "Compare two queues"

# 4. Start the conversation yourself with the plan's order, roles and message.
gladsheim --send-id start-1 --profile claude:sonnet:high --profile codex:YOUR_MODEL:high \
  --role Operations --role Skeptic chat --order together "Compare two queues

Which queue survives a restart?"

# 5. Later: one moderation turn by seat B after the latest reply, then its summary.
gladsheim --send-id sum-1 --profile codex:YOUR_MODEL:high --forseti \
  challenge ROOM b --shared-context --after JOB "focus on failover"
gladsheim forseti ROOM
```

`--advice-seats 5` plans for five participants. Step 2 prints the plan
with its `order`, `seats` and first `message`, ready for step 4. In step 5
the text after `JOB` is an optional focus, and `gladsheim forseti ROOM --job JOB`
reads an earlier summary.

In the private Mattermost channel, send `!glad advice B Compare two queues`.
Profile B plans in a separate thread and `!glad adopt` starts that plan.
Your ongoing discussion stays current. In an open thread, `!glad forseti B`
asks B for a summary with agreement, disagreement and missing evidence.
Both requests are optional. Each costs one reply.
[See how the two commands differ](mattermost/use.md#ask-forseti).

## Ask Forseti for a summary

Press **!** to ask an existing participant to moderate one turn as Forseti.
Choose the speaker and optionally type a focus. The brief itself is fixed
and comes from the engine, so no edit can drop its protections. A seat
held by a running session keeps its private context. While a moderation or
decision step is pending, a running session cannot take that seat. With native clients
enabled choose **Independent moderator** to keep every seat as it is. The shared reply costs one turn.
The moderator states where the discussion stands, who visibly agrees, who
contradicts whom and which evidence is missing. It ends with one next
question or a tentative decision with its uncertainties. The moderator
starts fresh from what the room published, even where its seat continues
an earlier session. Its reply gives nobody a turn, even where it
addresses a participant with `@Name?`. **;** lists these parts. Pick the
question and press **m** to edit it as your next message. Nothing is sent
or decided for you. A reply in another form stays readable and offers no
draft. Only the owner
can accept a decision. **h** offers a guided discussion without an extra model.

## Ask for one independent turn

Keep your Claude and Codex sessions in their seats. With native clients
enabled, you can bring in a moderator or check a claim even when every seat
is taken. A new client answers once in the same conversation. It gets no
seat or vote. Your original sessions can keep talking afterwards.

| In an open thread | Terminal room | Private Mattermost thread |
|---|---|---|
| Summarize the published discussion | **!** → **Independent moderator** | `!glad forseti fresh A` |
| Ask the next decision question | **!** → **Decide step by step** → **Independent moderator**. The room skips the last choice when all seats are taken. | `!glad step start fresh B` |
| Answer that question | **!** → **Answer the open decision step**, then a number or a few words | `!glad step 2` |
| Check an excerpt | **c**, Left/Right for the answer, **[** and **]** for the paragraph, **i** for a fresh reviewer | `!glad quote A 2.1` shows paragraph 1 of answer 2, then `!glad fresh Is this accurate?` |
| Include the original code | **Shift+I** in the excerpt picker | `!glad original A` before `!glad fresh Is this accurate?` |

In the terminal, **Ctrl+P** finds **Forseti** and **Cross-check**. **Tab**
edits the proposed model. In the channel A or B chooses a profile from this
thread. A fresh check receives the question and selected text. In a Git
review you can also send the pinned commit. The client's earlier session,
other answers and private notes stay out of the check. The reply is visible
in the room. To ask an existing participant instead, use **Enter** in the
excerpt picker or `!glad ask` in the thread. A participant in a running
session can remember its own history.

Cancel a draft with **Esc** or discard a channel selection with
`!glad cancel`. Both are free. If delivery is uncertain, check the thread
before retrying. **k** or `!glad unrequest` withdraws a pending one-off
request. A client that has already started can keep running and the turn
stays spent. Resume a paused room explicitly.

In a Git room, Forseti checks facts in the checkout before asking you
and cites the file and line. A fresh moderator only gets this access if
you enter `yes` in the form or add `--checkout` before `moderation`, `step`
or `answer` in `gladsheim voice`. The preview names the commit. This gives
read-only access to that snapshot and its Git history for one turn.

For scripts, preview the exact input first. Use a unique send ID and the
returned guard for the same request. Name the client when sending, even if the
preview took it from `--template`. Repeating that delivery starts nothing.

```sh
gladsheim voice ROOM --client PROFILE moderation "Focus on recovery"
gladsheim --send-id summary-1 voice ROOM --client PROFILE --guard HASH moderation "Focus on recovery"
```

Use `step "What comes first?"`, `answer 2` or
`check JOB --paragraph 1 "Can we reproduce this?"` in place of
`moderation "Focus on recovery"`. PROFILE is `provider:model:effort`.
For an independent check, `--template a` before `check` also copies A's
assigned role. A changed request or intervening turn requires a new preview.

## Decide step by step

After a few replies you can ask Forseti for only the next question you can
decide now. This is optional. The opening plan and the one-turn summary work
as before.

* **Terminal room:** press **!**. Below the seats, choose **Decide step by
  step**, then the moderator. Type your question or leave it empty to use the
  room's question. Ctrl+P, then Forseti, opens the same list.
* **Mattermost thread:** `!glad step start B` or
  `!glad step start B Which queue do we pick?`.
* **Command line:**
  `gladsheim --send-id s1 --profile PROFILE --step begin challenge ROOM b --shared-context --after JOB "Your question"`,
  then `gladsheim forseti ROOM` to read the step.

Each step shows one of three things:

* a decision: the question, what decides it, two to four numbered options, a
  recommendation and what it rests on. "No evidence cited apart from the
  moderator" means the recommendation is Forseti's own judgment.
* a missing fact that blocks every decision.
* a return to you, when nothing more can be decided or the same question came
  up again.

Answer with a number, an option's name, `ok` for the recommendation, or a
short text of your own. A number must match an option. An invalid number, also
one with a sign such as `-1`, leaves the question open and spends no turn. For a missing fact, give it or
answer `unknown`. The replies `don't know`, `keine Ahnung`, `weiss nicht` and
`weiß nicht` also leave the fact open. If the next step asks for another
fact, the dialogue returns to you. After a decision it can ask for one again. Your
answer is carried into the next step and changes what is asked. Earlier
answers are not asked again. A participant cannot add an answer to your
decision steps by quoting a request. Each step checks citations against
the point verdicts and source labels recorded when you asked. A confirmed
finding counts as an open objection until it is fixed. The request quotes the
start of published findings, unresolved ones first, up to 16 KiB in total.
The shared history shows earlier steps without these quotes. Questions and
findings from before the history you selected with **F6** stay out.
The short answer `ok` takes the recommendation even if an option is named OK.
`stop` always ends the step. In the terminal and CLI, `cancel`, `abbrechen`
and `abbruch` end it only if no option has that name.

In a Mattermost conversation thread, a paragraph selected with `!glad quote`
takes priority. Next comes an open Forseti step. Reply with an option number
or `ok` for the recommendation. The replies `yes`, `ja`, `no` and `nein` select
an option with that name. If no name matches, `yes` and `ja` accept the recommendation.
An invalid number shows the available numbers and starts nothing.
`stop` ends the step. Other messages follow the usual conversation rules.
Without an open step, even `2` is an ordinary message.

| Where | Answer | Stop |
| --- | --- | --- |
| Terminal room | **!**, then **Answer the open decision step** | type `stop` to close the step. Esc leaves it open. |
| Mattermost thread | `!glad step 2`, `!glad step ok`, `!glad step your text` | `!glad step stop` |
| Command line | `--step answer` in place of `--step begin`, with the answer as text | `gladsheim forseti ROOM --answer stop`, or `--step answer` with `stop` |

Limits and errors:

* Each step is one reply from the moderator's seat and counts against the
  conversation's remaining turns. Stopping closes the step in both the terminal and the thread.
  It sends nothing and costs nothing. With no turns or time left, or while a
  session holds the moderator's seat, the terminal only offers to stop the step.
  When no turn is left, your last answer comes back with what is settled.
* Nothing is decided for you. Record the decision yourself with **d** or
  `!glad decide Decision | Evidence`.
* A reply Forseti did not write in the expected form, such as a missing fact
  mixed with a recommendation, is shown as written,
  marked "Not usable". Answer `again` to ask once more, or stop.
* A wrong entry sends nothing: no step open, an unknown seat or an answer
  that does not fit only gets a hint.
* In Mattermost `!glad stop` still stops the whole thread. To end only the
  steps, use `!glad step stop`.
* Keep running sessions in place with **Independent moderator** or
  `!glad step start fresh B`. Each decision step receives the shared
  discussion and the source snapshots selected for the room. A one-off
  summary receives the published discussion alone by default. Add
  `--checkout` for read-only access to the pinned Git commit and history.
* A new question after `start` begins again. Without one, the steps continue
  from your earlier answers.
* The same question in different words is not recognized as a repetition.
* Starting from a bare question without a conversation is not offered on
  these surfaces yet. Open a chat first.

## Optional guide branches

A guide normally asks questions in order. With `routes` in a template, each
question has one required `next` destination and an optional `if_deferred`
destination. Question numbers start at 1. Zero ends the guide. The example
in [config.toml](../examples/config.toml) suggests a second question only if
a point was deferred when you chose the first. **h** offers one editable
question at a time. Follow-ups still require your send. Missing destinations,
loops and unreachable questions are rejected when loading the configuration.

## Approve a short series

In an open room preview a sequence with one native profile per seat.

    gladsheim rounds ID --participant claude:default:medium --participant codex:MODEL:medium \
      --ask "What could fail?" --ask "Which test would settle that?"

Review the room, input sources, recipients, questions and maximum turns.
Repeat the command with the returned --approve HASH to run the sequence once.
The client waits between rounds. Leave it open. Pause the room to prevent
new starts. An incomplete delivery, another incoming turn, a change of
participants or another VM setting stops the plan. So does a round that
waits 15 minutes for a running session.
At most ten questions can be authorized. During an approved series,
questions from participants stay in their answers and get no extra turns.
The owner still makes the decision.

Use --template "Architecture" in place of --ask to follow a guide while
retaining current roles. The preview resolves the path from the current
deferred points. A change to that condition stops further steps. See
examples/config.toml for a branching guide. Loops are rejected.

### When a guide needs your decision

Append [the evidence guide](../examples/verification.toml) to your home
configuration. In an open room press **h** and select **Verify a claim**.
If a point is deferred and the shared sources lack `report.md`, the two
rules have equal priority. Select the follow-up about a retest or the one
about the missing report. Check the current question and next step before
pressing Enter. Esc leaves the guide and budget unchanged.

In the CLI use `rounds ID --template "Verify a claim"` with one
`--participant` per speaker. A tie returns options without an approval
token. Add `--choose 1=3` to preview the path from question 1 to 3.
Only approve the resulting plan. Changing a rule, verdict or source
invalidates the original approval. An interrupted series needs another
preview. Questions already asked in the same discussion are skipped
by exact text after trimming. The check cannot recognize paraphrases.

Each question has a required fallback `next` if routes are specified.
Zero ends the guide and leaves the decision to you. Higher numeric
priorities win. Conditions use recorded `open` or `deferred` points,
a `missing_source` label or a `missing_answer`. The older `if_deferred`
has priority zero. A missing reply is unverified. Automatic series stop
on incomplete delivery. Replies missing before the series do not stop it.
The preview of a guide names other obstacles as `blocked`.
Use **h** for a human-led follow-up. Duplicate
claims cannot resolve a point or replenish turns. The guide checks labels
only. A file name alone does not establish evidence quality.

Use the semicolon key to inspect highlights from published replies. Gladsheim
recognizes lines ending in a question mark, QUESTION, OBJECTION and PROPOSAL
labels followed by a colon (also FRAGE, EINWAND and VORSCHLAG), and repeated
lines of at least 24 characters. These are reading aids. A repeated statement
does not establish agreement.
Selecting a question opens an editable draft if a round is available. Ctrl-D discards it. Use the displayed key to send.
