import { test } from '@e2e-dev/web'
import { describe, expect } from 'e2e'

// Deterministic checks only (no model calls). One daemon serves the whole run, so the group is serial:
// the empty state is checked first, then data is created through the real API and the real UI.

const TOKENS = new Map<string, string>()
/** The daemon injects a per-install token into the page; tests read it once per daemon. */
async function token(base: string): Promise<string> {
  let t = TOKENS.get(base)
  if (!t) {
    const html = await (await fetch(base)).text()
    t = html.match(/name="pos-token" content="([^"]+)"/)?.[1] ?? ''
    TOKENS.set(base, t)
  }
  return t
}
async function call(base: string, path: string, method = 'GET', body?: unknown) {
  const r = await fetch(`${base}/api${path}`, { method, headers: { 'X-POS': await token(base), 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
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

  test('the API refuses requests without the X-POS header, and reports the schema version', async ({ app }) => {
    const r = await fetch(`${app.baseUrl}/api/status`)
    expect(r.status).toBe(403)
    const s = await call(app.baseUrl, '/status')
    expect(s.schema.version).toBe(s.schema.target)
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

  test('an agent run comments on its issue through pos', async ({ app }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const studio = (await call(app.baseUrl, '/agents')).find((a: { slug: string }) => a.slug === 'studio')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Pos run', description: 'POS_COMMENT', assignee: studio.id })
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${r.id}`)
      return d.issue.status === 'in_review' && d.comments.some((c: { source: string }) => c.source === 'agent') && d
    }, 'the run to comment through pos')
    const c = d.comments.find((x: { source: string }) => x.source === 'agent')
    expect(c.body).toContain('progress from the run')
    expect(c.author_run_id).toBe(d.runs.at(-1).id)
  })

  test('a paused autopilot shows in Needs you and turns back on', async ({ app, screen }) => {
    const a = (await call(app.baseUrl, '/autopilots')).find((x: { kind: string }) => x.kind === 'career')
    await call(app.baseUrl, `/autopilots/${a.id}`, 'PUT', { enabled: false, paused_reason: '5 failed runs in a row' })
    await app.open('/#/home')
    await expect(screen.getByRole('heading', 'career paused')).toBeVisible()
    await screen.getByRole('button', 'Turn it back on').tap()
    await until(async () => (await call(app.baseUrl, '/autopilots')).some((x: { id: number; enabled: number }) => x.id === a.id && x.enabled === 1), 'the autopilot to resume')
  })

  test('a Studio issue renders its files; an image attaches to a post; symlinks are skipped', async ({ app, screen }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const studio = (await call(app.baseUrl, '/agents')).find((a: { slug: string }) => a.slug === 'studio')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Demo files', description: 'SYMLINK please', assignee: studio.id })
    await until(async () => { const d = await call(app.baseUrl, `/issues/${r.id}`); return d.deliverables.length === 2 && d }, 'the issue files (the symlink is skipped)')
    await app.open(`/#/work/${r.id}`)
    await expect(screen.getByRole('img', 'test.png')).toBeVisible()
    await expect(screen.getByLabel('test.mp4')).toBeVisible()
    await screen.getByRole('button', 'Attach to post').tap()
    await expect(screen.getByText('The studio image is attached.')).toBeVisible()
    await screen.getByLabel('Post text').fill('Forge, in 20 seconds.')
    await screen.getByRole('button', 'Schedule post').tap()
    await expect(screen.getByText(/Scheduled as post #/)).toBeVisible()
    expect((await call(app.baseUrl, '/actions')).some((a: { deliverable_id: number | null }) => a.deliverable_id)).toBe(true)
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
    const r = await fetch(`${app.baseUrl}/api/chat`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ thread_id: t.id, text: 'x', model: 'testprov/not-real' }) })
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

  test('an agent whose model cannot use tools is refused before the run', async ({ app }) => {
    const studio = (await call(app.baseUrl, '/agents')).find((a: { slug: string }) => a.slug === 'studio')
    await call(app.baseUrl, `/agents/${studio.id}`, 'PUT', { model: 'testprov/plain' })
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'No tools', description: 'x', assignee: studio.id })
    const d = await until(async () => { const d = await call(app.baseUrl, `/issues/${r.id}`); return d.runs.some((j: { state: string }) => j.state === 'failed') && d }, 'the refusal')
    expect(d.runs.at(-1).error).toContain('cannot use tools')
    await call(app.baseUrl, `/agents/${studio.id}`, 'PUT', { model: null })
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
    const refused = await fetch(`${app.baseUrl}/api/issues/${r.id}`, { method: 'PUT', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ assignee: studio.id }) })
    expect(refused.status).toBe(409)
    // ...and the copy runs with the Studio and produces a file.
    const dup = await call(app.baseUrl, `/issues/${r.id}/duplicate`, 'POST', { assignee: studio.id })
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${dup.id}`)
      return d.issue.status === 'in_review' && d.deliverables.length >= 1 && d
    }, 'the studio copy to finish')
    expect(d.issue.private).toBe(0)
  })

  test('a studio video becomes a LinkedIn video post, and only for LinkedIn', async ({ app, screen }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const studio = (await call(app.baseUrl, '/agents')).find((a: { slug: string }) => a.slug === 'studio')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Promo video', description: 'VIDEO: a promo for Forge.', assignee: studio.id })
    const d = await until(async () => (await call(app.baseUrl, `/issues/${r.id}`)).deliverables?.find((x: { mime: string }) => x.mime === 'video/mp4'), 'the studio video')
    // Video is LinkedIn-only.
    const refused = await fetch(`${app.baseUrl}/api/actions`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ platform: 'x', text: 'nope', run_at: Math.floor(Date.now() / 1000), deliverable_id: d.id, kind: 'video' }) })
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
    const issue = await until(async () => (await call(app.baseUrl, '/issues?assignee=' + studio.id + '&limit=200')).items.find((x: { title: string }) => x.title === 'Promo for Forge'), 'the issue from chat')
    await until(async () => (await call(app.baseUrl, `/issues/${issue.id}`)).runs.some((j: { state: string }) => j.state === 'succeeded'), 'the chat issue run')
    await app.open('/#/help')
    await expect(screen.getByText('The old pages (Overview, Needs you, Jobs, Timeline, Opportunities, the research inbox) are still here, under System above.')).toBeVisible()
  })

  test('a project review runs on a sanitized copy and becomes an issue; an opportunity promotes', async ({ app, screen }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    const settings = await call(app.baseUrl, '/settings')
    const created = await call(app.baseUrl, '/projects', 'POST', { name: 'Hello', slug: 'hello', source: `${settings.projects_root}/hello` })
    const p = await until(async () => (await call(app.baseUrl, '/projects')).find((x: { id: number }) => x.id === created.id), 'the project')
    expect(p.kind).toBe('local')
    const dup = await fetch(`${app.baseUrl}/api/projects`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Hello', slug: 'hello', source: `${settings.projects_root}/hello` }) })
    expect(dup.status).toBe(409)
    // A refused add shows its reason and never blanks the page.
    await app.open('/#/projects')
    await screen.getByRole('button', { name: 'Add a project' }).click()
    await screen.getByLabel('Name').fill('Missing')
    await screen.getByLabel('Slug').fill('missing')
    await screen.getByLabel('Source').fill(`${settings.projects_root}/does-not-exist`)
    await screen.getByRole('button', { name: 'Add project' }).click()
    await expect(screen.getByRole('alert')).toContainText('no such folder')
    await expect(screen.getByRole('button', { name: 'Add project' })).toBeVisible()
    await call(app.baseUrl, `/projects/${p.id}/review`, 'POST')
    const issue = await until(async () => (await call(app.baseUrl, '/issues?limit=200')).items.find((i: { project_id: number | null }) => i.project_id === p.id), 'the review issue')
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${issue.id}`)
      return d.runs.some((j: { state: string }) => j.state === 'succeeded') && d
    }, 'the review run')
    expect(d.issue.status).toBe('in_review')
    expect(d.runs.at(-1).project_id).toBe(p.id)
    // A project with an open issue cannot be removed.
    const del = await fetch(`${app.baseUrl}/api/projects/${p.id}/delete`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl) } })
    expect(del.status).toBe(409)
    // An opportunity promotes once, and the issue is linked.
    const o = await call(app.baseUrl, '/opportunities', 'POST', { title: 'A new partnership' })
    const promoted = await call(app.baseUrl, `/opportunities/${o.id}/promote`, 'POST')
    const promoted2 = await fetch(`${app.baseUrl}/api/opportunities/${o.id}/promote`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl) } })
    expect(promoted2.status).toBe(409)
    const opp = (await call(app.baseUrl, '/opportunities')).find((x: { id: number }) => x.id === o.id)
    expect(opp.issue_id).toBe(promoted.id)
    await app.open('/#/projects')
    await expect(screen.getByText('Hello', { exact: true }).first()).toBeVisible()
  })

  test('a web agent starts from a mention; a refused mention keeps the comment', async ({ app, screen }) => {
    await call(app.baseUrl, '/settings', 'PUT', { model: 'sonnet' })
    await call(app.baseUrl, '/agents', 'POST', { slug: 'webby', name: 'Webby', profile: 'web', model: 'sonnet', instructions: 'Research.' }).catch(() => {})
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Market check', description: 'Look into the sponsorship market.' })
    const c = await call(app.baseUrl, `/issues/${r.id}/comments`, 'POST', { body: '@webby look into the market', attachments: [] })
    expect(c.job_id).toBeTruthy()
    const d = await until(async () => {
      const d = await call(app.baseUrl, `/issues/${r.id}`)
      return d.runs.some((j: { state: string }) => j.state === 'succeeded') && d
    }, 'the web run')
    const run = d.runs.find((j: { state: string }) => j.state === 'succeeded')
    expect(run.sent_prompt).toContain('@webby look into the market')
    expect(run.sent_prompt).toContain('Search the web with your search tool')
    expect(run.output).toContain('--tools WebSearch')
    expect(run.output).not.toContain('--settings')
    // The Activity names the agent that ran, not the (absent) assignee.
    await app.open(`/#/work/${r.id}`)
    await expect(screen.getByText('Webby').first()).toBeVisible()
    // An unknown mention stores the comment, warns and runs nothing.
    const w = await call(app.baseUrl, `/issues/${r.id}/comments`, 'POST', { body: '@nobody look', attachments: [] })
    expect(w.job_id ?? null).toBeNull()
    expect(String((w.warnings ?? []).join(' '))).toContain('nobody')
    // The cap refuses the next mention but keeps the comment.
    await call(app.baseUrl, '/settings', 'PUT', { runs_per_issue_day: '1' })
    const cap = await call(app.baseUrl, `/issues/${r.id}/comments`, 'POST', { body: '@webby again', attachments: [] })
    expect(cap.job_id ?? null).toBeNull()
    expect(String((cap.warnings ?? []).join(' '))).toContain('limit is 1')
    const after = await call(app.baseUrl, `/issues/${r.id}`)
    expect(after.comments.some((x: { body: string }) => x.body === '@webby again')).toBe(true)
    await call(app.baseUrl, '/settings', 'PUT', { runs_per_issue_day: '6' })
  })

  test('labels, saved views, a paged board and the cursor', async ({ app, screen }) => {
    const ops = await call(app.baseUrl, '/labels', 'POST', { name: 'Ops', color: 'green' })
    const design = await call(app.baseUrl, '/labels', 'POST', { name: 'Design', color: 'purple' })
    const dup = await fetch(`${app.baseUrl}/api/labels`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'ops' }) })
    expect(dup.status).toBe(409)
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Tagged task', description: 'Label me.' })
    await call(app.baseUrl, `/issues/${r.id}`, 'PUT', { labels: [ops.id, design.id] })
    let d = await call(app.baseUrl, `/issues/${r.id}`)
    expect(d.labels.map((l: { name: string }) => l.name)).toEqual(['Design', 'Ops'])
    const filtered = await call(app.baseUrl, `/issues?label=${ops.id}`)
    expect(filtered.items.some((i: { id: number }) => i.id === r.id)).toBe(true)
    // The issue page shows the chips; clicking one toggles it through the API.
    await app.open(`/#/work/${r.id}`)
    await expect(screen.getByRole('button', { name: 'Design' })).toHaveAttribute('aria-pressed', 'true')
    await screen.getByRole('button', { name: 'Design' }).tap()
    d = await until(async () => {
      const x = await call(app.baseUrl, `/issues/${r.id}`)
      return x.labels.length === 1 && x
    }, 'the label to be removed')
    expect(d.labels[0].name).toBe('Ops')
    // A saved view with a board layout, applied from the sidebar.
    const v = await call(app.baseUrl, '/views', 'POST', { name: 'Running board', query: { status: 'todo' }, mode: 'board' })
    const views = await call(app.baseUrl, '/views')
    expect(views.find((x: { id: number }) => x.id === v.id).mode).toBe('board')
    const bad = await fetch(`${app.baseUrl}/api/views`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Bad', query: { wat: 1 }, mode: 'list' }) })
    expect(bad.status).toBe(400)
    await app.open('/#/work')
    await screen.getByRole('button', { name: /Running board/ }).first().tap()
    await expect(screen.getByText('To do').first()).toBeVisible()
    await screen.getByLabel(`Move POS-${r.id}`).selectOption({ label: 'Done' })
    await until(async () => (await call(app.baseUrl, '/issues?status=done&limit=200')).items.some((i: { id: number }) => i.id === r.id), 'the card to move to Done')
    // Leaving Work and coming back keeps the board and the filters.
    await app.open('/#/team')
    await app.open('/#/work')
    await expect(screen.getByText('To do').first()).toBeVisible()
    // Switching built-in filters keeps the board too (it is a layout, not a per-filter choice).
    await screen.getByRole('button', { name: /^Inbox/ }).first().tap()
    await expect(screen.getByText('To do').first()).toBeVisible()
    await expect(screen.getByRole('button', { name: 'Board' })).toHaveAttribute('aria-pressed', 'true')
    // Paging: a cursor walks the table once, with no repeated ids.
    const seen = new Set<number>()
    let before: number | null = null
    for (let i = 0; i < 40; i++) {
      const page = await call(app.baseUrl, `/issues?limit=7${before ? `&before=${before}` : ''}`)
      for (const x of page.items) { expect(seen.has(x.id)).toBe(false); seen.add(x.id) }
      if (!page.next) break
      before = page.next
    }
    expect(seen.size).toBeGreaterThan(2)
    // Deleting a label detaches it and leaves the issue.
    await call(app.baseUrl, `/labels/${ops.id}/delete`, 'POST')
    const after = await call(app.baseUrl, `/issues/${r.id}`)
    expect(after.labels.length).toBe(0)
    expect(after.issue.title).toBe('Tagged task')
    await call(app.baseUrl, `/views/${v.id}/delete`, 'POST')
  })

  test('a run can be scheduled, listed, and cancelled', async ({ app, screen }) => {
    const chief = (await call(app.baseUrl, '/agents')).find((a: { slug: string }) => a.slug === 'chief')
    const r = await call(app.baseUrl, '/issues', 'POST', { title: 'Later brief', description: 'Plan tomorrow.', assignee: chief.id })
    await until(async () => (await call(app.baseUrl, `/issues/${r.id}`)).runs.some((j: { state: string }) => j.state === 'succeeded'), 'the first run')
    const wake = Math.floor(Date.now() / 1000) + 300
    const s = await call(app.baseUrl, `/issues/${r.id}/run`, 'POST', { wake_at: wake })
    const d = await call(app.baseUrl, `/issues/${r.id}`)
    expect(d.issue.scheduled_for).toBe(wake)
    expect(d.issue.scheduled_job_id).toBe(s.job_id)
    expect(d.runs.find((j: { id: number }) => j.id === s.job_id).not_before).toBe(wake)
    // A past time is refused before anything is queued.
    const bad = await fetch(`${app.baseUrl}/api/issues/${r.id}/run`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ wake_at: Math.floor(Date.now() / 1000) - 10 }) })
    expect(bad.status).toBe(400)
    const after = await call(app.baseUrl, `/issues/${r.id}`)
    expect(after.issue.scheduled_job_id).toBe(s.job_id)
    // Jobs shows it as Scheduled, not Queued.
    await app.open('/#/jobs')
    await expect(screen.getByText(/^Scheduled/).first()).toBeVisible()
    await app.open(`/#/work/${r.id}`)
    await expect(screen.getByText(/Scheduled for/)).toBeVisible()
    await screen.getByRole('button', { name: 'Cancel' }).first().tap()
    await until(async () => (await call(app.baseUrl, `/jobs/${s.job_id}`)).state === 'cancelled', 'the scheduled run to cancel')
    const done = await call(app.baseUrl, `/issues/${r.id}`)
    expect(done.issue.scheduled_for ?? null).toBeNull()
    expect(done.issue.status).toBe('in_review')
  })

  test('skills can be created, toggled and imported disabled', async ({ app, screen }) => {
    await app.open('/#/settings/skills')
    await screen.getByLabel('Skill name').fill('Deploy notes')
    await screen.getByLabel('Skill description').fill('How to deploy')
    await screen.getByLabel('Skill instructions').fill('1. Build. 2. Ship.')
    await screen.getByRole('button', { name: 'Create skill' }).tap()
    await expect(screen.getByText('Deploy notes').first()).toBeVisible()
    let skills = await call(app.baseUrl, '/skills')
    const made = skills.find((s: { slug: string }) => s.slug === 'deploy-notes')
    expect(made.enabled).toBe(true)
    await screen.getByRole('switch', { name: 'Enable Deploy notes' }).tap()
    await until(async () => (await call(app.baseUrl, '/skills')).find((s: { slug: string }) => s.slug === 'deploy-notes').enabled === false, 'the skill to disable')
    // Import a folder from the projects root; it lands disabled and is visible.
    const settings = await call(app.baseUrl, '/settings')
    await call(app.baseUrl, '/skills/import', 'POST', { path: `${settings.projects_root}/import-skill`, slug: 'imported' })
    skills = await call(app.baseUrl, '/skills')
    const imported = skills.find((s: { slug: string }) => s.slug === 'imported')
    expect(imported.enabled).toBe(false)
    expect(imported.title).toBe('Imported skill')
    // A traversal is refused before touching the folder.
    const bad = await fetch(`${app.baseUrl}/api/skills/..%2F..%2Fdelete`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl) } })
    expect([400, 404, 405]).toContain(bad.status)
    await call(app.baseUrl, '/status')
    await call(app.baseUrl, '/skills/imported/delete', 'POST')
    await call(app.baseUrl, '/skills/deploy-notes/delete', 'POST')
  })

  test('squads group agents and members are a local roster', async ({ app, screen }) => {
    const sq = await call(app.baseUrl, '/squads', 'POST', { name: 'Ops squad', description: 'Runs things' })
    const dup = await fetch(`${app.baseUrl}/api/squads`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'ops squad' }) })
    expect(dup.status).toBe(409)
    const ag = await call(app.baseUrl, '/agents', 'POST', { slug: 'squad-agent', name: 'Squad agent', profile: 'none', model: 'sonnet' })
    await call(app.baseUrl, `/agents/${ag.id}`, 'PUT', { squad_id: sq.id })
    expect((await call(app.baseUrl, '/agents')).find((a: { id: number }) => a.id === ag.id).squad_id).toBe(sq.id)
    expect((await call(app.baseUrl, '/squads')).find((s: { id: number }) => s.id === sq.id).agents).toBe(1)
    const m = await call(app.baseUrl, '/members', 'POST', { name: 'Ada Lovelace', role: 'Engineer', email: 'ada@example.com', notes: 'Likes compilers' })
    const bad = await fetch(`${app.baseUrl}/api/members`, { method: 'POST', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Bob', email: 'javascript:alert(1)' }) })
    expect(bad.status).toBe(409)
    await app.open('/#/team')
    await expect(screen.getByText('Ops squad').first()).toBeVisible()
    await screen.getByRole('button', { name: 'Members' }).tap()
    await expect(screen.getByText('Ada Lovelace').first()).toBeVisible()
    await call(app.baseUrl, `/members/${m.id}`, 'PUT', { name: 'Ada L', role: 'Founder', email: 'ada@example.com', notes: '' })
    await app.open('/#/team')
    await screen.getByRole('button', { name: 'Members' }).tap()
    await expect(screen.getByText('Ada L').first()).toBeVisible()
    await call(app.baseUrl, `/members/${m.id}/delete`, 'POST')
    await call(app.baseUrl, `/squads/${sq.id}/delete`, 'POST')
    expect((await call(app.baseUrl, '/agents')).find((a: { id: number }) => a.id === ag.id).squad_id ?? null).toBeNull()
    await call(app.baseUrl, `/agents/${ag.id}/delete`, 'POST')
  })

  test('themes switch, import with a contrast check, and reset', async ({ app, screen, browser }) => {
    await app.open('/#/settings/appearance')
    await screen.getByRole('button', { name: 'Dark' }).tap()
    expect(await browser.evaluate(() => document.documentElement.classList.contains('dark'))).toBe(true)
    await screen.getByRole('button', { name: 'Light' }).tap()
    expect(await browser.evaluate(() => document.documentElement.classList.contains('dark'))).toBe(false)
    // A low-contrast theme is refused with the reason.
    await screen.getByLabel('Theme name').fill('Washed')
    await screen.getByLabel('Theme CSS').fill(':root { --background: #ffffff; --foreground: #fafafa; }')
    await screen.getByRole('button', { name: 'Import and apply' }).tap()
    await expect(screen.getByRole('status')).toContainText('4.5')
    // A valid one is imported, applied (a link), and deletable.
    await screen.getByLabel('Theme name').fill('Ocean')
    await screen.getByLabel('Theme CSS').fill(':root { --background: #001122; --foreground: #ffffff; }')
    await screen.getByRole('button', { name: 'Import and apply' }).tap()
    await expect(screen.getByText('Ocean').first()).toBeVisible()
    expect(await browser.evaluate(() => document.getElementById('pos-theme')?.getAttribute('href'))).toBe('/themes/ocean.css')
    const off = await browser.onDialog('accept')
    await screen.getByRole('button', { name: 'Delete' }).first().tap()
    await off()
    await expect(screen.getByText('Ocean')).toBeHidden()
    await screen.getByRole('button', { name: 'System' }).tap()
    await browser.evaluate(() => localStorage.removeItem('pos.theme'))
  })

  test('docs read and edit, analytics counts, and runtimes probe', async ({ app, screen }) => {
    // Docs: the manual is read-only; goals can be edited and saved.
    await app.open('/#/docs')
    await expect(screen.getByText('Personal OS manual').first()).toBeVisible()
    await expect(screen.getByRole('button', { name: 'Edit' })).toBeHidden()
    await screen.getByRole('button', { name: /^Goals/ }).tap()
    await screen.getByRole('button', { name: 'Edit' }).tap()
    await screen.getByLabel('Document text').fill('# Goals\n\nShip the personal OS.')
    await screen.getByRole('button', { name: 'Save' }).tap()
    await expect(screen.getByRole('status')).toContainText('Saved')
    await app.open('/#/docs/goals')
    await expect(screen.getByText('Ship the personal OS.')).toBeVisible()
    // Analytics renders its totals from the suite's finished runs.
    await app.open('/#/analytics')
    await expect(screen.getByText('Runs').first()).toBeVisible()
    await expect(screen.getByText('Runs per day').first()).toBeVisible()
    // Runtimes probes the fake binaries for a version.
    await app.open('/#/settings/runtimes')
    await expect(screen.getByText('Claude Code').first()).toBeVisible()
    await screen.getByRole('button', { name: 'Check again' }).tap()
    await expect(screen.getByText('claude 2.1.335 (fake)').first()).toBeVisible()
    await expect(screen.getByText(/bwrap runs with namespaces/).first()).toBeVisible()
  })

  test('shortcuts rebind, refuse conflicts, and the old default dies', async ({ app, screen, browser }) => {
    // This suite is serial on one origin: start and end from the defaults.
    await app.open('/#/work')
    await browser.evaluate(() => { localStorage.removeItem('pos.shortcuts'); localStorage.removeItem('pos.singleKeys') })
    await app.open('/#/settings/shortcuts')
    await screen.getByRole('button', { name: 'Change Team' }).tap()
    await expect(screen.getByRole('dialog', { name: 'Change Team' })).toBeVisible()
    await browser.keyboard.press('g')
    await browser.keyboard.press('x')
    await expect(screen.getByRole('dialog', { name: 'Change Team' })).toBeHidden()
    await browser.keyboard.press('g')
    await browser.keyboard.press('x')
    await expect(screen.getByRole('heading', { name: 'Team' }).first()).toBeVisible()
    // The old default no longer does anything.
    await browser.keyboard.press('g')
    await browser.keyboard.press('t')
    await expect(screen.getByRole('heading', { name: 'Team' }).first()).toBeVisible()
    // The sheet shows the new keys.
    await browser.keyboard.press('?')
    await expect(screen.getByRole('dialog', 'Keyboard shortcuts')).toContainText('G then X')
    await browser.keyboard.press('Escape')
    // A conflict is refused by name; capture is modal (Ctrl K opens nothing).
    await app.open('/#/settings/shortcuts')
    await screen.getByRole('button', { name: 'Change Team' }).tap()
    await browser.keyboard.press('Control+k')
    await expect(screen.getByRole('dialog', 'Change Team')).toContainText('Search and commands')
    await browser.keyboard.press('Escape')
    await expect(screen.getByRole('dialog', 'Change Team')).toBeHidden()
    // Reset all brings the default back.
    const off = await browser.onDialog('accept')
    await screen.getByRole('button', { name: 'Reset all' }).tap()
    await off()
    await browser.keyboard.press('g')
    await browser.keyboard.press('t')
    await expect(screen.getByRole('heading', { name: 'Team' }).first()).toBeVisible()
    // A page action rebinds and its old key is inert.
    await app.open('/#/settings/shortcuts')
    await screen.getByRole('button', { name: 'Change List and board' }).tap()
    await browser.keyboard.press('x')
    await app.open('/#/work')
    await browser.keyboard.press('x')
    await expect(screen.getByText('To do').first()).toBeVisible()
    await browser.keyboard.press('b')
    await expect(screen.getByText('To do')).toHaveCount(0)
    // Single keys off apply at once; the palette chord still works.
    await app.open('/#/settings/shortcuts')
    await screen.getByRole('switch', { name: 'Single-key shortcuts' }).tap()
    await app.open('/#/work')
    await browser.keyboard.press('x')
    await expect(screen.getByText('To do')).toHaveCount(0)
    await browser.keyboard.press('Control+k')
    await expect(screen.getByRole('dialog', 'Search and commands')).toBeVisible()
    await browser.keyboard.press('Escape')
    // Put everything back so later tests see the defaults.
    await app.open('/#/settings/shortcuts')
    await screen.getByRole('switch', { name: 'Single-key shortcuts' }).tap()
    const off2 = await browser.onDialog('accept')
    await screen.getByRole('button', { name: 'Reset all' }).tap()
    await off2()
    // g i is the Work inbox.
    await app.open('/#/team')
    await browser.keyboard.press('g')
    await browser.keyboard.press('i')
    await expect(screen.getByRole('heading', { name: 'Inbox' }).first()).toBeVisible()
    await browser.evaluate(() => { localStorage.removeItem('pos.shortcuts'); localStorage.removeItem('pos.singleKeys') })
  })

  test('a typed issue event patches the Work list', async ({ app, screen }) => {
    const all = await call(app.baseUrl, '/issues?limit=200')
    const target = all.items.find((i: { status: string }) => i.status === 'todo') ?? all.items[0]
    await app.open('/#/work')
    await screen.getByRole('button', { name: /^All issues/ }).tap()
    await expect(screen.getByText(target.title).first()).toBeVisible()
    await call(app.baseUrl, `/issues/${target.id}`, 'PUT', { status: 'blocked' })
    // The row text carries the status; the typed event patches it without a navigation.
    await expect(screen.getByText(/blocked/).first()).toBeVisible()
    await call(app.baseUrl, `/issues/${target.id}`, 'PUT', { status: target.status })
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
    const put = async (model: string) => fetch(`${app.baseUrl}/api/settings`, { method: 'PUT', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ model }) })
    expect((await put('--dangerously-skip-permissions')).status).toBe(400)
    expect((await put('testprov/not-real')).status).toBe(400) // OpenCode ids must be discovered
    expect((await put('sonnet')).status).toBe(200)
  })

  test('only read-only account actions can be allowed', async ({ app, screen }) => {
    await call(app.baseUrl, '/tools/refresh', 'POST')
    await app.open('/#/settings/accounts')
    await expect(screen.getByText('Get my info')).toBeVisible()
    await expect(screen.getByText('Delete post')).toBeHidden() // destructive actions are not even listed
    const r = await fetch(`${app.baseUrl}/api/tools/LINKEDIN_DELETE_POST`, { method: 'PUT', headers: { 'X-POS': await token(app.baseUrl), 'Content-Type': 'application/json' }, body: JSON.stringify({ perm: 'allowed' }) })
    expect(r.status).toBe(400)
  })
})
