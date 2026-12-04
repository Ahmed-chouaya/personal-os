import { test } from '@e2e-dev/web'
import { describe, expect } from 'e2e'

// Deterministic checks only (no model calls). One daemon serves the whole run, so the group is serial:
// the empty state is checked first, then data is created through the real API and the real UI.

async function call(base: string, path: string, method = 'GET', body?: unknown) {
  const r = await fetch(`${base}/api${path}`, { method, headers: { 'X-POS': '1', 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
  if (!r.ok) throw new Error(`${method} ${path}: ${r.status} ${await r.text()}`)
  return r.json()
}
async function until<T>(fn: () => Promise<T | undefined | null | false>, what: string, ms = 15_000): Promise<T> {
  const end = Date.now() + ms
  while (Date.now() < end) { const v = await fn(); if (v) return v as T; await new Promise(r => setTimeout(r, 300)) }
  throw new Error(`timed out waiting for ${what}`)
}

describe('Personal OS dashboard', { serial: true }, () => {
  test('empty state says nothing needs you', async ({ app, screen }) => {
    await app.open('/#/home')
    await expect(screen.getByRole('heading', 'Needs you').first()).toBeVisible()
    await expect(screen.getByText('Nothing needs you.')).toBeVisible()
  })

  test('the API refuses requests without the X-POS header', async ({ app }) => {
    const r = await fetch(`${app.baseUrl}/api/status`)
    expect(r.status).toBe(403)
  })

  test('a chat reply shows proposal cards; rejecting asks for a reason and stores it', async ({ app, screen, browser }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await call(app.baseUrl, `/threads/${t.id}/messages`, 'POST', { text: 'What should I focus on today?' })
    await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).length >= 2, 'two proposals')
    await app.open(`/#/chat/${t.id}`)
    await expect(screen.getByText('Focus on Sponsrs today.')).toBeVisible()
    await expect(screen.getByText('Send this question to a web researcher?')).toBeVisible()
    await expect(screen.getByText('This exact text leaves your PC, together with your public profile.')).toBeVisible()
    // Reject the memory card with a reason.
    const memoryCard = screen.getByText('Save this to memory?')
    await expect(memoryCard).toBeVisible()
    await screen.getByRole('button', /^Not this one/).last().tap()
    await screen.getByLabel('Reason for rejecting').fill('Not true anymore')
    await browser.keyboard.press('Enter')
    await until(async () => (await call(app.baseUrl, '/proposals?state=dismissed')).some((p: { kind: string }) => p.kind === 'memory'), 'memory proposal dismissed')
  })

  test('a message typed in Chat streams its reply in', async ({ app, screen, browser }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await app.open(`/#/chat/${t.id}`)
    await screen.getByLabel('Message').fill('Hello from the composer')
    await browser.keyboard.press('Enter')
    await expect(screen.getByText('Hello from the composer')).toBeVisible()
    await expect(screen.getByText('Focus on Sponsrs today.')).toBeVisible()
    await until(async () => (await call(app.baseUrl, `/threads/${t.id}`)).messages.some((m: { state: string }) => m.state === 'succeeded'), 'chat job to finish')
    // Clear the two cards this reply proposed so the next test sees only its own.
    for (const p of await call(app.baseUrl, '/proposals?state=pending')) if (p.thread_id === t.id) await call(app.baseUrl, `/proposals/${p.id}/dismiss`, 'POST', {}).catch(() => {})
  })

  test('Needs you ranks the decision first and accepting it sends exactly what was shown', async ({ app, screen, browser }) => {
    await app.open('/#/home')
    await expect(screen.getByRole('heading', 'Waiting for your decision')).toBeVisible()
    // List rows show the payload itself, so the item is found by what will be sent.
    await screen.getByRole('button', /How do indie developers grow an audience\?.*Web research/).tap()
    await expect(screen.getByRole('heading', 'Send this question to a web researcher?')).toBeVisible()
    await expect(screen.getByText('How do indie developers grow an audience?').last()).toBeVisible()
    await browser.keyboard.press('a') // A accepts the selected proposal
    const task = await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).find((j: { kind: string; prompt: string; state: string }) => j.kind === 'task' && j.prompt === 'How do indie developers grow an audience?' && j.state === 'succeeded'), 'research task to finish')
    expect(task.thread_id).toBeTruthy()
  })

  test('single-key shortcuts do nothing while typing', async ({ app, screen, browser }) => {
    await app.open('/#/timeline')
    await screen.getByLabel('Search the timeline').fill('')
    await screen.getByLabel('Search the timeline').press('g')
    await screen.getByLabel('Search the timeline').press('j')
    await expect(browser).toHaveURL(/#\/timeline$/)
    await browser.keyboard.press('Escape')
  })

  test('G then J goes to Jobs, and a failed job explains why and can run again', async ({ app, screen, browser }) => {
    await call(app.baseUrl, '/jobs', 'POST', { prompt: 'FAIL_THIS please', title: 'A task that fails' })
    await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).find((j: { title: string; state: string }) => j.title === 'A task that fails' && j.state === 'failed'), 'task to fail')
    await app.open('/#/home')
    await browser.keyboard.press('g')
    await browser.keyboard.press('j')
    await expect(browser).toHaveURL(/#\/jobs$/)
    await expect(screen.getByText('Needs attention', { exact: false })).toBeVisible()
    await screen.getByRole('button', /A task that fails/).tap()
    await expect(screen.getByText(/agent error: error_max_turns/)).toBeVisible()
    await screen.getByRole('button', 'Run again').tap()
    await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).filter((j: { title: string }) => j.title === 'A task that fails').length === 2, 'a second attempt')
  })

  test('a result is scored from the Inbox with U', async ({ app, screen, browser }) => {
    await call(app.baseUrl, '/jobs', 'POST', { prompt: 'Research sponsorship marketplaces', title: 'Sponsorship marketplaces' })
    const job = await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).find((j: { title: string; state: string }) => j.title === 'Sponsorship marketplaces' && j.state === 'succeeded'), 'research result')
    await app.open(`/#/inbox/${job.id}`)
    await expect(screen.getByText('Most marketplaces match on audience size only.')).toBeVisible()
    await browser.keyboard.press('u')
    await expect(screen.getByText('Saved.')).toBeVisible()
    const scored = await call(app.baseUrl, `/jobs/${job.id}`)
    expect(scored.score).toBe(1)
    expect(scored.steps[0].tool).toBe('WebSearch')
  })

  test('a post proposal opens the schedule form; scheduling puts it on the Posts tab', async ({ app, screen }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await call(app.baseUrl, `/threads/${t.id}/messages`, 'POST', { text: 'PLAN_A_POST for me' })
    await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).some((p: { kind: string }) => p.kind === 'post'), 'post proposal')
    await app.open(`/#/chat/${t.id}`)
    await screen.getByRole('button', 'Open schedule form').tap() // chat cards have no single-key shortcut, so the name is exact
    await expect(screen.getByLabel('Post text')).toHaveValue('Shipping the daemon today.')
    await screen.getByRole('button', 'Schedule post').tap()
    await expect(screen.getByText(/Scheduled as post #/)).toBeVisible()
    await until(async () => !(await call(app.baseUrl, '/proposals?state=pending')).some((p: { kind: string }) => p.kind === 'post'), 'post proposal to leave Needs you')
    await app.open('/#/inbox/posts')
    await expect(screen.getByText('Shipping the daemon today.')).toBeVisible()
    await expect(screen.getByRole('button', 'Cancel')).toBeVisible()
  })

  test('a studio card renders files in the chat; an image attaches to a post, symlinks are ignored', async ({ app, screen }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await call(app.baseUrl, `/threads/${t.id}/messages`, 'POST', { text: 'MAKE_A_VIDEO about Forge' })
    await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).some((p: { kind: string }) => p.kind === 'studio'), 'studio proposal')
    await app.open(`/#/chat/${t.id}`)
    await expect(screen.getByText('Make this in the studio?')).toBeVisible()
    await screen.getByRole('button', 'Make it').tap()
    await until(async () => (await call(app.baseUrl, `/threads/${t.id}`)).deliverables?.length === 2, 'two studio files (the symlink is skipped)')
    await expect(screen.getByRole('img', 'demo.png')).toBeVisible()
    await expect(screen.getByLabel('demo.mp4')).toBeVisible()
    await screen.getByRole('button', 'Attach to post').tap()
    await expect(screen.getByText('The studio image is attached.')).toBeVisible()
    await screen.getByLabel('Post text').fill('Forge, in 20 seconds.')
    await screen.getByRole('button', 'Schedule post').tap()
    await expect(screen.getByText(/Scheduled as post #/)).toBeVisible()
    const posts = await call(app.baseUrl, '/actions')
    expect(posts.some((a: { deliverable_id: number | null }) => a.deliverable_id)).toBe(true)
  })

  test('a studio job that writes no files fails plainly and offers Try again', async ({ app, screen }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await call(app.baseUrl, `/threads/${t.id}/messages`, 'POST', { text: 'BROKEN_VIDEO please' })
    await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).some((p: { kind: string }) => p.kind === 'studio'), 'studio proposal')
    await app.open(`/#/chat/${t.id}`)
    await screen.getByRole('button', 'Make it').tap()
    // A studio run takes about five seconds here, right at the default wait; give it room.
    await expect(screen.getByText(/without writing any files/)).toBeVisible({ timeout: 20_000 })
    await expect(screen.getByRole('button', 'Try again')).toBeVisible({ timeout: 20_000 })
  })

  test('Ctrl+K opens a job while already on Jobs, and a department with only finished jobs says so', async ({ app, screen, browser }) => {
    await app.open('/#/jobs')
    await browser.keyboard.press('Control+k')
    await screen.getByLabel('Search').fill('A task that fails')
    await browser.keyboard.press('Enter')
    await expect(screen.getByRole('complementary', 'Job details')).toBeVisible()
    await browser.keyboard.press('Escape')
    await screen.getByRole('button', /^Business and growth/).tap()
    await expect(screen.getByText('No Business and growth jobs running or waiting.')).toBeVisible()
  })

  test('Inbox opens the first result, and a scheduled post opens with its full text', async ({ app, screen }) => {
    await call(app.baseUrl, '/jobs', 'POST', { prompt: 'Research inbox default', title: 'Inbox default result' })
    await until(async () => (await call(app.baseUrl, '/inbox')).length > 0, 'a result to review')
    await app.open('/#/inbox')
    await expect(screen.getByText('Was this useful?', { exact: false })).toBeVisible()
    await app.open('/#/inbox/posts')
    await screen.getByRole('button', /^Post to LinkedIn/).first().tap()
    await expect(screen.getByRole('complementary', 'Post details')).toBeVisible()
    await expect(screen.getByRole('button', 'Cancel this post')).toBeVisible()
  })

  test('the composer attaches files, picks model and effort, and the reply sees all three', async ({ app, screen, browser }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await app.open(`/#/chat/${t.id}`)
    // Models come from Claude Code's initialize handshake (the fake answers with Opus, Sonnet and Haiku).
    await screen.getByRole('button', /^Model and reasoning/).tap()
    await screen.getByRole('option', /^Opus 5.5/).tap()
    await screen.getByRole('button', 'High').tap()
    await screen.getByRole('button', 'Attach files').setInputFiles(['tests/fixtures/notes.md', 'tests/fixtures/tiny.png', 'tests/fixtures/tiny.mp4'])
    await expect(screen.getByText(/^Text, /)).toBeVisible()
    await expect(screen.getByText(/^Image, /)).toBeVisible()
    await expect(screen.getByText(/^Video, /)).toBeVisible()
    await screen.getByRole('button', 'Attach files').setInputFiles(['tests/fixtures/bad.bin'])
    await expect(screen.getByText(/only images .* can be attached/)).toBeVisible() // refused by the daemon, shown on its chip
    await screen.getByRole('button', 'Remove bad.bin').tap()
    await screen.getByLabel('Message').fill('Summarise these files')
    await browser.keyboard.press('Enter')
    await expect(screen.getByText('Saw the image. --model=opus --effort=high. Notes: revenue up 12%')).toBeVisible()
    const job = (await call(app.baseUrl, `/threads/${t.id}`)).messages.at(-1)
    expect(job.model).toBe('opus')
    expect(job.effort).toBe('high')
    expect(JSON.parse(job.attachments).map((a: { kind: string }) => a.kind)).toEqual(['text', 'image', 'video'])
    // The sent video plays in the thread (spec v4.7).
    await expect(screen.getByLabel('tiny.mp4')).toBeVisible()
  })

  test('OpenCode models are discovered and a chat runs on one, locked to an agent with no tools', async ({ app, screen, browser }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await app.open(`/#/chat/${t.id}`)
    await screen.getByRole('button', /^Model and reasoning/).tap()
    await screen.getByRole('button', 'OpenCode').tap()
    await expect(screen.getByText('Test Provider')).toBeVisible()
    await screen.getByRole('option', /^Test Free/).tap()
    await screen.getByRole('button', 'High').tap()
    await screen.getByLabel('Message').fill('Hello from OpenCode')
    await browser.keyboard.press('Enter')
    await expect(screen.getByText('OpenCode got: model=testprov/test-free#high agent=posd-chat deny=yes web=no read=no files=0')).toBeVisible()
    const r = await fetch(`${app.baseUrl}/api/chat`, { method: 'POST', headers: { 'X-POS': '1', 'Content-Type': 'application/json' }, body: JSON.stringify({ thread_id: t.id, text: 'x', model: 'testprov/not-real' }) })
    expect(r.status).toBe(400) // only discovered models run
  })

  test('a background job runs on OpenCode with the web-only agent', async ({ app, screen }) => {
    await app.open('/#/settings/general')
    await screen.getByLabel('Model for background jobs').selectOption({ label: 'Test Free' })
    await screen.getByRole('button', 'Save changes').tap()
    await expect(screen.getByText('Saved.')).toBeVisible()
    const j = await call(app.baseUrl, '/jobs', 'POST', { prompt: 'Research the sponsorship market', title: 'OpenCode job' })
    const job = await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).find((x: { id: number; state: string }) => x.id === j.id && x.state === 'succeeded'), 'the OpenCode job')
    expect(job.model).toBe('testprov/test-free')
    expect(job.output).toContain('agent=posd-web')
    expect(job.output).toContain('web=yes')
    expect(job.output).toContain('read=no')
  })

  test('a studio job runs on an OpenCode model, inheriting the chat pick; a tool-less model is refused', async ({ app, screen, browser }) => {
    const pick = async (label: RegExp) => {
      await screen.getByRole('button', /^Model and reasoning/).tap()
      await screen.getByRole('button', 'OpenCode').tap()
      await screen.getByRole('option', label).tap()
    }
    // A chat message that picks the OpenCode model and asks for a video: the fake proposes studio,
    // and accepting it starts a studio job that inherits the message's model (spec v4.6 §3).
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await app.open(`/#/chat/${t.id}`)
    await pick(/Test Free/)
    await screen.getByRole('button', 'High').tap()
    await screen.getByLabel('Message').fill('MAKE_A_VIDEO about Forge')
    await browser.keyboard.press('Enter')
    await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).some((p: { kind: string; thread_id: number }) => p.kind === 'studio' && p.thread_id === t.id), 'studio proposal on OpenCode')
    await screen.getByRole('button', 'Make it').tap()
    const j = await until(async () => {
      const th = await call(app.baseUrl, `/threads/${t.id}`)
      const job = (await call(app.baseUrl, '/jobs?limit=50')).find((x: { thread_id: number; kind: string; state: string }) => x.thread_id === t.id && x.kind === 'studio' && x.state === 'succeeded')
      return th.deliverables?.length === 1 && job
    }, 'the OpenCode studio job to finish')
    expect(j.model).toBe('testprov/test-free')
    expect(j.effort).toBe('high')
    const job = await call(app.baseUrl, `/jobs/${j.id}`)
    expect(job.steps[0].tool).toBe('shell')
    expect(job.steps[0].detail).toContain('node build.mjs')
    // A tool-less model cannot run studio; the refusal happens before any workspace is prepared.
    const t2 = await call(app.baseUrl, '/threads', 'POST', {})
    await app.open(`/#/chat/${t2.id}`)
    await pick(/Plain Model/)
    await screen.getByLabel('Message').fill('MAKE_A_VIDEO again')
    await browser.keyboard.press('Enter')
    await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).some((p: { kind: string; thread_id: number }) => p.kind === 'studio' && p.thread_id === t2.id), 'the second studio proposal')
    const p = (await call(app.baseUrl, '/proposals?state=pending')).find((x: { kind: string; thread_id: number }) => x.kind === 'studio' && x.thread_id === t2.id)
    await call(app.baseUrl, `/proposals/${p.id}/accept`, 'POST')
    const fail = await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).find((x: { thread_id: number; kind: string; state: string }) => x.thread_id === t2.id && x.kind === 'studio' && x.state === 'failed'), 'the tool-less refusal')
    expect(fail.error).toContain('cannot use tools')
    // Try again keeps the same model until the author changes it (v4.6).
    const again = await call(app.baseUrl, `/jobs/${fail.id}/retry`, 'POST')
    const retried = await until(async () => (await call(app.baseUrl, '/jobs?limit=50')).find((x: { id: number; state: string }) => x.id === again.job_id && x.state !== 'queued' && x.state !== 'running'), 'the retried job')
    expect(retried.model).toBe('testprov/plain')
  })

  test('an issue assigned to an agent runs and its files land on the issue', async ({ app, screen }) => {
    // Earlier tests leave the background model on the fake OpenCode provider; agents with no model use it.
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const agents = await call(app.baseUrl, '/agents')
    const studio = agents.find((a: { slug: string }) => a.slug === 'studio')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Make a test image', description: 'Write outputs/test.png.', assignee: studio.id })
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${r.id}`)
      return d.runs?.some((j: { state: string }) => j.state === 'succeeded') && d.deliverables?.length === 1 && d
    }, 'the issue run to finish')
    expect(d.issue.status).toBe('in_review')
    expect(d.deliverables.map((x: { name: string }) => x.name)).toEqual(['test.png'])
    // A comment is picked up by the next run; the issue page shows the activity.
    await call(app.baseUrl, `/issues/${r.id}/comments`, 'POST', { body: 'Use the brand colours next time.' })
    await call(app.baseUrl, `/issues/${r.id}/run`, 'POST')
    await until(async () => (await call(app.baseUrl, `/issues/${r.id}`)).runs.filter((j: { state: string }) => j.state === 'succeeded').length === 2, 'the commented run')
    await app.open(`/#/work/${r.id}`)
    await expect(screen.getByText('Make a test image')).toBeVisible()
    await expect(screen.getByText('Use the brand colours next time.')).toBeVisible()
    await expect(screen.getByRole('link', { name: 'test.png' }).first()).toBeVisible()
  })

  test('a chief run taints its issue; copying it for the studio runs with tools', async ({ app }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const agents = await call(app.baseUrl, '/agents')
    const chief = agents.find((a: { slug: string }) => a.slug === 'chief')
    const studio = agents.find((a: { slug: string }) => a.slug === 'studio')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Plan a reel', description: 'Plan it only.', assignee: chief.id })
    await until(async () => (await call(app.baseUrl, `/issues/${r.id}`)).issue.status === 'in_review', 'the chief run')
    const tainted = await call(app.baseUrl, `/issues/${r.id}`)
    expect(tainted.issue.private).toBe(1)
    expect(tainted.deliverables.length).toBe(0)
    // A workspace agent is refused on the private issue...
    const refused = await fetch(`${app.baseUrl}/api/issues/${r.id}`, { method: 'PUT', headers: { 'X-POS': '1', 'Content-Type': 'application/json' }, body: JSON.stringify({ assignee: studio.id }) })
    expect(refused.status).toBe(409)
    // ...and the copy runs with the Studio and produces a file.
    const dup = await call(app.baseUrl, `/issues/${r.id}/duplicate`, 'POST', { assignee: studio.id })
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${dup.id}`)
      return d.issue.status === 'in_review' && d.deliverables.length === 1 && d
    }, 'the studio copy to finish')
    expect(d.issue.private).toBe(0)
  })

  test('a studio video becomes a LinkedIn video post, and only for LinkedIn', async ({ app, screen }) => {
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await call(app.baseUrl, `/threads/${t.id}/messages`, 'POST', { text: 'MAKE_A_VIDEO promo for Forge' })
    const p = await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).find((x: { kind: string }) => x.kind === 'studio'), 'studio proposal')
    await call(app.baseUrl, `/proposals/${p.id}/accept`, 'POST')
    const d = await until(async () => (await call(app.baseUrl, `/threads/${t.id}`)).deliverables?.find((x: { mime: string }) => x.mime === 'video/mp4'), 'the studio video')
    // Video is LinkedIn-only.
    const refused = await fetch(`${app.baseUrl}/api/actions`, { method: 'POST', headers: { 'X-POS': '1', 'Content-Type': 'application/json' }, body: JSON.stringify({ platform: 'x', text: 'nope', run_at: Math.floor(Date.now() / 1000), deliverable_id: d.id, kind: 'video' }) })
    expect(refused.status).toBe(400)
    const a = await call(app.baseUrl, '/actions', 'POST', { platform: 'linkedin', text: 'A promo for Forge.', run_at: Math.floor(Date.now() / 1000), deliverable_id: d.id, kind: 'video' })
    const done = await until(async () => (await call(app.baseUrl, '/actions')).find((x: { id: number; state: string }) => x.id === a.id && x.state === 'done'), 'the video post to finish', 45_000)
    expect(done.result).toContain('urn:li:share:video-1')
    expect(done.kind).toBe('video')
    await app.open('/#/inbox/posts')
    await expect(screen.getByText('A promo for Forge.')).toBeVisible()
  })

  test('a failed agent run blocks the issue and offers Try again; a chat card creates an issue', async ({ app, screen }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const agents = await call(app.baseUrl, '/agents')
    const studio = agents.find((a: { slug: string }) => a.slug === 'studio')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Break the build', description: 'FAIL_ISSUE please', assignee: studio.id })
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${r.id}`)
      return d.issue.status === 'blocked' && d
    }, 'the issue to block')
    expect(d.runs.at(-1).error).toContain('the build broke')
    // The chat can open an issue: the fake proposes a create_issue card, accepting it runs.
    const t = await call(app.baseUrl, '/threads', 'POST', {})
    await call(app.baseUrl, `/threads/${t.id}/messages`, 'POST', { text: 'CREATE_ISSUE for Forge' })
    const p = await until(async () => (await call(app.baseUrl, '/proposals?state=pending')).find((x: { kind: string }) => x.kind === 'create_issue'), 'the create_issue card')
    await call(app.baseUrl, `/proposals/${p.id}/accept`, 'POST')
    const issue = await until(async () => (await call(app.baseUrl, '/issues?assignee=' + studio.id)).find((x: { title: string }) => x.title === 'Promo for Forge'), 'the issue from chat')
    await until(async () => (await call(app.baseUrl, `/issues/${issue.id}`)).runs.some((j: { state: string }) => j.state === 'succeeded'), 'the chat issue run')
    await app.open('/#/help')
    await expect(screen.getByText('The old pages (Overview, Needs you, Jobs, Timeline, Opportunities, the research inbox) are still here, under System above.')).toBeVisible()
  })

  test('the command palette searches, and Tab switches to asking the chat', async ({ app, screen, browser }) => {
    await app.open('/#/home')
    await browser.keyboard.press('Control+k')
    const dialog = screen.getByRole('dialog', 'Search and commands')
    await expect(dialog).toBeVisible()
    await screen.getByLabel('Search').fill('schedules')
    await expect(screen.getByRole('option', /Change schedules/)).toBeVisible()
    await screen.getByLabel('Search').press('Tab')
    await expect(screen.getByRole('dialog', 'Ask the chat')).toBeVisible()
    await browser.keyboard.press('Escape')
    await expect(screen.getByRole('dialog', 'Ask the chat')).toBeHidden()
  })

  test('settings reject an unsafe or unknown model name', async ({ app }) => {
    const put = (model: string) => fetch(`${app.baseUrl}/api/settings`, { method: 'PUT', headers: { 'X-POS': '1', 'Content-Type': 'application/json' }, body: JSON.stringify({ model }) })
    expect((await put('--dangerously-skip-permissions')).status).toBe(400)
    expect((await put('testprov/not-real')).status).toBe(400) // OpenCode ids must be discovered
    expect((await put('sonnet')).status).toBe(200)
  })

  test('only read-only account actions can be allowed', async ({ app, screen }) => {
    await call(app.baseUrl, '/tools/refresh', 'POST')
    await app.open('/#/settings/accounts')
    await expect(screen.getByText('Get my info')).toBeVisible()
    await expect(screen.getByText('Delete post')).toBeHidden() // destructive actions are not even listed
    const r = await fetch(`${app.baseUrl}/api/tools/LINKEDIN_DELETE_POST`, { method: 'PUT', headers: { 'X-POS': '1', 'Content-Type': 'application/json' }, body: JSON.stringify({ perm: 'allowed' }) })
    expect(r.status).toBe(400)
  })
})
