# Held-out eval

Written on 2026-12-10 by a separate agent that never read `engine/src` or the
dev corpus and never ran `rti`. CI reports these scores but does not gate on
them. Fixing a case here turns it into a dev case, so each fix must be a
general rule that also holds on the dev corpus, and a fresh held-out set
should be written after a round of fixes.

## First run (commit before any fix)

| Measure | Target | Held-out |
| --- | --- | --- |
| Meeting to project | 100%, 0 wrong | 77% (10 of 13), 1 wrong |
| Speaker to person | 90% | 65% (11 of 17) |
| Recall | 90% | 62% (37 of 60) |
| p95 latency | under 50 ms | 0.13 ms |

Misses by kind:
- **Facts later contradicted in a call** (sample 600 to 750, fieldwork date, report date): the status file's old value is returned. No rule yet prefers a newer spoken value.
- **Speakers by elimination** (Them when several client people attended, first name only, Them 1 and Them 2): left unlinked. Safe, but unlinked.
- **Who questions** about a role or alias ("Who is Will?", "Which Sam works at Pellucid?", procurement contact): answered with the project's client people instead of the person asked about. Wrong answers, not abstentions.
- **Passage questions** where the answer is in words ("nine") or in the line after the question: the question line is returned instead of the answer line.
- **Mandarin questions** about a fact stored in English ("品牌健康第三波样本量"), or "when did we last meet 陈梅": no match.
- **Links**: two calls without project words in the title or attendees stay unlinked; one call about two projects linked to the one discussed more (the set expects no link).
