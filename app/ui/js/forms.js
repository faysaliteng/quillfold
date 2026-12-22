// Real controls lie over the form fields. They show themselves only while in use; at rest the page picture is seen.
import { S, addDecorator } from './tools.js';
import { emit, h, report } from './ui.js';

addDecorator(async (pv, ok) => {
  if (S.tool !== 'select' || !S.doc.info.has_form) return pv.form.replaceChildren();
  const fields = await S.doc.get('fields', pv.i);
  if (!ok()) return;
  // Controls are kept between revisions, so that Tab and typing go on while the page is redrawn.
  const old = new Map([...pv.form.children].map((el) => [el.dataset.key, el]));
  for (const f of fields) {
    if (f.kind === 'signature') continue;
    const key = `${f.id} ${f.kind}`;
    const el = old.get(key) ?? control(pv, f);
    old.delete(key);
    el.dataset.key = key;
    Object.assign(el.style, { left: `${f.rect.x}px`, top: `${f.rect.y}px`, width: `${f.rect.w}px`, height: `${f.rect.h}px` });
    // A signature can have locked it since.
    el.disabled = f.readonly;
    // What is being typed stays, but it is compared with what the document says now.
    if (el !== document.activeElement || !/^(text|combo)$/.test(f.kind)) show(el, f);
    else el.field = f;
    if (!el.isConnected) pv.form.append(el);
  }
  for (const el of old.values()) el.remove();
  wanted(pv);
});

/** Marks what still has to be filled in. Of a group of radio buttons one is enough. */
function wanted(pv) {
  const all = [...pv.form.children].filter((el) => el.field);
  const done = new Set(all.filter((el) => el.field.checked).map((el) => el.field.name));
  for (const el of all) {
    const f = el.field;
    el.classList.toggle('wanted', f.required && !f.readonly && f.kind !== 'button' && !(f.kind === 'checkbox' || f.kind === 'radio' ? done.has(f.name) : f.value));
  }
}
function show(el, f) {
  el.field = f;
  if (f.kind === 'button') return;
  if (el.type === 'checkbox' || el.type === 'radio') el.checked = f.checked;
  else if (el.multiple) for (const o of el.options) o.selected = f.value.split('\n').includes(o.value);
  else el.value = f.value.replace(/\r\n?/g, '\n');
}

function control(pv, f) {
  const props = { class: 'field-input', 'aria-label': f.hint || f.name, title: f.hint || null, disabled: f.readonly };
  const size = Math.max(4, Math.min(12, f.rect.h * 0.7));
  let el;
  if (f.kind === 'button') return h('button', { ...props, type: 'button', class: 'field-input push', onclick: (e) => emit('push', { page: pv.i, id: e.currentTarget.field.id }) });
  if (f.kind === 'checkbox' || f.kind === 'radio') {
    el = h('input', { ...props, type: f.kind, name: `field ${f.name}` });
  } else if ((f.kind === 'combo' && !f.custom) || f.kind === 'list') {
    const options = f.several || f.options.includes(f.value) ? f.options : ['', ...f.options];
    el = h('select', { ...props, multiple: f.several, title: f.hint || (f.several ? 'Hold Command or Ctrl to choose more than one' : null), size: f.kind === 'list' ? Math.max(2, f.options.length) : 0, style: { fontSize: `${size}px` } }, options.map((o) => h('option', { value: o }, o)));
  } else {
    if (f.max_len) props.maxLength = f.max_len;
    el = h(f.multiline ? 'textarea' : 'input', { ...props, type: f.multiline ? null : f.password ? 'password' : 'text', spellcheck: false, autocomplete: 'off', style: { fontSize: `${f.multiline ? Math.min(12, f.rect.h * 0.7) : size}px` } });
  }
  if (f.kind === 'combo' && f.custom) {
    // Any text is allowed here; the options are only suggestions.
    const list = h('datalist', { id: `options ${pv.i} ${f.id}`.replaceAll(' ', '-') }, f.options.map((o) => h('option', { value: o })));
    el.setAttribute('list', list.id);
    el.addEventListener('focus', () => document.body.append(list));
    el.addEventListener('blur', () => list.remove());
  }
  if (f.kind === 'text') el.addEventListener('focus', () => emit('typing', { el, field: el.field }));
  const value = () => (el.type === 'checkbox' || el.type === 'radio' ? String(el.checked) : el.multiple ? [...el.selectedOptions].map((o) => o.value).join('\n') : el.value);
  const before = () => (el.type === 'checkbox' || el.type === 'radio' ? String(el.field.checked) : el.field.value.replace(/\r\n?/g, '\n'));
  el.addEventListener('change', async () => {
    if (value() === before()) return;
    emit('filling', S.doc);
    const typed = { field: el.field, value: value() };
    el.classList.add('busy');
    try {
      // The same field can appear on several pages, so all of them are drawn again.
      await S.doc.run('set_field', { page: pv.i, id: el.field.id, value: value() });
      emit('filled', typed);
      await pv.painted();
      if (el.field.acts) emit('ticked', { page: pv.i, id: el.field.id });
    } catch (e) {
      show(el, el.field);
      report(e);
    } finally { el.classList.remove('busy'); }
  });
  el.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { show(el, el.field); el.blur(); }
    if (e.key === 'Enter' && el.tagName === 'INPUT') el.blur();
  });
  return el;
}
