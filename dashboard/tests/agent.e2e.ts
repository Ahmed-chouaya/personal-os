import { test } from '@e2e-dev/web'
import { expect } from 'e2e'

// Uses the author's Claude Code login (see e2e.config.ts). Run on purpose with `npm run e2e:agent`;
// the `act` step replays from .e2e/cache after the first pass, the `assert` step calls the model each run.
test('a newcomer can find where to connect an account', { tags: ['agent'] }, async ({ app, agent, screen }) => {
  await app.open('/#/home')
  await agent.act('open the place where accounts are connected')
  await expect(screen.getByRole('heading', 'Accounts')).toBeVisible()
  await agent.assert('the page explains that accounts connect through Composio and that posts need approval')
})
