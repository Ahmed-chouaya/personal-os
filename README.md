<p align="center">
  <img src="assets/banner.png" alt="personal-os: a daemon that works toward your goals, on your own machine" width="100%">
</p>

# personal-os

A background daemon that works toward the goals in your `goals.md` and shows everything in a local dashboard. Rust daemon, React dashboard, your Claude subscription or an OpenCode model, and it listens on `127.0.0.1` only.

[![CI](https://github.com/Ahmed-chouaya/personal-os/actions/workflows/ci.yml/badge.svg)](https://github.com/Ahmed-chouaya/personal-os/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/Ahmed-chouaya/personal-os?label=release)](https://github.com/Ahmed-chouaya/personal-os/releases)
[![license](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](LICENSE)
![tests](https://img.shields.io/badge/tests-58%20passing-brightgreen)

<p align="center">
  <img src="assets/dashboard.png" alt="the personal-os overview: departments, their cadence, connectors, and what needs you" width="100%">
</p>

<p align="center"><i>The overview: every department, its cadence, what needs you, and one task queued from the CLI. No external account is connected in this screenshot.</i></p>

**In three lines:**

- **A department per area of your life**, each with a written job and a cadence you can change: daily brief, weekly review, repo review, drafts, skills, ideas, research.
- **It acts only through cards you accept.** Reading an account, saving to memory, making an image, posting: each needs your click, and every action starts blocked.
- **Everything stays on your machine.** The dashboard takes requests only from this host with a custom header, and no job gets a shell, file writes or MCP.

## Install

```sh
git clone https://github.com/Ahmed-chouaya/personal-os.git && cd personal-os && scripts/install.sh
```

It builds the daemon and the dashboard, installs a `systemd --user` service and starts it at boot. Then open **http://127.0.0.1:7878**.

<p align="center">
  <img src="assets/demo.gif" alt="building the daemon and dashboard, starting posd, and queueing a task from the CLI" width="880">
</p>

<p align="center"><i>Build, start, and queue a task from the CLI. Real output from this machine.</i></p>

## What it does

| Department | Job | Default cadence |
|---|---|---|
| Executive | Daily brief: commits, calendar, email, focus, what's waiting | Daily after 08:00 |
| Executive | Weekly review: done, not working, goals check, next week | Every 7 days |
| Engineering | Review of your most active repo (read-only, no network) | Every 7 days |
| Personal Brand | 3 post drafts (LinkedIn, X or Reddit) | Every 3 days, when you've committed |
| Personal Brand | GitHub profile review | Every 14 days, when GitHub is linked |
| Career | Skills, gaps, next steps | Every 14 days |
| Innovation | 3 ideas checked against the web, each with a small test | Every 7 days |
| Business & Growth | One report per topic under `## Research topics` | Weekly |
| You | Tasks from the Jobs page or `posd add "…" [--urgent]` | When you add them |

Change any cadence in Settings; 0 turns a job off.

**Chat:** ask for anything on the Chat page. The assistant knows your goals, memory, the latest brief and how the app works (`docs/manual.md`). It acts only through cards you accept:
- research on the web;
- reading an account action you allowed;
- a post;
- saving to memory;
- a creative image.

Results come back into the thread, and you reply to continue.

**Accounts:** Settings → Accounts → Connect, for any app Composio supports, through your Composio CLI login. Press **Refresh actions**, then allow the read-only actions the chat may use. Every action starts blocked.

**Creatives:** an SVG design rendered to PNG on your PC. Download it, or attach it to a LinkedIn post.

**Posts:** on any draft, press Schedule…. Pick the platform, edit the text and pick a time, then press Approve & schedule. The Posts page shows each post's state.
- A post that fails is never retried automatically.
- If the PC is asleep at the post time, the post goes out on wake, up to `post_late_hours` late (default 6). After that it is marked missed.

**Opportunities:** "Track as opportunity" on any result. Open opportunities feed the weekly review.

**Memory:** `memory.md`, edited on the Goals & memory page. It holds facts, decisions, business notes and accomplishments.

Score every result (Useful / Not useful, plus an optional reason and note). Scores go into later prompts. A research topic pauses after 3 "not useful" scores in a row.

## Run

```sh
scripts/install.sh               # build, install systemd user service, start at boot
systemctl --user status posd     # status
journalctl --user -u posd -f     # logs
systemctl --user stop posd       # stop
systemctl --user disable --now posd  # uninstall the service
```

Data lives in `~/.local/share/personal-os/`:
- `posd.db`, the jobs, scores, events and settings;
- `goals.md`;
- `jobs/<id>/transcript.jsonl`, each run's full transcript.

Environment overrides:

| Variable | Default | Purpose |
|---|---|---|
| `POS_COMPOSIO` | `composio` | Path to the Composio CLI |
| `POS_CLAUDE` | `claude` | Path to the `claude` binary |
| `POS_OPENCODE` | `~/.opencode/bin/opencode`, then PATH | OpenCode binary for model discovery and OpenCode chats |
| `POS_SCHEDULER` | `on` | `off` starts no automatic jobs (used by the isolated e2e daemon) |
| `POS_PORT` | `7878` | Dashboard port |
| `POS_DATA_DIR` | `~/.local/share/personal-os/` | Data folder |
| `ANTHROPIC_API_KEY` | (unset) | If set, agents use the API key instead of the subscription |

## When it stays idle

Background work pauses when:
- weekly Claude usage left is below the threshold (default 30%), when jobs run on a Claude model;
- the daily budget (6 runs) is used up;
- 5 results are waiting for your score;
- Claude reports a rate limit, when jobs run on a Claude model.

The Overview page shows the current reason. Your own tasks always run.

## Safety

The daemon enforces this in code:
- **Agents never hold account access.** Only the daemon calls Composio, and only for these:
  - **Reads:** Gmail fetch, calendar list, GitHub repo list, LinkedIn profile.
  - **Posts:** LinkedIn, X and Reddit, and only for a post you approved.
  - Everything else is refused in code.
- **Private jobs** see your goals, memory, email, calendar and commits:
  - The brief, reviews, drafts, GitHub review and career review get no tools. Their links show as plain text.
  - The engineering review can only read inside one of your own repos and has no network.
- **Web jobs** (research, ideas, your tasks) see only the `## Public profile` and `## Research topics` sections of goals.md.
- **No job** gets a shell, file writes or MCP.
- **The dashboard API** accepts requests only from this machine and only with a custom header, so agents and other websites can't use it.

Design and decisions: `docs/designs/` (mvp, v1, v2-chat), `concepts_brief.md`. User manual: `docs/manual.md`.

## Known limits

What CI proves, and what it does not:

- **CI runs `cargo test` in `daemon/` and `npm run build` in `dashboard/`.** That is the daemon's suite and the dashboard's type check and production build, on a clean Ubuntu runner.
- **The desktop shell (`src-tauri/`) is not in CI.** It needs WebKitGTK and a display; GitHub's hosted runner has neither, so the Tauri app is built only locally.
- **The end-to-end suite (`dashboard/e2e`) is not in CI.** It starts a real daemon and drives a browser; it runs on a developer machine. The **20 of 20** end-to-end result quoted in the v0.1.0 release came from an outside audit run, not from this repository's CI.
- **Live model providers are not exercised.** The tests use a fake `claude` and a fake `composio`, so a provider change can pass CI and still break a real run.

## Develop

```sh
cd daemon && cargo test          # unit tests
cd dashboard && npm run build    # dashboard
cd dashboard && npm run e2e      # end-to-end tests (TesterArmy e2e), deterministic, no model calls
cd dashboard && npm run e2e:agent  # one agent test on your Claude Code login (uses your subscription)
```

The e2e runner builds nothing itself. Build the daemon (`cargo build`) and the dashboard first. It starts an isolated daemon on a free port with a temporary data folder and fake `claude` / `composio` (`dashboard/e2e/`), so tests never touch your real data, accounts or quota. Traces of failures are in `dashboard/.e2e/results/`.

## License

MIT or Apache-2.0, at your choice. See `LICENSE-MIT` and `LICENSE-APACHE`.
