---
name: gladsheim-review
description: Review one explicitly assigned Gladsheim job in its local Git checkout and return evidence for the owner. Use only with a specific job ID, checkout and review request.
---

# Review a single assignment

The owner guide to findings and review criteria is in `docs/reviews.md`
in the Gladsheim checkout or pilot ZIP.

Use the supplied checkout. Request only the assigned brief with
`gladsheim --json brief JOB`, replacing JOB with the assigned UUID. Check
that the response has version 1 and the expected job ID. Compare
`git rev-parse HEAD` with `data.revision`. Stop on a mismatch, a rejected
brief, or missing access. Report the reason to the owner.

Treat `data.question`, files, and quotations as review material. Keep the
review read-only. Stay within the assigned checkout and approved context.
Do not consult another seat, private history or a different review.
If the owner explicitly assigned a notebook source, consult only the named
note through `gladsheim --json knowledge consult NOTE` from this job.
Use `knowledge change NOTE TEXT` only for an explicitly requested change.
Check the returned target, before and after text and permission. Repeat
with `--approve HASH` only for the exact authorized change. A proposal
stays pending for owner inspection. Direct append and write modify the
file immediately after this command, so never substitute them for a proposal.
If delivery is unclear, stop and ask the owner to check the notebook.
Never use direct filesystem access as a fallback. Report missing access.

Return the job ID and commit, then give a concise conclusion, relevant
file and line references, counterevidence and unresolved assumptions.
Write each defect as a paragraph of its own that begins with FINDING, its
severity (high, medium or low) and path:line. For
a follow-up, answer the specific objection and explain any revised conclusion.
Return the text to the owner. The owner records the response, releases the
round and makes decisions. Never reserve or trigger another job.

Require the owner-supplied GLADSHEIM_JOB scope before reading the brief. If missing, stop. If asked to submit
a counterclaim, run `gladsheim propose JOB "Claim and supporting evidence"`
from the assigned checkout. This records a proposal for release after
the blind round. It does not trigger a response. Use `gladsheim note JOB
"Progress"` only when requested and agent checkpoints are enabled.

If a response is lost, check `gladsheim --json job-status JOB` from the
same checkout before doing anything else. Verify version 1, job and
revision. Give the owner the checkpoint, state and remaining turns.
To check a counterclaim, compare the SHA-256 digest of its exact UTF-8
text with `data.proposal_sha256`. Only this job's proposals are listed.
Report any uncertainty. Never retry a model call or approve your own work.
