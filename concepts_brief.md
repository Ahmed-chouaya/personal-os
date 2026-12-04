# Personal OS v1

* **Author:** Ahmed Chouaya
* **Date:** 2026-11-30

## Overview

Personal OS is a program that runs all the time on the author's Fedora PC and works as a personal Chief of Staff. The author runs a startup (Sponsrs) and an influencer marketing agency (The Influencers Lab), and is building a developer personal brand. The system takes tasks from the author at any time. When none are waiting, it does a fixed set of useful background jobs toward the author's written goals. When nothing is due, it does nothing.

The core is a Rust daemon with a job queue stored in SQLite. It runs AI work by calling Claude Code in headless mode (`claude -p`) on the author's Claude subscription. It pauses background work when the remaining weekly subscription usage drops below a level the author sets (default 30%).

The test for success: after several days away, the author comes back to a short summary and a few items worth approving, not a pile of unread output.

## Analysis

Seven fresh reviewers critiqued the concept. They found 4 blockers, 14 major issues and 6 minor ones. The main points:

**1. "Agents hold no write credentials" does not by itself stop prompt injection.** By default `claude -p` can run shell commands, fetch web pages and write files. A malicious email could make an agent send private data to an outside site with a plain web request. It could also call Composio write actions through Composio's general "execute" tool, call the daemon's local approval endpoint, or plant text in the goals files that every later job reads. The fix has to be in how Rust starts each agent:
- **Who fetches data:** the daemon fetches connector data itself and writes it into a job folder. Agents never see a Composio key or MCP server.
- **How each agent is started:** an explicit tool allowlist with no shell, `--strict-mcp-config`, a clean environment, never `bypassPermissions`, and an operating-system sandbox (systemd network and home restrictions, bubblewrap, or a separate Unix user).
- **Split jobs:** no job combines private data, untrusted content and network access. Web research jobs get web access but no private context. Jobs that read private data get no network.
- **Goals files:** agents only *propose* changes to the goals and context files; the author approves them.
- **Test:** a test feeds an injection example and checks that no write action happened.

**2. The usage gate depends on facts nobody has checked.** Claude Code's status line probably receives 5-hour and weekly usage percentages, but the status line only runs in interactive sessions, so headless runs may never see them. Headless JSON output does report tokens and cost for each run. The terms for always-on automated use of a consumer subscription are unclear. The design is built so these unknowns matter less:
- **Fail closed:** with no fresh usage reading, background work pauses and the author's own jobs still run.
- **Self-imposed budget:** a weekly budget built from each run's reported tokens, plus a daily cap on background runs.
- **Rate-limit errors:** back off until the reported reset time.
- **Settings screen:** says whether the number is measured or estimated.
- **API-key fallback:** the backend sits behind one command template, so switching to an API key is a config change.

**3. "Valuable work" had no definition, so the "stay idle" rule could not be tested.** The fix is that v1 has no open-ended planner. Background work is limited to fixed job templates (brief, research, drafts), each with a cadence and a budget, plus research topics the author lists by hand in `goals.md`. A job runs only when a template or topic is due, under budget, and tied to a named goal. Otherwise the system idles.

**4. Output piles up while the author is away.** Five days away would mean five briefs and a long approval queue. The fixes:
- one rolling "since you were last here" brief that replaces the previous one;
- approvals batched inside the brief;
- a cap on pending proposals (about 5), after which generation stops;
- an expiry date on every proposal;
- desktop notifications for new approvals and failures.

**5. Feedback needs a shape.** Each score is stored against a job template and a topic tag. Weak implicit signals count too: unread after N days, how much a draft was edited before approval. One rule, written in Rust and shown in settings, pauses a topic after K "not useful" scores in a row, with an unpause button. There is no hidden learning in v1.

**6. Running all the time on a laptop that sleeps needs exact rules.**
- **Startup:** a systemd user service starts at boot only with `loginctl enable-linger`, and needs the absolute path to `claude`.
- **Missed runs:** each schedule has a missed-run policy (merge into one run, or skip), so 5 missed briefs become one.
- **Waking up:** timeouts use a clock that pauses during sleep, and jobs that were running at sleep are marked interrupted on wake.

**7. Posting.** Platform APIs give no reliable way to schedule posts, and the PC may be asleep at publish time. Postiz, an open-source social scheduler with an API, already runs an always-on server that publishes at the set time. Only approved posts go to Postiz cloud, which is the only holder of social account credentials. Composio stays read-only (Gmail, Calendar) with read-only scopes. GitHub uses local `git` plus a read-only token. The Postiz handoff needs:
- approval tied to a hash of the exact content, reset by any edit;
- protection against double posting after a crash;
- cancel working until publish time.

**8. The local API and the research pages are attack paths.** The HTTP API needs a token stored in a private file that agents can't read, plus `Host`/`Origin` checks. Research written by agents should be Markdown rendered with raw HTML off (or HTML in a sandboxed frame with scripts disabled), so it can't call the approval API.

**9. Job queue.** One worker, because the subscription is a single rate-limited resource. User jobs are picked before background jobs, but a running job is never killed. Retries happen only on infrastructure failures, never on write actions. Each job records:
- its session ID, turn count and tokens;
- its transcript and output files;
- the goals-repo commit it used;
- a "why idle / why paused" field.

**Ideal end state (from the inventive review):** the system is idle unless a trigger fires: a schedule, a git push, a goal file change, or a standing research topic coming due. Each trigger names the goal it serves and draws from a budget weighted by past scores. The author's attention is spent only on short, batched, expiring approvals.

## Goals vs. Non-Goals

* **In-Scope Goals:**
  * Rust daemon as a systemd user service (with linger), durable SQLite queue with a defined state machine, single worker, full execution history.
  * Sandboxed `claude -p` runner: tool allowlist, no shell, clean environment, run budget, usage gate that fails closed.
  * Context repo: `goals.md` (goals and standing research topics), `feedback.md`. Agents propose changes; the author approves.
  * Workflow 1: rolling daily brief (goals, git activity, calendar and email signals) with approvals batched inside.
  * Workflow 2: research on standing topics (including developer-profile research using GitHub and public web pages), rendered safely, scored with one tap plus reasons, auto-pause rule.
  * Workflow 3 (second cut, "v1b"): social post drafts, approval tied to exact content, handoff to Postiz cloud for the author's personal LinkedIn, X and Reddit accounts.
  * Authenticated local HTTP + WebSocket API; dashboard with jobs, approval queue, research reader, settings.
* **Out-of-Scope Non-Goals:**
  * Open-ended proactive planner and "new ideas" generation (separate spec later).
  * Other departments (Engineering, Personal Brand, Business & Growth, Career, Innovation) beyond these three workflows.
  * Business accounts for Sponsrs and The Influencers Lab.
  * Notion integration.
  * Scraping LinkedIn or X (classified as restricted).
  * Instagram.
  * Any financial, security or destructive action (restricted, never executed).

## Alternatives Weighed

* **Custom cloud scheduler for posts:** rejected by author in favour of Postiz, which already does this.
* **Waking the PC on a timer for posting:** rejected by author; needs root and fails when the lid is shut or the battery is dead.
* **Posting late when the PC wakes:** rejected by author; unacceptable for posts tied to a set time.
* **Native platform scheduling via API:** rejected; platform APIs offer no reliable scheduling for third-party apps.
* **Local copy of Notion data in SQLite:** rejected by author; two copies drift. Notion then dropped from v1 entirely.
* **Building a custom LLM agent in the daemon:** rejected; Claude Code headless already provides tools and research.
* **Composio and Postiz both holding social credentials:** rejected by reviewers; Postiz alone holds them, Composio is read-only.
* **Free-form planner deciding what is valuable:** rejected for v1; not testable and generates busywork.
* **Concurrency limits and multi-worker locks:** rejected; one subscription means one worker.
* **Approval inside Postiz instead of the dashboard:** rejected by author. It would split approvals into two queues, could not be tied to a content hash in Rust, and depends on an unverified Postiz guarantee.
* **Tauri from day one:** deferred by author. The daemon serves the React app in v1a and Tauri wraps it later; this skips a second build toolchain and loses no work.

## Key Decisions & Staging for Next Steps

**Decided:**
- Posting goes through Postiz.
- 30% weekly threshold, adjustable.
- Personal accounts only.
- Research is delivered as pages the author scores.
- Composio for connectors.
- Notion dropped from v1.
- v1 scope is brief + research + posting.

**Decided after review (author accepted the recommendations):**
1. Three specs, not seven:
   - **Spec A, Core:** daemon, queue, sandboxed `claude -p` runner, permissions and approvals, usage gate, local API.
   - **Spec B, v1a workflows:** brief, research, scoring, plus their screens.
   - **Spec C, v1b posting:** drafts, approval, Postiz handoff.
2. Ship in two cuts: v1a (no outside writes, no Postiz), then v1b (posting).
3. No open-ended planner in v1. Background work comes from fixed templates and hand-listed topics only.
4. Dashboard is a React web page served by the daemon in v1a. Wrap it in Tauri later (likely around v1b). The frontend uses only HTTP + WebSocket, with no Tauri-specific calls.
5. Posts are approved in the dashboard, not in Postiz. Approval is tied to a hash of the exact content.

**Spikes to run before `/egm:egm-draft`:**
1. Can headless Claude Code read the remaining weekly usage? What do the current consumer terms say about automated subscription use?
2. Can Composio be scoped to read-only per connector, with its key kept fully away from agents?
3. Postiz API: protection against double posts, cancelling a scheduled post, delivery status, whether drafts need a human to publish, cloud pricing.
4. Platforms: Reddit API app approval, X posting quota and cost.

## Spike Results

### Spike 1: usage visibility and terms (2026-11-30, Claude Code 2.1.332)

**Usage is readable from headless runs (confirmed by test).** `claude -p --output-format stream-json --verbose` emitted a `rate_limit_event` carrying `unifiedWindows.five_hour.utilization` and `unifiedWindows.seven_day.utilization`, each with a `resetsAt` time. These are account-wide numbers, so they include the author's manual Claude use.
- **At test time:** the weekly window was already at 85% used (15% left), below the 30% threshold. The usage gate would have paused all background work at that moment.
- **Still unknown:** whether this event appears on every run or only once a warning threshold is passed. In the test the 75% warning level had been passed. If it only appears after a warning, the gate needs the fail-closed rule plus the self-imposed budget.

**Running agents without the author's own setup:** `--bare` skips hooks, plugins, auto-memory and CLAUDE.md discovery, but it does not support subscription (OAuth) login, so it can't be used here. Without isolation, a headless run loaded the author's plugins, skills and 6 hooks. The isolation therefore has to come from:
- `--setting-sources` limited or empty;
- `--strict-mcp-config`;
- an explicit `--tools` list;
- `--no-session-persistence`;
- possibly a separate `CLAUDE_CONFIG_DIR`, logged in once with the subscription.

Spec A must verify this.

**Terms (web sources, not a primary Anthropic page):**
- **Consumer Terms:** they ban automated access unless you use an API key "or where we otherwise explicitly permit it". Claude Code itself is commonly treated as permitted on Pro and Max.
- **Billing:** in May 2026 Anthropic announced it would move `claude -p` and Agent SDK usage out of subscription limits into a separate monthly credit. It paused that change on 2026-06-15, the day it was due, and said it would give notice before any future change. As of the most recent sources, `claude -p` draws from normal subscription limits.
- **Risk:** this can be reversed. Keeping the backend behind one command template, so an API key is a config switch, is required, not optional.

Sources:
- [Consumer Terms](https://anthropic.com/legal/terms)
- [The New Stack: Anthropic pauses Agent SDK subscription change](https://thenewstack.io/anthropic-pauses-claude-agent-sdk-subscription-change/)
- [env.dev: Agent SDK and claude -p credit pool](https://env.dev/updates/anthropic-agent-sdk-credits)

### Spike 2: Composio (web docs, checked 2026-11-30)

- **Read-only scopes:** you can set read-only OAuth scopes on each auth config (for example `gmail.readonly`).
- **No tool allowlist:** Composio has no per-key allowlist. Scoped API keys gate endpoints, not tools, and `POST /tools/execute/{slug}` can run any tool in the project. The only write barrier Composio enforces is the OAuth scopes.
- **Design consequence:**
  - Use a dedicated Composio project for Personal OS that holds only read-only-scoped connections.
  - Rust keeps its own allowlist of the tool slugs it may call.
  - The Composio key never reaches agents.
  - Call Composio over plain HTTP with `reqwest`; there is no official Rust SDK.
- [Controlling scopes](https://docs.composio.dev/docs/authentication/controlling-scopes.md), [Action permissions](https://docs.composio.dev/docs/governance/action-permissions.md)

### Spike 3: Postiz (web docs, checked 2026-11-30)

- **Create:** `POST /public/v1/posts` with `type` (`draft`, `schedule` or `now`) and a UTC `date`. The rate limit is 100 requests per hour on cloud.
- **No duplicate protection:** there is no idempotency key or client reference. The daemon must store the returned Postiz post ID durably before marking the job done. Before any retry, it checks `GET /posts` for that date range.
- **Cancel:** `DELETE /posts/{id}`.
- **Status:** polled with `GET /posts?startDate&endDate`, which returns `state` (`QUEUE`, `PUBLISHED`, `ERROR`, `DRAFT`), the platform's error message and the published URL. Webhooks exist but their payload is undocumented.
- **Cloud vs self-host:** cloud starts at $29/month (5 channels, API included) and likely uses Postiz's own pre-approved platform apps. Self-hosting needs your own developer app on each platform.
- [Create post](https://docs.postiz.com/public-api/posts/create.md), [OpenAPI](https://docs.postiz.com/public-api/openapi.json), [Pricing](https://postiz.com/pricing)

### Spike 4: platforms (web docs and press, checked 2026-11-30)

- **LinkedIn:** posting to a personal profile (`w_member_social`) is self-serve.
- **X:**
  - Pay-per-use: about $0.015 per post, or $0.20 if the post contains a link.
  - About $1 to $12 a month at 60 posts.
  - X reads cost $0.005 each, so X is not a research source.
- **Reddit:** effectively closed to new API apps.
  - Manual approval since November 2025.
  - New public API requests stopped on 2026-10-31.
  - Public Data API access ends March 2027 (press reports; Reddit's own page could not be fetched).
  - Even Postiz cloud's Reddit support is at risk.
- [X pricing](https://docs.x.com/x-api/getting-started/pricing.md), [LinkedIn access](https://learn.microsoft.com/en-us/linkedin/shared/authentication/getting-access), [TechRepublic on Reddit](https://www.techrepublic.com/article/news-reddit-rss-public-api-shutdown/)
