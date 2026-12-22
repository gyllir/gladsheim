# Does a shared review save work?

Use this protocol with a willing operator and an independent reader.
Keep personal prompts, credentials and transcripts out of the results.
The preparation script uses only Git. Running live reviewers separately
requires account permission and consumes model quota.

**Contents**

- [Prepare](#prepare)
- [Compare](#compare)
- [Independent reading](#independent-reading)
- [Local architecture discussion](#local-architecture-discussion)
- [Two claims, two revisions](#two-claims-two-revisions)
- [Repeat use and interruption](#repeat-use-and-interruption)

## Prepare

Run `python3 scripts/reader-trial.py /path/to/private-parent`. The script
creates a fresh directory with a source repository named `quota` and two
direct-review clones named `a` and `b`. All three must point at
`8b874e222cf3bc53cd1c8d13ecb3d35f2af2ed4b`. Keep the created directory
until all three runs are finished. Choose two profiles available to the operator.
For a single-model trial, choose the same profile twice in separate sessions.

Use the generated `question.txt` and `follow-up.txt` verbatim in all three runs.
Give the independent reader a fresh copy of `reader.md` with each record.
These files sit beside the three repositories. Keep the operator instructions
and the other records private until the reader has finished.

## Compare

Alternate the run order across participants. Use fresh sessions, identical
profiles and the same scope in all three runs. Permit only reading quota.py.
Time from the first command after sign-in until the first request starts,
then until the record is ready. Track tool refusals and retries separately.

> The policy requires a positive remaining balance. Does quota.py enforce it?
> Cite the line, give a counterexample and propose a fix. Read only quota.py.

1. For the direct run, open independent terminals in a and b. Send the
   question to both. Keep replies separate until both are available.
2. For the Gladsheim run, follow [the native workflow](../reviews.md#start-two-local-reviewers)
   using quota as the repository. Use a budget of three. Reveal only after
   both answers arrive.
3. In the delegated run, use the operator's usual approved coordinator to
   delegate the two reviews to fresh independent sessions. Record any
   extra coordinator starts. If either account cannot be delegated, leave
   the run unavailable and record why.
4. In each run send one follow-up to B alone. Ask which adjacent inputs
   distinguish the proposed fix from an off-by-one error. Give B the same
   revealed history on each path. In Gladsheim press **b** in the room or use
   `gladsheim challenge "$REVIEW" b "$(cat follow-up.txt)" --shared-context`
   from the trial directory. A plain CLI challenge stays out of the reader copy.
5. Record the human decision, evidence and any remaining disagreement.
   Preserve both first answers and B's follow-up. For Gladsheim use
   `decide` and `reading-copy`. Inspect the file for sensitive content before
   giving it to the reader. For the other runs use the operator's usual format.

## Independent reading

Give the reader only one finished record at a time. Ask for the original
question, commit, decision, supporting file and line, and outstanding
objection or absence of dissent. Ask which statement came from which
reviewer and which decision came from the human. Score against the
operator's original record. Mark missing evidence as missing.

| Measure | Direct | Delegated | Gladsheim |
|---|---|---|---|
| Seconds to first start | | | |
| Seconds to finished record | | | |
| Manual transfers between tools | | | |
| Submitted turns including retries | | | |
| Tool refusals or manual recoveries | | | |
| Unattributed statements | | | |
| Misattributed claims | | | |
| Missing reader answers | | | |

Count each transfer of a question, answer, identifier or evidence between
tools once. Record incomplete runs too. Aim for a first start within five
minutes. Revisit the workflow if neither transfers nor attribution improve.
A scripted rehearsal cannot supply the human observations in this table.

## Local architecture discussion

For a separate usability exercise, open `gladsheim room --enable-native`
in a fresh private home. Press **t** and paste the question and context into the same message. Use these synthetic inputs or write
your own. No source repository is needed.

- **Question** — Should the first local client poll for changes or subscribe to events? Recommend one approach, one risk and one measurement that could change your mind.
- **Context** — Two terminals share one local review engine. Each reviewer finishes one answer every 20 seconds. Users expect updates within two seconds. Reconnecting must preserve the order of the discussion.


Use **Tab** to check the profiles and set the budget to four turns. Press
**Enter** on Unix or **F2** on Windows in the message field to send.
With `GLADSHEIM_UNFRAMED_INPUT=1` use **F2** on Unix too. Reveal both answers with **r**.
Use **a** or **b** to ask a reviewer to reconsider
an assumption and check whether the original reply and the correction
remain distinguishable. Make your own decision. Press **4** for a reader
copy. Check the contents and give only that file to the reader.

Record where the operator needed help, including any switch to the shell.
Check if the reader can identify who made the decision, which alternative
was rejected, why, and what would justify reopening it. Keep this exercise
separate from the paired timing comparison.

## Two claims, two revisions

Use an already public repository and two fixed revisions. Give each
participant the same two questions in each trial. Compare direct delegation,
Council Live and Gladsheim with the same model profiles where possible.
Record unavailable operations and any manual workarounds. Alternate the order
and ask a reader who did not take part to inspect the exported results.

1. Does the classification test recognize the additional spelling?
2. Does the configured outage behavior hold in the same case?
3. Recheck only the second claim on the later revision. Withhold the first
   verdict until the new reviewers finish. Record a human judgment.
4. Ask the reader to recover the claim, both revisions, the earlier evidence
   and the current judgment. Record anything they need to ask the operator.

| Measure | Direct delegation | Council Live | Gladsheim |
| --- | --- | --- | --- |
| Repeated prompts or settings | | | |
| Manually transferred passages | | | |
| Model calls and elapsed time | | | |
| Claims the reader could not reconstruct | | | |
| Missing evidence or exposed earlier verdict | | | |

Do not count automated replay as a reader trial. Leave unmeasured cells blank.

## Repeat use and interruption

`python3 tests/pilot.py Pilot.test_group_to_record` runs the following
sequence in a temporary home using two scripted clients.

1. Save a pair, start another topic with **z**, choose the group, type only
   the new question and press Enter. No model or effort fields are retyped.
2. Ask both with **m**, use **F6** to omit the oldest reply and send once.
3. Choose a response with **c**, use the suggested check and defer **P1**
   with **j**. Record a reason and the remaining uncertainty.
4. Leave, restart the engine, use **y** to export the open point. Check
   that the draft contains the question, claim, response, reason and
   objection. It must leave the human decision open.

This second conversation uses five reviewer turns. The operator copies
zero answers, job IDs or prior decisions. With two independent terminals,
the second reviewer needs the first reply for each ordered round and one
reviewer needs the other's claim for the check. That is at least three
transfers if done by hand. This is a count of the required steps under
these assumptions. Human timings and the quality of attribution still
need the independent trial above.
