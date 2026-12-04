# Personal OS manual

Personal OS is a background program (the daemon `posd`) on the author's PC. It works toward the goals in `goals.md` and shows everything in this dashboard at http://127.0.0.1:7878. Closing the dashboard never stops it, and it starts again after a reboot.

## Pages

The left rail switches pages. Most pages have a list column, a main view, and sometimes a details panel on the right.

- **Work** (start page): issues, the units of work the agents run.
  - The sidebar filters: Inbox (issues in review), Running (a run is queued or active), All issues, My issues (assigned to you), then your **saved views**. The counts are over every issue, not the loaded page. Agent names sit below.
  - **Paging:** the list loads 50 at a time; **Load more** follows the cursor. A daemon update refreshes the first page and keeps the pages you loaded.
  - **Board:** the List/Board button (or **B**) shows columns by status (To do, In progress, In review, Blocked, Done), each paged on its own. A card's status control moves it; moving a card to Done or Cancelled while a run is active is refused, so a click never stops an agent silently. Cancelled issues stay in List. Your list/board choice, view and filters are remembered when you leave Work and come back.
  - **Labels:** tags on issues, shown on rows, cards and the issue page. Click a label on an issue to add or remove it; filter the list by one from the header. **Save this view…** in the sidebar stores the current filters and layout (list or board); a saved view can be renamed or deleted there, and its counts stay correct after a reload.
  - **New issue:** a title, a brief the agent reads, and who it is for. Assigning an agent starts a run immediately.
  - **Issue page:** description, status, assignee and priority (changing any of them is one click), **Run**, **Run later…** (pick a local time; the issue then shows **Scheduled for …** with **Cancel**, and the assignee and project stay fixed until it runs or is cancelled), the cost of its runs so far, and the activity: your comments, each run with its live steps and the agent's reply, the files it wrote, and status changes.
  - **Comments** reach the next run, with up to 4 attachments each (images, PDFs, text and video), the newest 20 files in total. A comment written by an agent run is labelled **Agent**, and each run shows the agent that produced it, never yours.
  - **Mentions:** a line that starts with `@slug` (the agent's slug, lowercase, 2 to 32 characters) asks that agent to run on the issue, without changing who it is assigned to. Only the first mention line runs, and only in your own comments; the comment that mentioned the agent is always in its brief. A mention that cannot run (unknown agent, the Chief, a private issue, a run already queued, or the daily cap) still saves the comment and shows a warning instead of losing it.
  - **Run caps:** 6 runs per issue and 30 per agent in a rolling 24 hours by default (Settings, General). A run you cancel before it starts is refunded; everything else counts, so a failing loop stops instead of spending your week. A scheduled run counts when you schedule it (and again when it starts), not twice.
  - **Scheduling:** a scheduled run starts within a few seconds of its time, survives a restart, and is re-checked then: a closed issue cancels it, and an edited title, description or new comment fails it closed ("The issue changed since it was scheduled") so nobody runs a brief you did not approve. Scheduling and cancelling show in the issue's activity.
  - **The agent's own tools:** a workspace run has `./pos comment "<text>"`, `./pos attach <file>` and `./pos status <todo|in_review|blocked|done>` for its issue, limited to 60 calls and 40 MB per run. It cannot cancel or act as you.
  - An issue whose private-context agent (the Chief of staff) ran becomes **private** for good; a workspace agent can never be assigned to it then. The issue page offers **Copy for the Studio**, which opens a fresh untainted issue with the same brief and starts the Studio on it.
  - The chat picks the agent: a workspace agent for anything that produces files, the Chief only for planning and writing, because it has no tools.
  - A finished run puts the issue **in review**; a failed one **blocks** it and offers Try again; cancelling restores the status it had.
- **Team:** the agents.
  - Built in: the **Chief of staff** (no tools, private context) and the **Studio** (workspace: shell, skills and files in a sandbox). Their slug, profile and private flag are fixed; their instructions and model are yours.
  - New agents: name, slug, instructions, model (empty = the Settings model), effort, profile, private context, and skills (one by one or every enabled one). Profiles:
    - **No tools:** answers from the issue and its comments.
    - **Web (search):** searches the web with one search tool; it cannot fetch pages, write files, run commands or open a repo. Its reply is the result.
    - **Workspace:** shell, skills and files in a sandbox. Its reply and `outputs/` are the result.
  - Only the no-tools profile can hold private context; web and workspace agents never receive it. Only a workspace agent can load skills. Editing is refused while it has a run running or due; a run scheduled for later does not block edits (it reads the instructions and skills when it starts).
- **Projects:** repos an agent may review.
  - **Add:** a name, a slug (lowercase letters, digits and dashes; 2 to 32), a source (a folder inside your projects folder, or `https://github.com/owner/repo`) and an optional branch. The daemon clones a private **mirror** of it into its own data folder; your working copy is never touched.
  - **Review now** opens an issue and runs a workspace agent in a disposable copy of the branch's committed tree. The copy has no remote, no hooks and no credentials, so the agent can read the code but only hand back a patch in `outputs/`. Nothing is pushed.
  - **Refresh** updates the mirror from the source (a background action; the dashboard keeps working). **Remove** deletes the mirror; it is refused while an issue using it is still open.
  - A run on a project issue works in `repo/`, named with its commit in the brief. A **patch is code**: read it before you apply it.
- **Help › System:** the earlier pages plus the new ones: Overview (the map), Needs you (a ranked list of chat proposals, failures, results to score and runs waiting for review), the research Inbox, Jobs, Timeline and Opportunities, **Docs** (the manual, Goals and Memory; Goals and Memory are editable, the manual is read-only) and **Analytics** (finished runs by local day, kind and agent, 7/30/90 days, with the API price if billed).
- **Inbox:** three views. To review opens the first result by default.
  - **To review:** results in a reading view, plus one question: was this useful? Answering shapes later work, and a research topic pauses after three "not useful" in a row. Drafts have "Schedule this" and "Copy text".
  - **Posts:** every scheduled post. Click one to see its full text, time and platform, and cancel it there. States:
    - `Scheduled`: waiting for its time;
    - `Posted`;
    - `Not sent`: safe to schedule again;
    - `Check the platform`: may have posted, so check before retrying;
    - `Missed its time`: the PC was asleep;
    - `Cancelled`.
  - **History:** results already scored.
- **Chat:** ask for anything. The reply streams in word by word while the job runs, and **Stop** cancels the job on the daemon, so it stops using your subscription. A failed reply shows what went wrong in plain words, with **Try again**. Suggestions on an empty chat give a start.
  - **The composer:** the paperclip attaches up to 4 files: images (PNG, JPEG, GIF, WebP, up to 5 MB), PDFs (up to 10 MB), text and code files (up to 200 KB) or videos (MP4, WebM, MOV, up to 200 MB). You can also drop files on the box or paste them. The daemon checks each file's real type and refuses anything else, with the reason on the file's chip. A video can't be sent to a model directly, so the daemon extracts three stills from it for the chat and keeps the file itself for the studio. Attachments go only to the chat's own model call, never to web research.
  - **Model and reasoning** (one picker, like T3 Code's): the daemon discovers your models itself. Claude models come from Claude Code's own list, with each model's reasoning levels. OpenCode models (OpenCode, OpenCode Go, Ollama and any other provider you set up in OpenCode) come from OpenCode's model list, with their variants. The picker has groups on the left (Favorites, Claude, OpenCode), a search box, stars to keep favorites, Ctrl+1 to Ctrl+4 for the first four, Show more, and the selected model's reasoning levels on the right. Picking the checked level again returns to the default. Refresh asks both again (the list is otherwise cached for 10 minutes). An OpenCode chat runs with an agent that can use no tools, and its reply shows OpenCode's own errors, for example a free usage limit, with the time it resets (`Try again after Fri 04 Dec 01:00`). Free OpenCode models have a small quota per model; when one runs out, pick another model (an OpenCode Go model keeps going) or wait for the reset. The model and reasoning apply to the next message. A new chat starts from the model in Settings; an existing chat continues with what its last reply used. Opus, Extra high and Max use more of your weekly limit, and the composer says so. Each reply that used a non-default choice shows it underneath. The assistant answers from goals, memory and the latest brief, and has no web or account access of its own. To act, it proposes steps as cards: create an issue for an agent (the card shows the title and brief), send a question to a web researcher, read an account, schedule a post, save to memory, make an image, or make a video in the studio.
  - Each card shows exactly what would happen, with **Send / Save / Read / Make image / Make it / Create it**, **Edit** (the daemon re-checks the edit) and **Not this one** (with an optional reason the chat learns from).
  - Research, account reads and images appear in the thread as collapsible steps. Reply to continue.
  - The panel on the right lists what the chat can see, propose and never do.
- **Jobs:**
  - **Queue:** Running, Needs attention, **Scheduled** (with its time and a Cancel), Queued.
  - **History:** finished jobs by day.
  - **Departments:** filter the open view. Counts match the view. A department with nothing in the queue offers its finished jobs.
  - **Change schedules** (below the departments) opens Settings, Schedules.
  - **Job details:** selecting a job shows why it stopped, its steps (searches, pages read, files read), its output and the prompt sent. **Run again** works for failed or cancelled jobs, but not for chat turns or account reads. A failed research step from chat comes back as a new card, so the outbound text gets a fresh click. **Dismiss** removes a failed job from Needs you.
  - **New task:** a web-only task that sees only what you write and your public profile.
  - **Engine:** the model in Settings decides it. A Claude model runs Claude Code; an OpenCode `provider/model` runs OpenCode with a fixed tool set per kind: research and tasks may only search and fetch the web, engineering reviews may only read the repo they review, and the remaining kinds have no tools at all. Studio runs on either engine.
- **Timeline:** everything that happened, by day.
  - Filters: Outcomes (finished, failed, approved, posted), Done on its own, Done by you, Problems, Every step (adds queued and started).
  - A search box.
- **Opportunities:** grouped as Testing now, New and Decided. Each one has a status (New, Testing, Worth it, Dropped) and notes. Open ones feed the weekly review. **Make it an issue** turns one into an issue (once), linked both ways; the opportunity then leaves the weekly-review prompt.
- **Settings:**
  - **General:** limits (pause threshold, daily runs, inbox cap, agent runs per issue and per agent per day), brief hour, late-post window, model for background jobs, and projects folder.
  - **Shortcuts:** every shortcut with its current key, **Change** (press the new chord or two keys), **Reset**, **Reset all**, and the single-key switch. Changes apply at once and stay in this browser; arrows and Esc are fixed.
  - **Appearance:** System, Light or Dark, plus imported themes (CSS only). An imported theme must set `--background` and `--foreground` on `:root` with at least 4.5:1 contrast; no at-rules, urls or HTML. A theme is trusted UI code: import only what you have read. Delete it here or switch back to System.
  - **Skills:** instructions an agent follows when it uses the skill. Create one (name, slug, description, steps), or import a folder that contains a `SKILL.md` (links skipped, at most 100 files / 2 MB); an import lands **disabled** until you switch it on. Delete is refused while an agent names the skill. Skills are model instructions, not programs the app runs.
  - **Runtimes:** what the daemon can run: Claude Code and OpenCode (binary and version), the discovered models, the sandbox (enabled, the bwrap/socat paths and a real smoke test) and the data folder's free space. **Check again** starts the engines once and runs the smoke test; nothing here changes a setting.
  - **Schedules:** one autopilot per department: how often, an optional agent to run it (otherwise the usual job), **Run now**, and **Turn it back on** when it paused itself. An autopilot pauses after 5 failed runs in a row and appears in Needs you; 0 days turns it off. An Engineering review can name a **project** instead of your busiest repo, but only when it runs on an agent.
  - **Accounts and permissions:** connect any app through Composio and choose which read-only actions the chat may use.
  - **Goals and memory:** edit goals.md and memory.md.

## Keyboard

**Defaults — yours may differ; change them in Settings, Shortcuts.** This list is what a fresh install uses.

- **Ctrl+J:** ask your chief of staff from anywhere: the assistant panel's box when it's on screen, otherwise the palette in Ask mode.
- **Ctrl+K:** search pages, jobs, results, chats and commands. **Tab** switches the same box to asking the chat, and Enter sends.
- **G then a letter:** go to a page.
  - **W:** Work
  - **T:** Team
  - **P:** Projects
  - **C:** Chat
  - **I:** Inbox (Work, filtered to issues in review)
  - **S:** Settings
  - **V:** Overview, **J:** Jobs and **O:** Opportunities still work for the Help › System pages.
- **B (on Work):** switch between List and Board, unless you are typing.
- **J / K** or **↑ / ↓:** move through a list. **Enter** opens. **Esc** closes or goes back.
- **On the selected item:**
  - **A:** accept. For a post, it opens the schedule form; nothing is published until you confirm there.
  - **E:** edit.
  - **R:** reject.
  - **U / N:** useful / not useful.
- **?** shows every shortcut, with your current keys.
- Plain keys never fire while you are typing in a field; Ctrl K and Ctrl J are the only ones that do. Single keys can be turned off in Settings, Shortcuts (arrows and Esc still work).

## How to

- **Connect an account:** Settings → Accounts and permissions → Connect, or type any app name and press Connect. Finish the sign-in in the new tab, then press "Check again".
- **Open an issue for an agent:** ask the chat for something and press **Create it** on its card, or open Work → New issue, write the brief and pick the agent. The agent starts at once. Comment on the issue for the next run; a finished run puts the issue in review, a failed one blocks it with **Try again**.
- **Add an agent:** Team → New agent. Give it instructions and a model, choose "No tools" or "Workspace", and its skills. Private context is only for no-tools agents.
- **Let the chat read an account:** press "Refresh actions", then switch the read-only actions you want to "Ask me each time". Each read still needs your click in the chat.
- **Post a studio video to LinkedIn:** on the video, press **Post to LinkedIn**, write the caption (up to 3,000 characters), check the video plays in the form, pick the time, and schedule. Publishing goes through Composio; the upload is checked to reach LinkedIn only. A failed upload says it was not sent, and Try again re-schedules the same file.
- **Post to LinkedIn, X or Reddit:**
  1. Open a draft in the Inbox, or a post card in Chat.
  2. Open the schedule form, check the text and time, then press "Schedule post".
  3. LinkedIn posts can carry an image made in Chat.

  A post is never retried automatically.
- **Make an image:** ask the chat, for example "make an image for this post", and press "Make image" on the card. The image appears in the thread with a download link.
- **Make a video (the Studio agent):** ask the chat, for example "make a 30-second promo for Forge from these screenshots", and attach any files it should use — screenshots, PDFs, or video footage the agent should cut, composite or reuse (it works with a video through ffmpeg). The chat proposes an **issue** for the Studio agent; press **Create it**. The run starts at once and its files appear on the issue page (Work), where an image has **Attach to post** and an MP4 has **Post to LinkedIn**. The Studio runs on its own model (Team → Studio; empty = the Settings model).
  - The Studio agent renders it on this PC with your skills, the motion kit (GSAP, React Bits, three.js) and your kokoro voice. It can take up to 90 minutes by default (change it with `studio_timeout`); the issue shows its steps live while it works. Any tool-capable model can run it, Claude or OpenCode; models that cannot call tools are refused up front, and OpenCode runs support the OpenCode providers.
  - The files appear on the issue: videos play, images display, and anything else downloads. An image has **Attach to post**; a **H.264 MP4 up to 20 MB** has **Post to LinkedIn**, and the schedule form plays the exact video that will go out.
  - It runs in a sandbox: it sees only its own folder, your skills, the toolchain and kokoro. It can't read your home folder, the data folder, other apps' temporary files, or reach the dashboard, and it can only talk to the model and download fonts and sound effects. Claude models use Claude Code's own sandbox; OpenCode models use a sandbox the daemon builds (bubblewrap plus a filtering proxy that allows only those hosts, with every denial recorded in the job's events).
  - A run that fails or is interrupted shows **Try again** on the issue, which runs again from the same brief. If a run hits the time limit, the files it had already finished are kept as a partial result and the message suggests a longer limit or a stronger model. Narration needs `kokoro_dir` set in Settings.
- **Stop a job type:** Settings → Schedules, set it to 0.
- **Run a job now:** Settings → Schedules → Run now, or Ctrl+K → "Run the daily brief now".
- **Run background work even with low usage:** lower the pause threshold in Settings, General.
- **Change the model for background jobs:** Settings, General, Model for background jobs. Pick any discovered Claude or OpenCode model. An OpenCode id looks like `provider/model`. Studio jobs use the model picked in the chat message that asked for them.
- **Run jobs on OpenCode:** pick an OpenCode model in Settings. Each job kind gets a fixed tool set in Rust: web jobs may only search and fetch, engineering reviews may only read the repo, and every other kind has no tools. Studio runs on any tool-capable model, inside the daemon's own sandbox (see Make a video).
- **Add a research topic:** add a `- topic` line under `## Research topics` in goals.md.

## Settings

- `weekly_threshold`: pause background work when weekly Claude usage left is below this % (only when jobs run on a Claude model).
- `daily_auto_budget`: maximum background runs per day.
- `inbox_cap`: pause background work when this many results from the last 2 days wait for a score. Older unscored results stay in the Inbox but no longer pause anything.
- `brief_hour`: the hour of the daily brief (local time).
- `projects_root`: the folder with your git repos (empty means ~/Projects).
- `post_late_hours`: publish a post late after sleep, up to this many hours.
- `model`: the model for background jobs: a Claude model, or an OpenCode `provider/model`. Chat picks its own model each message.
- `kokoro_dir`: the folder of your local kokoro-tts project, used for studio narration. Empty means no narration.
- `studio_timeout`: how long a studio run may take, in minutes (15 to 240, default 90). A run that hits the limit keeps whatever it had already put in `outputs/` as a partial result.
- `every.brief`: the brief autopilot's cadence (1 = on, 0 = off). The Schedules page edits the autopilots directly; these settings mirror them for compatibility.
- `every.<kind>`: the autopilot's cadence for `weekly_review`, `eng_review`, `drafts`, `github_profile`, `career`, `ideas` and `research` (research applies per topic). 0 = off.

## Departments

| Department | Job |
|---|---|
| Executive | Daily brief; weekly review |
| Engineering | Reads your most active repo and writes its story for your brand: what it is, what shipped, three post angles and the one demo worth a short video |
| Personal brand | Post drafts; GitHub profile review |
| Career | Career review |
| Innovation | New ideas |
| Business and growth | Research topics |

## Desktop app

- **Install it for your user:** `scripts/install-desktop.sh` (builds the Tauri window, copies it to `~/.local/bin/personal-os-desktop`, adds an icon and a menu entry; no root). The daemon stays the systemd user service.
- It is a window over the daemon at `127.0.0.1:7878`. It never starts a second daemon and closing it never stops the service. If it says **Personal OS isn't running**, run `systemctl --user start posd` and press **Retry**; if it still fails, read `~/.local/share/personal-os/last-error` and `journalctl --user -u posd`.
- Downloads (deliverables, creatives) go to your Downloads folder. Account **Connect** cannot open a browser tab from the desktop shell: the sign-in link appears as text; copy it into a browser, finish there, then press Check again. Everything else is the same dashboard.
- The API uses a per-install token in `~/.local/share/personal-os/api-token` (0600). The browser dashboard gets it from the page; other programs cannot call the API just by sending `X-POS: 1` any more.

## Backups and restore

- Before any update that changes the database, the daemon writes a copy to the data folder's `backups/` (private files, the three newest kept). The data folder, the database and its WAL are readable only by you.
- **Restore a backup:**
  1. `systemctl --user stop posd`
  2. `posd restore ~/.local/share/personal-os/backups/<the backup>`
  3. `systemctl --user start posd`
- Do not copy a backup over `posd.db` by hand: a leftover WAL would replay the newer data over it.
- If the daemon will not start after an update, read `~/.local/share/personal-os/last-error` and `journalctl --user -u posd`. A database from a newer version is refused on purpose; restore an older backup or update the app.

## Limits and safety

- Background work pauses when usage is low, when the daily budget is used up, or when too many results wait for a score. The usage pause is the Claude subscription's, so it does not apply while jobs run on an OpenCode model. Your own tasks and chat always run.
- When the daemon is unreachable, a red banner says so, data stays visible, and every action is turned off until it's back.
- Agents never hold account access. The daemon calls accounts only for:
  - fixed reads;
  - reads you allowed (each one clicked);
  - posts you scheduled.
- No job gets a shell or file writes, except the studio, which runs commands inside a sandbox in its own folder: Claude Code's own sandbox for Claude models, or a daemon-built bubblewrap sandbox with a filtering proxy for OpenCode models (see Make a video).
