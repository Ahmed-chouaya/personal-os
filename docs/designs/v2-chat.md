# Personal OS v2: chat, dynamic connections, creatives

* **Author:** Ahmed Chouaya
* **Date:** 2026-11-30
* **Status:** Approved for build by the author on 2026-11-30 ("review with goldfishes and then start building").
* **Builds on:** `mvp.md` and `v1.md`. Their rules still hold.
* **Review:** two fresh reviewers (design, zoom-out) reviewed the concept. Their resolutions are folded in below and listed at the end.

## Goal

The author types requests in a dashboard chat, for example:
* "research X and make a LinkedIn creative and post";
* "what should I focus on today";
* "compare my profile with these successful developers and plan how to close the gaps";
* "how do I do Y in this app".

The chat answers from the author's private context and the app manual. To do anything that leaves the assistant (web research, reading an account, scheduling a post, saving to memory, making an image), it proposes a step that the author approves with one click.

## Security model (the reason for every rule below)

The chat assistant sees private data: goals, memory and the latest brief, which includes email and calendar text written by outsiders. So:

1. **No tools, no network, no account access** for the assistant: `claude -p` with `--tools ""`, the same as the brief.
2. **Every step it proposes is an approval card.** Nothing runs on its own. The card shows exactly what leaves the PC. For research, that's the full query text that will go to a web job. One click per card, and there is no "approve all".
3. **Results come back into the thread as messages, but the assistant does not continue on its own.** The author replies to continue. This stops loops that would burn quota.
4. **Rendering:** chat output follows the private-context rules. Links show as plain text and there are no images, apart from the author's own rendered creatives, served by the daemon.
5. **Proposals:** they are read only from the assistant's own output, from one fenced ` ```proposals ` JSON block, with a strict schema for each type that rejects unknown fields. At most 3 per turn.

## 1. Chat

**Storage:** each thread is a row in the table `threads(id, title, created_at)`. Every message in a thread is a row in `jobs`, using a new column `thread_id`:
* **User turn:** a `chat` job (`source='user'`, priority 0, no tools, 3 turns). Its `prompt` is the user's text and its `output` is the assistant's reply.
* **Result of an approved step:**
  * research becomes a `task` job with `thread_id` set;
  * a read becomes a `read` row, written directly as succeeded and never queued;
  * a creative becomes a `creative` job.

**The chat prompt** is built at run start and contains:
* the instructions and the proposal format;
* `docs/manual.md`, compiled into the binary;
* the settings, generated from `db::SETTINGS` with current values, so it can't drift;
* the gate reason and connected toolkits;
* `goals.md` and `memory.md`, capped at 20k characters each;
* the latest brief;
* the read actions the author has allowed (slug and description);
* the last 12 messages of the thread, each capped at 3k characters, then the new message.

**Queueing:** chat jobs skip the background gate, because they are the author's own work. They still wait behind a running job, since there is one worker; the UI shows "waiting for job #N".

## 2. Proposals

**Table `proposals`:** `id`, `thread_id`, `job_id` (the chat turn that proposed it), `kind`, `payload` (JSON), `state` (`pending`, `accepted`, `dismissed` or `failed`), `result_job_id`, `error`, `created_at`.

| Kind | Payload | When the author accepts |
|---|---|---|
| `research` | `{query}` (≤ 2,000 characters, shown in full on the card) | A `task` job (web, Public profile only) with `prompt = query` and `thread_id` set |
| `read` | `{slug, args}` | Rust checks the slug is allowed (see §3), runs it, and stores the capped JSON result as a `read` message |
| `post` | `{platform, text, title?, subreddit?, creative_job_id?}` | Opens the existing Schedule form with these values; the normal `validate_action` approval applies |
| `memory` | `{text}` (≤ 500 characters) | Appended under `## From chat` in memory.md, with the date and thread number |
| `creative` | `{brief}` (≤ 2,000 characters) | A `creative` job (no tools, sees only the brief) that outputs one SVG; the daemon renders it to PNG |

## 3. Dynamic connections

* **Accounts:** the page lists **every** toolkit in `composio connections list`, not just the original six. A "Connect another app" field takes any toolkit slug (`^[a-z0-9_]{2,40}$`).
* **Actions:** "Refresh actions" runs `composio tools list <toolkit>` for each connected toolkit and stores the results in `tools(slug, toolkit, name, description, tags, perm, updated_at)`. `perm` is `blocked` by default.
* **Allowing an action:** the author can set an action to `allowed` only if Composio tags it `readOnlyHint`, and Rust refuses anything else. Allowed reads can be proposed by the chat, and each still runs only on a click.
* **Not in v2:** chat-initiated writes. The three post slugs remain the only writes.
* **Unchanged:** the hardcoded `READ` list that feeds scheduled jobs, and `connectors::post`.

## 4. Creatives

* **Generation:** the `creative` job returns one `<svg>…</svg>` (1200×1200 for LinkedIn).
* **Rendering:** the daemon extracts it and renders it with the `resvg` crate to `jobs/<id>/creative.png`. resvg is pure Rust: it runs no scripts and fetches nothing from the network.
* **Serving:** `GET /creatives/<id>.png` returns the image. This path sits outside `/api` because an `<img>` tag can't send the `X-POS` header. The Host check still applies.
* **Attaching:** a post can carry `creative_job_id`. The executor then passes `images: [<png path>]` to `LINKEDIN_CREATE_LINKED_IN_POST`, whose schema takes local file paths. For X and Reddit the image is not attached; the author downloads it.

## 5. Manual

`docs/manual.md` is a short guide to the pages and workflows, compiled in with `include_str!`. Settings and live state come from code, so they can't drift.

## 6. API additions

| Method | Path | Purpose |
|---|---|---|
| GET, POST | `/api/threads` | List threads, or create one: `{title?}` |
| GET | `/api/threads/{id}` | The thread's messages and proposals |
| POST | `/api/threads/{id}/messages` | Send a message: `{text}`, 1..10,000 characters |
| POST | `/api/proposals/{id}/accept` | Accept a proposal |
| POST | `/api/proposals/{id}/dismiss` | Dismiss a proposal |
| GET | `/api/tools?toolkit=` | List stored actions |
| POST | `/api/tools/refresh` | Re-read actions from Composio |
| PUT | `/api/tools/{slug}` | Set permission: `{perm: blocked\|allowed}` |
| GET | `/creatives/{id}.png` | The rendered creative |

## 7. Tests

* Parsing proposals: one block, unknown fields rejected, at most 3, size caps.
* Setting a tool's permission: `allowed` is refused without `readOnlyHint`.
* A read proposal for a slug that isn't allowed is refused.
* Extracting and rendering an SVG: a small SVG renders to a PNG with a non-zero size; an external `href` loads nothing.
* Memory append: capped, and goes under `## From chat`.
* The chat prompt contains the manual and current settings.

## Review resolution (2026-11-30)

**Accepted:**
* **Research and reads need a click:** auto-run research and reads were a way for data to leave the PC. All proposals are now one-click cards, and the card shows the exact outbound text.
* **Runaway cost:** results do not trigger an automatic follow-up turn.
* **No setting changes from chat:** cut. Memory append is capped at 500 characters and lands in its own section.
* **Creatives:** SVG through resvg, with no browser.
* **Chat reuses the job queue:** chat is a job kind with a `thread_id`, so it shares the queue, transcripts, events and recovery.
* **Strict proposal parsing:** one block, strict schema, at most 3 per turn, private render rules.
* **Brief in context:** the latest brief is in the chat context.

**Changed from the reviews:**
* **Dynamic connections are kept** (zoom-out suggested deferring them), because the author asked for them. They are limited to reads that Composio tags `readOnlyHint`, each run on a click.
* **Taint tracking is not built.** It isn't needed once nothing runs automatically.

**Open:**
* Whether LinkedIn image upload through Composio works with a local path. If it doesn't, the post fails clearly, and the author can still download the PNG.
