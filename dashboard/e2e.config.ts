import type { E2EConfig } from 'e2e'
import { web } from '@e2e-dev/web'
import { claudeCode } from '@e2e-dev/acp'

// The runner starts an isolated daemon (fake claude and composio, temp data) on a free port.
// Agent steps, used only in tests/agent.e2e.ts, run on the author's Claude Code login: no API key.
export default {
  targets: [{
    name: 'web',
    engine: web({ viewport: { width: 1440, height: 900 }, colorScheme: 'dark' }),
    app: {
      url: 'http://127.0.0.1:0',
      command: { executable: 'sh', args: ['e2e/daemon.sh', '{port}'], log: '.e2e/logs/daemon.log', startupTimeout: 30_000 },
    },
  }],
  agents: { default: { executor: claudeCode({ model: 'sonnet' }) } },
} satisfies E2EConfig
