// The error page is the only local document; Retry takes no arguments and only re-probes.
const button = document.getElementById('retry')
const status = document.getElementById('status')
const error = document.getElementById('error')
async function loadDiagnostics() {
  try {
    const d = await window.__TAURI__.core.invoke('diagnostics')
    status.textContent = `Trying ${d.url}`
    if (d.last_error) error.textContent = d.last_error
  } catch (_) { /* no IPC: leave the static text */ }
}
button.addEventListener('click', async () => {
  button.disabled = true
  status.textContent = 'Checking…'
  try {
    const up = await window.__TAURI__.core.invoke('retry')
    if (!up) { status.textContent = 'Still not reachable. Start the daemon, then Retry.'; button.disabled = false }
  } catch (e) { status.textContent = 'Could not check: ' + e; button.disabled = false }
})
loadDiagnostics()
