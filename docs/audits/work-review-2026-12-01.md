# Personal OS work review, 30 Nov to 1 Dec 2026

Sources: the live database (read-only), `goals.md`, `memory.md`, the event log, and the full chat thread. That's 28 jobs in about 25 hours.

## What the author wants

From the vision, the chat and the scores:

1. **Action, not reading.** The author said so in chat, three times:
   - #13: "I want you to take actions not give me articles to read."
   - #25: "why alot of talking give me the videos and posts."
   - #28: "where is the psots and videos."
2. **Personal-brand content that goes public after one approval.** That means human posts with a hook and substance, that always link the three things: Sponsrs, The Influencers Lab, and the author as a technical founder. Posts should come with images and short videos made with the Claude Code skills the author chose, plus local kokoro-tts narration.
3. **Growth for Sponsrs and for The Influencers Lab's client base.**
4. **A chief of staff that works on its own**, records everything, and stays idle when there's nothing valuable to do.

## What the author got

| Measure | Result |
|---|---|
| Jobs | 28: 20 the author started, 8 automatic |
| Posts published | **0**. No post was ever scheduled. |
| Post cards | 4. Two were dismissed, and the two Forge posts are still **pending** in Needs you. |
| Creatives | 1 SVG, rejected. 0 videos. |
| Research and task output | 9 jobs, about 64,000 characters of reading |
| Background work | **Paused for about 21 of the 25 hours** (see finding 1) |
| Daily brief | Ran once (30 Nov). Never on 1 Dec. |
| Scores given | 2, both "not useful", both with clear notes |
| Cost (API-equivalent, covered by the subscription) | $2.67, of which $1.10 is the six Opus chat turns on 1 Dec |
| Connected accounts | GitHub and Reddit. **LinkedIn and X are not connected.** No read action is allowed. |

## Findings, worst first

### 1. Autonomy stalled behind the inbox cap

The scheduler logged "paused: 5 results waiting for your score (cap 5)" from 30 Nov 15:31 to the end of the review period. Nothing ran on its own after that, including the 1 Dec brief.

The author doesn't score through the Inbox; they work in the chat. So a guard that was meant to stop unread piles turned the system off. Six results are waiting now.

### 2. The chat answers with research, not deliverables

In the main conversation (#13 to #28), the chat:
- proposed 7 research tasks;
- said "I can't install or run skills" in 5 replies;
- asked the author twice to change GitHub permissions.

It took 6 turns to produce the Forge posts. That conflicts with the author's direction "action first".

### 3. The chat only saw the start of each research result

`chat.rs:110` cuts every research result in the chat's history to 3,000 characters. Results were 4,700 to 13,800 characters, so the chat saw as little as 22% of a result.

The chat said itself, twice, that the research "cut off": once before the video section (#18) and once before the commit list (#28). That's why the Forge post hook was picked from the README, not from this week's work.

### 4. What the author wants made can't be made here

The chat has no tools by design. Creatives are SVG from a designer with no tools. The author's pipeline needs a job that can run commands: video-shotcraft, motion-design-skill, animate, three.js or GSAP, and kokoro-tts.

No spec covers that. So the system keeps recording the author's tool choices in memory (3 notes) without ever using them.

### 5. Publishing can't happen yet anyway

Even if the author approves the pending Forge posts, LinkedIn and X aren't connected through Composio. The daemon would refuse the post at run time.

### 6. Two departments ignore the author's corrections

- **Engineering review** scored "not useful": "I do not want you to review the code … review the project … what to talk about for my personal brand." It's still scheduled as a code review.
- **Post drafts** scored "not useful": "posts should feel human … hooks and stories … not generic." The drafts job now reads the positioning saved in memory on 30 Nov, but it hasn't run since, so that's unproven.
- **Career and Ideas** never ran, and the author asked how to stop Ideas (#7).

### 7. A misleading failure

Job #17 failed because the Claude login expired. The daemon recorded it as "agent error: success", because Claude Code returned `subtype: success` with `is_error: true`. The real message ("Failed to authenticate … run `claude auth login`") was in the output, but the error line hid it.

### 8. Smaller ones

- "Engineering review: forge" was tracked as an opportunity twice by accident, then both copies were dropped.
- Gmail, Calendar and Notion aren't connected, so the brief has no inbox or calendar to work from.
- The research that was produced is careful and honest about its sources, but it's long, which the author doesn't want.

## What works

- Proposals and approvals behave as designed. Nothing went public without a click, and dismissal reasons reach the chat.
- Memory captures decisions well: positioning, skill choices and licence rules.
- The Forge post in #28 finally matches the brief. It has a hook, a story, and the three-way link.

## Recommendations

None of these is built yet; each needs your go-ahead.

1. **Unblock autonomy now:**
   - Don't count results older than 48 h toward the cap (they stay readable).
   - Or let a chat reply count as reading.
   - Or raise the cap.
2. **Deliverable-first chat:**
   - Change the chat prompt to draft the post or plan first from what it already knows, using public pages via a research card only when a fact is missing.
   - Stop asking the author to change permissions for public repos.
3. **Give the chat whole research results:** raise the history cap for research to about 15,000 characters, or store a short summary next to each result.
4. **A creative studio job (new spec):** a sandboxed job with command tools inside its own folder, the skills the author installed, ffmpeg and kokoro-tts. It produces MP4 and PNG files for approval. This is the main gap between what the author wants and what the system can do.
5. **Connect LinkedIn and X** (Settings, Accounts), then approve the two pending Forge posts.
6. **Retarget departments:**
   - Engineering review becomes "what to post about this project".
   - Turn off Career and Ideas unless wanted.
7. **Fix the error label:** when Claude Code reports an error with `subtype: success`, record its message ("Claude login expired: run `claude auth login`").
