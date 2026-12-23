// Copies as OFD, the Chinese standard for documents with fixed pages.
import { feature } from '../features.js';
import { call, pickSave } from '../host.js';
import { S } from '../tools.js';
import { CANCELLED, dialog, h, progress, toast } from '../ui.js';
import { noteList } from './archive.js';

const TITLE = 'Save as OFD';
async function saveOfd() {
  const { doc } = S;
  const tell = (cmd, args) => call(cmd, { doc: doc.id, ...args });
  const go = await dialog({
    title: TITLE,
    body: 'OFD (GB/T 33190) is the standard for documents with fixed pages in China. Authorities and invoice services there ask for it. The copy looks the same and its text can be searched. Your document stays as it is.',
    actions: [{ text: 'Cancel', value: '' }, { text: 'Make the Copy', value: 'go', primary: true }],
  });
  if (!go) return;
  try {
    const total = doc.pages.length;
    await progress(TITLE, async (step, stopped) => {
      step(0, total, 'Getting ready…');
      await tell('ofd_start');
      for (let page = 0; page < total; page++) {
        if (stopped()) throw CANCELLED;
        step(page, total, `Page ${page + 1} of ${total}`);
        await tell('ofd_page', { page });
      }
    });
    const notes = await tell('ofd_notes');
    if (notes.length) {
      const save = await dialog({
        title: 'The copy is ready', wide: true,
        body: [h('p', {}, 'This is different in the copy:'), noteList(notes)],
        actions: [{ text: 'Cancel', value: '' }, { text: 'Save…', value: 'save', primary: true }],
      });
      if (!save) return;
    }
    const path = await pickSave('ofd', `${doc.info.name.replace(/\.pdf$/i, '')}.ofd`);
    if (!path) return;
    await tell('ofd_write', { path });
    toast('Saved as OFD.');
  } finally { if (S.docs.includes(doc)) await tell('ofd_stop'); }
}

feature({ id: 'to-ofd', group: 'Convert', title: TITLE, text: 'Saves a copy in the Chinese standard for fixed pages.', icon: 'toofd', run: saveOfd });
