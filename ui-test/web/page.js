// Tries what a harmful page would try: to call the commands of the editor.
const said = document.getElementById('said');
const inner = window.__TAURI_INTERNALS__;
said.textContent = 'The page tried.';
if (inner) {
  inner.invoke('call', { cmd: 'fonts', args: {} }).then(() => { said.textContent = 'The command was reached.'; }, () => { said.textContent = 'The command was refused.'; });
} else said.textContent = 'There is no command.';
