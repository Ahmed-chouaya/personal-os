import { config } from 'zod'

// The CSP forbids eval; stop zod (inside the AI SDK) from probing for it. Imported first so it runs before any schema is built.
config({ jitless: true })
