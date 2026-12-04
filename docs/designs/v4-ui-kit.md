# Personal OS v4: UI kit and streaming chat

* **Author:** Ahmed Chouaya
* **Date:** 2026-11-30
* **Status:** Approved for build by the author on 2026-11-30 ("go with your recommendation and start building"). Built 2026-11-30.
* **Process:** this is an EGM-lite revision of `v3-ui.md`.
* **Unchanged:** `v3-ui.md` §1–§8, which covers the information architecture, approval semantics, keyboard model, states and rendering rules. Only the stack, the visual language and chat streaming change.

## Why

The author wants complete, professional features (for example a full AI chat with loaders, a proper input and streaming) without requesting each piece. Hand-built components can't deliver that. A component kit can.

## Stack

* **Base components:** **shadcn/ui** with **Tailwind CSS 4**. The source is copied into `dashboard/src/components/ui`, so we own every component.
* **AI and workflow components:** **AI Elements**, installed through the shadcn registry. It provides the chat pieces (Conversation, Message, Prompt Input, Reasoning, Shimmer, Tool, Confirmation, Suggestion, Sources, Code Block) and the canvas pieces (Canvas, Node, Edge, Controls, Toolbar, built on React Flow).
* **Chat state and streaming:** **AI SDK UI** (`@ai-sdk/react` `useChat` with `DefaultChatTransport`). There are no model providers and no API keys in the browser. The Rust daemon serves the stream, and the author's Claude subscription still runs every model.
* **Rejected:** CopilotKit. Its central feature, an AI calling app actions, conflicts with Rust-enforced approvals. It also needs its own runtime, which means a Node server or the AG-UI protocol.

## Visual language (author chose the v5 mockups)

* **Look:** ai-sdk.dev's black and white, using **Geist** and **Geist Mono**, both bundled locally. Hairline borders, white primary buttons. Geist replaces Big Shoulders.
* **Accent:** one colour. **Orange marks "needs you".** Green means done, red failed, blue running.
* **Layout:** an icon rail, a list column, the main view, and an **assistant panel** on the right. The panel holds Needs you, usage left, Today, Connected, and an "Ask your chief of staff" input.
* **New Overview page:** a live canvas. Sources feed the departments, which feed outputs. Every node shows real state. Nodes are clickable and laid out by fixed columns, not draggable (that comes later).

## Streaming chat: `POST /api/chat` (UI Message Stream protocol)

* **Request:** `{thread_id, text}`, sent by a custom `prepareSendMessagesRequest`. History stays in SQLite; the client never sends it.
* **Response:** server-sent events with the header `x-vercel-ai-ui-message-stream: v1`, and parts in this order:
  1. `start`
  2. `data-status` while the job waits behind another job
  3. `text-start`, `text-delta`…, `text-end` as the reply streams
  4. one `data-proposal` per proposal card after the reply
  5. `finish`, then `[DONE]`
* **How it's produced:** the runner adds `--include-partial-messages` for chat jobs only and forwards text deltas to a per-job broadcast channel.
* **Holding back the proposals block:** a filter withholds everything from the first "```proposals" on. The block is parsed after the run, as before, and never shown raw. The filter is pure and has a unit test.
* **Failure:** a failed job emits `error` with its error text.
* **Unchanged:** proposals are still created only by `after_success`, and Accept and Dismiss still go through the existing endpoints and checks.

## Tests

* **Unit:** the stream filter, plus the UI message stream encoding of a recorded run.
* **e2e:** the existing suite is updated to the new components, plus a check that a streamed reply renders and its proposal cards appear.
