// Small building blocks: elements, icons, events, messages, dialogs and menus.

export function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v == null || (v === false && !(k in el))) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'dataset') Object.assign(el[k], v);
    // A property of our own, such as --ink, can only be set in this way.
    else if (k === 'style') for (const [n, x] of Object.entries(v)) n.startsWith('--') ? el.style.setProperty(n, x) : (el.style[n] = x);
    else if (k in el && !k.startsWith('aria')) el[k] = v;
    else el.setAttribute(k === 'class' ? 'class' : k, v);
  }
  el.append(...kids.flat(2).filter((k) => k != null && k !== false));
  return el;
}

const NS = 'http://www.w3.org/2000/svg';
export function svg(tag, attrs = {}, ...kids) {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
  el.append(...kids);
  return el;
}

// Drawn on a 20 x 20 grid with a 1.5 stroke.
const PATHS = {
  open: 'M2.5 15.5v-11h5l1.5 2h8v2|M2.5 15.5l2.5-7h13l-2.5 7z',
  save: 'M3.5 3.5h10l3 3v10h-13z|M6.5 3.5v4h6v-4M6 16.5v-5h8v5',
  undo: 'M7 4L3.5 7.5 7 11M3.5 7.5h8a4.5 4.5 0 0 1 0 9H8',
  redo: 'M13 4l3.5 3.5L13 11M16.5 7.5h-8a4.5 4.5 0 0 0 0 9H12',
  select: 'M5 3l10.5 7.2-4.7.9L8.2 15.6z',
  edit: 'M3 5V3.5h9V5M7.5 3.5v11M5.5 14.5h3|M11 16.5l.6-2.6 4.6-4.6 2 2-4.6 4.6z',
  text: 'M3.5 5V3.5h9V5M8 3.5v13M6 16.5h4|M15.5 11v6M12.5 14h6',
  picture: 'M2.5 4h15v12h-15z|M2.5 13.5l4.5-4 3.5 3 2.5-2 4.5 3.5M13 7.2v.1',
  comment: 'M3 4h14v9.5h-7L6 17v-3.5H3z|M6.5 7.5h7M6.5 10h4.5',
  sign: 'M2.5 16.5h15|M4 13c2.5-1 6-8 4.5-9.5S5 8 6.5 11.5s3-2 4-2 .2 2.5 1.5 2.5 1.700-1.800 4.5-1.800',
  redact: 'M2.5 4h15M2.5 16h15M2.5 8h3M14.5 12h3|M7.5 6.800h10v2.400h-10zM2.5 10.800h9.5v2.400H2.5z',
  pages: 'M3 3h5.5v6H3zM11.5 11.5H17v5.5h-5.5z|M11.5 3H17v6h-5.5zM3 11.5h5.5v5.5H3z',
  find: 'M8.5 3a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM12.5 12.5L17 17',
  sidebar: 'M2.5 3.5h15v13h-15zM7.5 3.5v13M4.5 6.5h1M4.5 9h1',
  more: 'M4.5 10h.1M10 10h.1M15.5 10h.1',
  hand: 'M6.5 10V5a1.200 1.200 0 0 1 2.400 0v4V3.700a1.200 1.200 0 0 1 2.400 0V9 4.700a1.200 1.200 0 0 1 2.400 0V11|M13.700 8a1.200 1.200 0 0 1 2.400 0v4.5c0 3-2 5-5 5-2.5 0-3.600-1-5-3.200l-2-3.300c-.7-1.300 1-2.200 1.800-1.200L6.5 12',
  marquee: 'M3 6V3h3M10 3h3v3M3 10v3h3|M11.5 8a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM14 14l3 3',
  loupe: 'M8.5 3a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM12.5 12.5L17 17|M8.5 6v5M6 8.5h5',
  snapshot: 'M3 6.5V3h3.500M13.500 3H17v3.500M17 13.500V17h-3.500M6.500 17H3v-3.500|M6 8h2l1-1.500h2L12 8h2v5H6zM10 9.700v1.600',
  fitwidth: 'M3 3v14M17 3v14|M5.500 10h9M8 7.500L5.500 10 8 12.500M12 7.500l2.500 2.500-2.500 2.500',
  fitpage: 'M4.500 2.500h11v15h-11z|M10 5.500v9M7.800 7.500L10 5.300l2.200 2.200M7.800 12.500L10 14.700l2.200-2.200',
  onepage: 'M5 2.500h10v15H5z|M7.500 6.500h5M7.500 9.500h5',
  scrolled: 'M5 1.500v5h10v-5M5 18.500V10h10v8.500|M7.500 13h5M7.500 3.800h5',
  twopages: 'M2.500 4h7v12h-7z|M10.500 4h7v12h-7z',
  cover: 'M10.500 2.500h6v6.500h-6zM3.500 11h6v6.500h-6z|M10.500 11h6v6.500h-6z',
  shade: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14z|M10 3v14M10 6.500h3.800M10 10h7M10 13.500h3.800',
  ruler: 'M2.500 7h15v6.500h-15z|M5.500 7v2.500M8.500 7v3.500M11.500 7v2.500M14.500 7v3.500',
  thinlines: 'M3 4.500h14M3 8h14|M3 12h14v4H3z',
  gridlines: 'M3 3h14v14H3z|M7.700 3v14M12.300 3v14M3 7.700h14M3 12.300h14',
  autoscroll: 'M5 2.500h10v15H5z|M10 5.500v8M7.500 11l2.500 2.700 2.500-2.700',
  present: 'M2.500 3.500h15v10h-15zM10 13.500v3M7 17h6|M8.500 6.300l4 2.200-4 2.200z',
  viewback: 'M10 3a7 7 0 1 1-7 7|M3 4.500V10h5.500M10 6.500V10l2.500 2',
  viewforward: 'M10 3a7 7 0 1 0 7 7|M17 4.500V10h-5.500M10 6.500V10l-2.500 2',
  snapgrid: 'M3 7h14M3 13h14M7 3v14M13 3v14|M7 7m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0',
  guides: 'M4 4h12v12H4z|M2 8h16M12 2v16',
  flag: 'M5 17.500V3|M5 4h10l-2.500 3.500L15 11H5',
  tag: 'M3 3h6.500l7.500 7.500-6.500 6.500L3 9.500z|M6.500 6.500h.010',
  findfiles: 'M3 6V4h5l1.500 2H17v3M3 6v10h6|M13.500 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6M15.700 14.200 18 16.500',
  fitseen: 'M3 3h14v14H3z|M6.500 8h7M6.500 10.500h7M6.500 13h4',
  layers: 'M3 6.500L10 3l7 3.500L10 10zM3 13.500L10 17l7-3.500|M3 10l7 3.500L17 10',
  eye: 'M2 10c2-3.500 4.700-5 8-5s6 1.500 8 5c-2 3.500-4.700 5-8 5s-6-1.500-8-5z|M10 7.800a2.200 2.200 0 1 1 0 4.400a2.200 2.200 0 1 1 0-4.400z',
  'eye-off': 'M4 8c1.700-2 3.700-3 6-3c3.300 0 6 1.500 8 5c-.8 1.400-1.700 2.500-2.800 3.300M12.500 14.700C8 16 4.400 14.300 2 10|M4 3l12 14',
  settings: 'M3 5h7M14 5h3M3 10h2M9 10h8M3 15h8M15 15h2|M12 3a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 13a2 2 0 1 0 0 4 2 2 0 0 0 0-4z',
  theme: 'M10 6.500a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7z|M10 2v2M10 16v2M2 10h2M16 10h2M4.300 4.300l1.400 1.400M14.300 14.300l1.400 1.400M15.700 4.300l-1.400 1.400M5.700 14.300l-1.400 1.400',
  mail: 'M2.500 4.500h15v11h-15z|M2.500 5.500l7.500 5.500 7.500-5.500',
  space: 'M10 2.500a7.500 7.500 0 1 0 7.500 7.500H10z|M12.500 2.900a7.500 7.500 0 0 1 4.600 4.600h-4.600z',
  portfolio: 'M2.500 16V5h5l1.500 2h8.500v9z|M6 10.500h8M6 13h5',
  filelist: 'M3 3.500h14v13H3z|M6 7.500h2M10 7.500h4M6 10.500h2M10 10.500h4M6 13.500h2M10 13.500h4',
  webpdf: 'M9 16.500a7 7 0 1 1 7-7M2.500 9.500h13M9 2.500c-4 4.500-4 9.500 0 14M9 2.500c2 2 3 4.500 3 7|M12 14.500l2.500 2.500 3-3M14.500 11.500V17',
  printfiles: 'M6 6V2.500h11v7M3 9.500h11V15H3z|M5.500 12.500h6v5h-6z',
  print: 'M5.500 7V3h9v4M5.500 13.500h-3V7h15v6.500h-3|M5.500 11.500h9V17h-9z',
  first: 'M14.500 5l-5 5 5 5M6 5v10', last: 'M5.500 5l5 5-5 5M14 5v10', back: 'M12.500 5l-5 5 5 5', forward: 'M7.500 5l5 5-5 5',
  txt: 'M5 2.500h7l3.500 3.500v11.500H5zM12 2.500V6h3.500|M8 10h4.500M10.200 10v4.500',
  pages2picture: 'M4 2.500h8l3 3V8M4 2.500v13h3|M8.500 10h9v7.500h-9zM8.500 15.500l2.500-2 2 1.500 1.500-1 3 2',
  pictures2pdf: 'M2.500 3h9v7.500h-9zM2.500 8.500l2.500-2 2 1.500 1.500-1 3 2|M8.500 12.500V17.500h9v-9h-4',
  'left-fold': 'M12 6l-4 4 4 4z', 'right-fold': 'M8 6l4 4-4 4z',
  start: 'M3 9.500l7-6 7 6M5 8.500V16.500h10V8.500|M8.300 16.500v-4.500h3.400v4.500',
  bookmark: 'M5.500 3h9v14L10 13.300 5.500 17z',
  attach: 'M14.500 8.500l-5.700 5.700a2.300 2.300 0 0 1-3.300-3.300l6.300-6.300a3.400 3.400 0 0 1 4.800 4.800L10 16',
  keyboard: 'M2.500 5h15v10h-15z|M5.500 8h.1M8.500 8h.1M11.500 8h.1M14.500 8h.1M6.500 12h7',
  info: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14z|M10 9.300V13.500M10 6.700v.1',
  watermark: 'M4 2.500h12v15H4z|M6.500 13l7-6M7 9.300l1.800 1.800M10.800 6.300l1.800 1.800',
  header: 'M4 2.500h12v15H4z|M6.500 5h7M8.500 15h3',
  bates: 'M4 2.500h12v15H4zM6.500 5.500h7M6.500 8h5|M8 12.500l1-.7v3.700M11 12.300h2.200l-2.200 3.200h2.400',
  background: 'M4 2.500h12v15H4z|M4 9l5-6.500M4 14.500L13 2.500M6 17.500L16 5M11 17.500l5-6.300',
  crop: 'M5.500 2v12.500H18M2 5.500h12.500V18|M8 12l4-4',
  resize: 'M3 3h9v11H3z|M12 7h5v10H8v-3M9.500 11.500l-4-5M5.500 9V6.500H8',
  split: 'M4 2.500h12V8M4 2.500V8M4 12v5.500h12V12|M2 10h2.500M7 10h2M11.500 10h2M16 10h2',
  duplicate: 'M3 3h8v10H3z|M8.500 13v4H17V6.500h-6M12.800 9.500v4.500M10.800 11.800h4',
  swapfile: 'M3 3h7v9H3z|M10 17.500h7v-9h-4M13.500 5.500c2 0 3-1 3-3M15 4l1.500-1.700L18 4M3.500 14c0 2 1 3.200 3.500 3.200',
  swap: 'M2.500 5.500h5v9h-5zM12.500 5.500h5v9h-5z|M8.500 3h4M11 1.500L12.700 3 11 4.500M11.500 17h-4M9 15.500L7.300 17 9 18.500',
  reverse: 'M3 4h7M3 8h7M3 12h7M3 16h7|M14.500 16V4.500M12 7l2.500-2.700L17 7',
  interleave: 'M3 3h6v3.500H3zM3 10h6v3.500H3z|M11 6.500h6V10h-6zM11 13.500h6V17h-6z',
  flatten: 'M3 13.500l7-3 7 3-7 3.500z|M10 2v6M7.500 5.800L10 8.300l2.500-2.500',
  unmark: 'M4 2.500h12v7M4 2.500v15h6M6.500 5h7|M12.500 12.500l5 5M17.500 12.500l-5 5',
  pagepictures: 'M4 2.500h8l3 3V8M4 2.500v13h3|M8.500 10h9v7.500h-9zM8.500 15.500l2.500-2 2 1.500 1.500-1 3 2',
  allpictures: 'M5.500 3h12v9.500h-12zM5.500 10.500l3.500-3 3 2.300 1.800-1.300 3.700 2.500|M2.500 6v10.500h12',
  smaller: 'M7 7H3M7 7V3M13 7h4M13 7V3M7 13H3M7 13v4M13 13h4M13 13v4|M8.500 8.500h3v3h-3z',
  batch: 'M3 3h7v4H3zM3 8.500h7v3H3zM3 13h7v4H3z|M12.500 5l5 5-5 5z',
  cleanup: 'M5 2.500h7l3.500 3.500V9M5 2.500v15h4M7.500 7h3M7.500 10h2|M13.500 10.500a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM15.700 15.700L18 18',
  count: 'M4 2.500h12v15H4z|M6.500 6l1 3.500 1.200-3 1.200 3 1-3.500M6.500 13h1.500M10 13h3.500',
  tools: 'M10 5.5h7M10 14.5h7M10 10h7|M3 3.5h4v4H3zM3 12.5h4v4H3zM3.500 10h3',
  recognise: 'M3 6V3h3M14 3h3v3M17 14v3h-3M6 17H3v-3|M7 13.5l3-7 3 7M8.200 11h3.600',
  quickread: 'M3 6V3h3M14 3h3v3M6 17H3v-3|M12 5.5l-4.5 6h3.500L9.500 16l5.500-6.500h-3.500z',
  words: 'M3 4.500h14M3 8.500h5M3 12.500h4|M9.500 12.500l2.500 2.500 5.500-6.500',
  toword: 'M12.500 3H4v14h8.500|M2.500 6.500l1.300 6 1.700-5 1.700 5 1.300-6M12 10h6M15.500 7.500L18 10l-2.500 2.500',
  toexcel: 'M12.500 3H3v14h9.500M3 7.700h8M3 12.300h8M7 3v14|M12.500 10H18M15.500 7.500L18 10l-2.500 2.500',
  toslides: 'M12.500 4H2.500v10h10M7.500 14v3M4.500 17h6|M5.500 11V8M8 11V6.500M12.500 9H18M15.500 6.500L18 9l-2.500 2.500',
  tohtml: 'M2.500 3.500h15v13h-15zM2.500 7h15|M8 9.500l-2.300 2.300L8 14M12 9.500l2.300 2.300L12 14',
  toxml: 'M2.500 5h15v10h-15z|M7.500 8l-2 2 2 2|M12.500 8l2 2-2 2|M10.800 7.500l-1.600 5',
  tomarkdown: 'M2.500 5h15v10h-15z|M5 12.500v-5l2 2.300 2-2.300v5M13.500 7.500v4.500M11.700 10.500l1.800 1.900 1.800-1.900',
  tortf: 'M5 2.500h7l3.500 3.500v11.500H5zM12 2.500V6h3.500|M7.500 14.500l2.500-6 2.500 6M8.300 12.500h3.400',
  fromfiles: 'M3 2.500h5l2 2V9H3zM3 11h5l2 2v4.500H3z|M11.500 10H18M15.500 7.500L18 10l-2.500 2.500',
  clipboard: 'M7 4H4.500v13.500h11V4H13M7 2.500h6v3H7z|M10 8.500v5.500M7.700 11.700L10 14l2.300-2.300',
  template: 'M4 2.500h12v15H4z|M6.500 6h7M6.500 9h7M6.500 12h7M6.500 15h7',
  checkfile: 'M4.500 2.500h11V9M4.500 2.500v15H9M7 6h6M7 9h3.500|M11 14.500l2.300 2.500 4.700-5.500',
  archive: 'M3 3.500h14v4H3zM4 7.500h12v9H4z|M8 10.500h4',
  toofd: 'M5 3h7l3 3v3.500M5 3v14h3|M7.500 7.500h3|M13.500 11a3 3 0 1 0 0 6a3 3 0 0 0 0-6z',
  standard: 'M5 2.500h10v15H5z|M7.500 6l1 1 1.800-2M12 6h.800M7.500 10l1 1 1.800-2M12 10h.800M7.500 14l1 1 1.800-2M12 14h.800',
  warn: 'M10 3l7.500 13.500h-15zM10 8v4.500M10 14.500v.1',
  close: 'M5.5 5.5l9 9M14.5 5.5l-9 9',
  model3d: 'M10 2.500l6.500 3.700v7.600L10 17.500l-6.500-3.700V6.200z|M3.500 6.200L10 10l6.500-3.800M10 10v7.500',
  turn3d: 'M10 6.500l3.500 2v4l-3.500 2-3.500-2v-4z|M4 5.500a7.500 7.500 0 0 1 12 0M16.300 2.500v3.200h-3.200M16 14.500a7.500 7.500 0 0 1-12 0M3.700 17.500v-3.200h3.200',
  move3d: 'M10 3v14M3 10h14|M8 5l2-2 2 2M8 15l2 2 2-2M5 8l-2 2 2 2M15 8l2 2-2 2',
  reset3d: 'M10 7.500l2.500 1.400v2.900L10 13.200l-2.500-1.400V8.900z|M4.500 4v4h4M4.800 8A6.500 6.500 0 1 1 3.600 11.500',
  plus: 'M10 4v12M4 10h12',
  minus: 'M4 10h12',
  up: 'M5 12.5l5-5 5 5',
  down: 'M5 7.5l5 5 5-5',
  highlight: 'M4 13l7-8.5 4 3.5-7 8H4.5zM3 18h14',
  underline: 'M6 3.5v6a4 4 0 0 0 8 0v-6M4.5 17h11',
  strikeout: 'M14 5.5C13 3 6.5 2.800 6.5 6.5c0 4 8 2 8 6.5 0 3.800-7.5 4-8.800.8M3 10h14',
  note: 'M4 3.5h12v9l-4 4H4zM12 16.5v-4h4M7 7h6M7 10h3.5',
  pen: 'M3.5 16.5l1-4L14 3l3 3-9.5 9.5zM12 5l3 3',
  line: 'M4 16L16 4',
  arrow: 'M4 16L16 4M9 4h7v7',
  square: 'M3.5 5h13v10h-13z',
  circle: 'M10 4.5c4.200 0 7 2.5 7 5.5s-2.800 5.5-7 5.5S3 13 3 10s2.800-5.5 7-5.5z',
  cut: 'M5.500 3l8 10.500M14.500 3l-8 10.500M5 13a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM15 13a2 2 0 1 0 0 4 2 2 0 0 0 0-4z',
  paste: 'M7 4H4v13h12V4h-3|M7 2.500h6v3H7z',
  pasteplace: 'M7 4H4v13h12V4h-3|M7 2.500h6v3H7z|M10 8.500v5M7.500 11h5',
  copy: 'M7 7h9.5v9.5H7zM13 7V3.5H3.5V13H7',
  trash: 'M3.5 5.5h13M8 5.5v-2h4v2M5 5.5l.8 11h8.400l.8-11M8.5 8.5v5M11.5 8.5v5',
  'split-view': 'M3 3.5h14v13H3z|M10 3.5v13',
  effect: 'M3 4h9v12H3z|M12 6h5v8h-5M14 8.5l1.500 1.500-1.500 1.500',
  left: 'M4 4v4h4M4.300 8A6.5 6.5 0 1 1 3.5 11',
  right: 'M16 4v4h-4M15.700 8A6.5 6.5 0 1 0 16.5 11',
  blank: 'M5 2.5h7l3.5 3.5v11.5H5zM12 2.5V6h3.5M10.200 9v5M7.700 11.5h5',
  file: 'M5 2.5h7l3.5 3.5v11.5H5zM12 2.5V6h3.5',
  insert: 'M3 3h8v5M3 3v14h5M10 10h7v7h-7zM13.5 11.700v3.600M11.700 13.5h3.600',
  extract: 'M4 3h7v5M4 3v14h7v-4M9 10.5h8M14 7.5l3 3-3 3',
  combine: 'M3 3h7v9H3z|M7 12v5h10V7h-7',
  lock: 'M4.5 9h11v8h-11z|M7 9V6.5a3 3 0 0 1 6 0V9M10 12v2',
  check: 'M4 10.5l4 4 8-9',
  // Forms
  fieldText: 'M2.5 6h15v8h-15z|M5.5 8.2v3.6',
  fieldDate: 'M3 4.5h14V17H3z|M3 8.500h14M6.500 2.700v3M13.500 2.700v3M12 12.700h2',
  fieldTick: 'M4 4h12v12H4z|M7 10l2.300 2.300L13.200 7.500',
  fieldRadio: 'M10 3.500a6.500 6.500 0 1 0 0 13 6.500 6.500 0 0 0 0-13z|M10 8.300a1.700 1.700 0 1 0 0 3.400 1.700 1.700 0 0 0 0-3.400z',
  fieldCombo: 'M2.500 6h15v8h-15z|M12.500 6v8M13.900 9.300l1.200 1.300 1.200-1.300',
  fieldList: 'M3 3.500h14v13H3z|M6 7h8M6 10h8M6 13h5',
  fieldSign: 'M2.500 15.500h15|M4 12.500c3-1 5.500-7.500 4-8.500S5.500 8 7 10.500s3.500-2 4.500-1.700 0 2.200 1.500 2.200 1.500-1 3-1',
  fieldButton: 'M4.500 6h11a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z|M7 10h6',
  fieldBarcode: 'M3 4v12M5.500 4v12M9 4v12M11 4v12M14 4v12M17 4v12',
  formFilling: 'M2.500 5.500h15v9h-15zM5.500 8v4M8.500 10h6',
  formScripts: 'M5 2.5h7l3 3v12H5zM12 2.5v3h3|M8.500 9l-2 2 2 2M11.500 9l2 2-2 2',
  fieldPicture: 'M3 3h2.500M8.500 3h3M14.500 3H17v2.500M17 8.500v3M17 14.500V17h-2.500M11.500 17h-3M5.500 17H3v-2.500M3 11.500v-3M3 5.500V3|M6 13l3-3.500 2 2 1.500-1.500 2 3z',
  formDesign: 'M2.500 3.500h9M2.500 7h15v4.500M2.500 7v6h6|M10.500 17l.6-2.500 4.600-4.600 1.900 1.900-4.600 4.600z',
  formFind: 'M2.500 4h12M2.500 8h5M2.500 12h4|M11.700 7.500a3.700 3.700 0 1 0 0 7.400 3.700 3.700 0 0 0 0-7.400zM14.400 13.900L17.500 17',
  formOrder: 'M3 3.500h5v4H3zM12 3.500h5v4h-5zM3 12.500h5v4H3z|M8 5.500h4M14.500 7.500v2.500h-9v2.500M12 14.500h5M15 12.500l2 2-2 2',
  formTips: 'M2.500 13h9v4h-9z|M6 3h11v6.500h-5L9.500 12V9.500H6zM9 6.300h5',
  formRequired: 'M2.500 11h11v5h-11z|M15 3v6M12.400 4.500l5.200 3M17.600 4.500l-5.200 3',
  formRepeat: 'M3 3h8v11H3zM5.500 6.500h3M5.500 9.500h3M13.500 6H17v11H8|M14.200 9.700v3.600M12.400 11.500H16',
  formImport: 'M3 9V3h14v14H3v-3M13 7h1.500M13 11.500h1.500|M1.500 11.500H11M8.300 8.800l2.700 2.700-2.700 2.700',
  formExport: 'M13 8V3H3v14h10v-4M5.500 6.500h4M5.500 14h3|M7.500 10.500h10M14.800 7.800l2.700 2.700-2.700 2.700',
  formTable: 'M2.500 3h6v5h-6zM11.500 3h6v5h-6zM10 8.500v2|M3 11h14v6.500H3zM3 14.200h14M8 11v6.500',
  formReset: 'M2.500 12.500h15v4.500h-15z|M6.500 2.500v3.500H10M7 5.700A4 4 0 1 1 9 10',
  access: 'M10 2.500a7.500 7.500 0 1 0 0 15 7.500 7.500 0 0 0 0-15z|M10 5.600v.1M6.300 8.200c2.500.8 4.900.8 7.400 0M10 8.800v2.700M10 11.500l-2 3.500M10 11.500l2 3.500',
  accessPicture: 'M2.500 3h11v8.500h-11zM2.500 9.500l3-2.700 2.300 2 2-1.600 3.700 2.800|M6.500 14.500h11M6.500 17h7',
  accessSetup: 'M3 5h2M3 10h2M3 15h2M8 5h9M8 10h9M8 15h5',
  accessTable: 'M3 4h14v12H3zM3 8h14M8 8v8M12.500 8v8|M5 6h2.500M10 6h1M14 6h1',
  accessTag: 'M10.500 3H17v6.500l-7.500 7.500L3 10.500z|M13.800 6.100v.1M7.300 10.300l2.500 2.500M9.500 8.100l2.500 2.500',
  accessOrder: 'M8 4h9M8 8h9M8 12h6M8 16h8|M3.500 3v13M1.700 14.200l1.800 2 1.800-2',
  certificate: 'M8 14H2.5V3.5h15V9M5.500 6.500h9M5.500 9.500h4M13.500 9.500a2.700 2.700 0 1 0 0 5.400 2.700 2.700 0 0 0 0-5.400zM12 14.600V18l1.500-1 1.500 1v-3.400',
  rosette: 'M10 2.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM7 11.700L5.500 17.500 10 15.200l4.500 2.300-1.500-5.800M7.800 7.500l1.600 1.600 2.900-3.200',
  lasting: 'M10 2.500a7 7 0 1 0 6.900 8.300M10 6v4.500l3 1.700|M12.500 5.500l2 2 4-4.500',
  looks: 'M2.500 3h12v5.500h-12zM5.500 11.500h12V17h-12z|M4.500 6.500c1.500-2 2 1 3.500-.5s1.500.5 3 0M7.500 14.800c1.500-2 2 1 3.500-.5s1.500.5 3 0',
  trustplace: 'M2.500 15.500v-11h5l1.500 2h8.500v3M2.500 15.500h6|M11 14.500l2.200 2.200 4.800-5',
  keyset: 'M6 6.500a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM9 9.500h8.500M15 9.500V12|M6 3.500h11.500M6 16.500h11.500',
  verify: 'M3 13.500c2-1 4.500-6.500 3.300-7.700S3.800 9 5 11.500s2.800-1 3.800-1M3 17h6M11 14.500l2.500 2.500 4.500-6',
  idcard: 'M2.500 4.500h15v11h-15zM7 7.200a1.600 1.600 0 1 0 0 3.200 1.600 1.600 0 0 0 0-3.200zM4.500 13.200c.4-1.500 4.600-1.500 5 0M12 8h3.500M12 11h3.500',
  clock: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM10 6v4.300l2.800 1.700',
  key: 'M6.500 6.500a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7zM10 10h7.500v3M14.500 10v2.300M6.500 9.900v.1',
  private: 'M8 3a2.600 2.600 0 1 0 0 5.200A2.600 2.600 0 0 0 8 3zM2.500 16.500c0-3.300 2.200-5.300 5.500-5.300M13 10.200a2.900 2.900 0 1 0 0 5.800 2.900 2.900 0 0 0 0-5.800zM15.200 15.300l2.300 2.200',
  blackpage: 'M4.500 2.500h11v15h-11zM7 5.500h6M7 7.200h6M7 8.900h6M7 10.600h6M7 12.300h6M7 14h6',
  envelope: 'M2.500 5h15v6M2.500 5v10H9M2.500 5.500L10 11l7.500-5.500M14.500 11.500a2 2 0 0 0-2 2V15h4v-1.500a2 2 0 0 0-2-2zM11.500 15h6v3h-6z',
  shield: 'M10 2.500l6.500 2.300v4.700c0 4-2.600 6.700-6.500 8-3.900-1.300-6.500-4-6.500-8V4.800zM10 6.500v4M10 13.200v.1',
  link: 'M8.500 11.500l3-3M9.500 6.500L11.800 4.200a2.800 2.800 0 0 1 4 4L13.500 10.500|M10.500 13.500l-2.300 2.300a2.800 2.800 0 0 1-4-4L6.500 9.500',
  unlink: 'M9.500 6.500L11.800 4.200a2.800 2.800 0 0 1 4 4L13.500 10.500M10.500 13.500l-2.300 2.300a2.800 2.800 0 0 1-4-4L6.500 9.500|M3 3l3 3M14 14l3 3',
  weblink: 'M10 2.500a7.500 7.500 0 1 0 0 15 7.500 7.500 0 0 0 0-15z|M2.500 10h15M10 2.500c-4.500 4.500-4.500 10.500 0 15M10 2.500c4.500 4.500 4.500 10.500 0 15',
  article: 'M3 3h5.500v8H3zM11.500 9H17v8h-5.500z|M8.500 6h5.500v1M12.500 5.500L14 7.200l1.500-1.700M5.700 11v3h4M8.200 12.500L9.700 14l-1.500 1.500',
  media: 'M2.500 4h15v12h-15zM5.500 4v12M14.500 4v12|M8.500 7.700l3.800 2.300-3.800 2.300z',
  frame: 'M3 4h14v12H3z|M6.500 7.500h7v5h-7z',
  lettersup: 'M2.500 15.500L6.500 5l4 10.500M4 11.800h5|M13 8h5M15.500 5.500v5',
  lettersdown: 'M2.500 15.500L6.500 5l4 10.500M4 11.800h5|M13 8h5',
  crossref: 'M3 3h8.500v14H3zM5.500 6h3.500|M7 11.500h10M14 8.500l3 3-3 3',
  list: 'M7.500 5h9.500M7.500 10h9.500M7.500 15h9.500|M3.500 5h.1M3.500 10h.1M3.500 15h.1',
  headings: 'M3.500 4v7M8.500 4v7M3.500 7.500h5|M12 5.500h5M12 9.500h5M3.500 14h13.500M3.500 17h9',
  unfold: 'M5 8l5-4.500L15 8M5 12l5 4.500 5-4.500', fold: 'M5 3.500L10 8l5-4.500M5 16.500L10 12l5 4.500',
  pin: 'M4 2.500h8l3.500 3.500v5M4 2.500v15h5|M15.500 11.500c-2 0-3.300 1.300-3.300 3 0 1.500 3.300 4 3.300 4s3.300-2.500 3.300-4c0-1.700-1.300-3-3.300-3z',
  warning: 'M10 3l7.500 13.500h-15z|M10 8v4M10 14.300v.1',
  stamp: 'M7.500 9.500C7.500 7.500 6.500 7 6.500 5a3.500 3.500 0 0 1 7 0c0 2-1 2.500-1 4.500M3.500 9.500h13v4h-13z|M4.500 17h11',
  tick: 'M3 3h14v14H3z|M6 10.300l2.800 2.800 5.200-6',
  textbox: 'M2.500 4h15v12h-15z|M7 7.500h6M10 7.500v5.500',
  callout: 'M7.500 2.500h10v8h-10z|M7.500 8.500L2.500 17M2.500 13.300V17l3.300-1.800M10 5.500h5M10 7.800h3',
  cloud: 'M6 15.500a3 3 0 0 1-1-5.800 2.800 2.800 0 0 1 3-3.900 3.500 3.500 0 0 1 6.200 1.500 3 3 0 0 1 .8 5.900 2.700 2.700 0 0 1-4.300 1.500A3.500 3.500 0 0 1 6 15.500z',
  squiggly: 'M6 3v5a4 4 0 0 0 8 0V3|M3 16c1.200-2.200 2.300-2.200 3.500 0s2.300 2.200 3.500 0 2.300-2.200 3.500 0 2.300 2.200 3.500 0',
  replace: 'M2.500 6.500h9M4 4.500h6M4 8.500h6|M12.500 17l2.500-4 2.500 4M5 12.500v4h4.500M7.700 14.700l1.800 1.800-1.800 1.800',
  caret: 'M3 5h4.500M12.500 5H17M3 8.500h4.500M12.500 8.500H17|M6 16.500l4-7.500 4 7.500',
  area: 'M3 6V3h3M14 3h3v3M17 14v3h-3M6 17H3v-3|M6 6h8v8H6z',
  eraser: 'M8 16.500l-4.500-4.500 8-8 5.500 5.500-7 7zM7.500 8l5.500 5.500|M8 16.500h9',
  distance: 'M3 5.500v9M17 5.500v9|M3 10h14M5.500 7.500L3 10l2.500 2.500M14.500 7.500L17 10l-2.500 2.500',
  pathlength: 'M3 16h.1M7.500 6h.1M12.500 12h.1M17 4h.1|M3 16L7.500 6l5 6L17 4',
  surface: 'M4 4h12v12H4z|M4 10l6-6M4 16L16 4M10 16l6-6',
  scale: 'M3 16.500h14V3.500z|M12.500 13.500v-4l-4 4z',
  report: 'M5 2.500h7l3.500 3.500v11.500H5zM12 2.500V6h3.500|M7.500 9.500h.1M9.500 9.500H13M7.500 12h.1M9.500 12H13M7.500 14.500h.1M9.500 14.500H13',
  export: 'M9 4H3v10h2.500v3L9 14h8v-3.500|M12 8.500l5-5M13 3h4.500v4.500',
  import: 'M9 4H3v10h2.500v3L9 14h8v-3.500|M17 3.500l-5 5M16.500 8.500H12V4',
  compare: 'M2.500 3h6.500v14H2.500zM11 3h6.500v14H11z|M4.500 7h2.500M4.500 10h2.500M13 7h2.500M13 13h2.500',
  speak: 'M3 7.500h3l4-3.500v12l-4-3.500H3z|M12.500 7.500a3.500 3.500 0 0 1 0 5M14.500 5a7 7 0 0 1 0 10',
  play: 'M6.500 4l9 6-9 6z', pause: 'M7 4.500v11M13 4.500v11', stop: 'M5.500 5.500h9v9h-9z',
  person: 'M10 3.500a3 3 0 1 0 0 6 3 3 0 0 0 0-6z|M4 17c0-3.200 2.500-5 6-5s6 1.800 6 5',
  keep: 'M6.500 2.500h7M8 2.500v5l-2.500 3.500h9L12 7.500v-5|M10 11v6.500',
  send: 'M3 4l14 6-14 6 2-6zM5 10h6', sort: 'M4 5h12M4 10h8M4 15h4',
  alignleft: 'M3 4h14M3 12h14|M3 8h9M3 16h9',
  aligncenter: 'M3 4h14M3 12h14|M5.500 8h9M5.500 16h9',
  alignright: 'M3 4h14M3 12h14|M8 8h9M8 16h9',
  alignboth: 'M3 4h14M3 12h14|M3 8h14M3 16h14',
  ltr: 'M3 4h14M3 8h9|M3 14h13M13 11l3 3-3 3',
  rtl: 'M3 4h14M8 8h9|M17 14H4M7 11l-3 3 3 3',
  bullets: 'M8 5h9M8 10h9M8 15h9|M4 5h.1M4 10h.1M4 15h.1',
  numbers: 'M8 5h9M8 10h9M8 15h9|M3.300 4l1.200-.8v3.600M3 9h2l-2 2.800h2M3 13.500h2l-1 1.300c1.500 0 1.200 2-.1 2-.5 0-.9-.2-1-.5',
  indent: 'M3 4h14M10 8h7M10 12h7M3 16h14|M3 7.500l3.500 2.500L3 12.500z',
  outdent: 'M3 4h14M10 8h7M10 12h7M3 16h14|M6.500 7.500L3 10l3.500 2.500z',
  bold: 'M6 3.500h5a3.200 3.200 0 0 1 0 6.400H6zM6 9.900h6a3.300 3.300 0 0 1 0 6.600H6zM7.200 3.500v13',
  italic: 'M8.500 3.500h6M5.500 16.500h6M11.800 3.500l-3.600 13',
  raised: 'M3 7l7 9M10 7l-7 9|M13 4.500c.3-2 3.500-1.800 3.200.2-.2 1.300-2.300 2-3.200 3.800h3.500',
  lowered: 'M3 3.500l7 9M10 3.500l-7 9|M13 12.500c.3-2 3.500-1.800 3.200.2-.2 1.300-2.300 2-3.200 3.800h3.500',
  smallertext: 'M4 15.500l4-10 4 10M5.400 12h5.200|M14 9l2 2.200L18 9',
  largertext: 'M2.500 16.500L7.500 4l5 12.500M4.300 12h6.400|M14 8.200L16 6l2 2.200',
  tofront: 'M3 3h8v3M3 3v8h3|M7.500 7.500h9.500v9.500H7.500z',
  stepup: 'M3 8h9v9H3z|M15.500 13V3.500M12.500 6.500l3-3 3 3',
  stepdown: 'M3 3h9v9H3z|M15.500 7v9.500M12.500 13.500l3 3 3-3',
  toback: 'M7.500 7.500h9.500v9.500H7.500z|M3 3h8v3M3 3v8h3',
  mirror: 'M10 2.500v15|M8 5.500v9H2.500zM12 5.500v9h5.500z',
  flip: 'M2.500 10h15|M5.500 8h9V2.500zM5.500 12h9v5.500z',
  alignl: 'M3.500 2.500v15|M6 5h10v3.500H6zM6 11.500h6V15H6z',
  alignc: 'M10 2.500V5M10 8.500v3M10 15v2.500|M5 5h10v3.500H5zM7 11.500h6V15H7z',
  alignr: 'M16.500 2.500v15|M4 5h10v3.500H4zM8 11.500h6V15H8z',
  alignt: 'M2.500 3.500h15|M5 6h3.500v10H5zM11.500 6H15v6h-3.500z',
  alignm: 'M2.500 10H5M8.500 10h3M15 10h2.500|M5 5h3.500v10H5zM11.500 7H15v6h-3.500z',
  alignb: 'M2.500 16.500h15|M5 4h3.500v10H5zM11.500 8H15v6h-3.500z',
  centerpage: 'M4 2.500h12v15H4z|M7.500 8h5v4h-5zM10 5v1.500M10 13.500V15',
  spreadx: 'M3 3v14M17 3v14|M8 5.500h4v9H8z',
  spready: 'M3 3h14M3 17h14|M5.500 8h9v4h-9z',
  cutbox: 'M3 3h14v5.500H3z|M3 12h14v5H3zM2 10.200h2M7 10.200h2M11.500 10.200h2M16 10.200h2',
  joinbox: 'M3 3h14v14H3z|M6 7h8M6 10h8M6 13h5',
  linkbox: 'M3 3h14v14H3z|M6 6h8M6 8.500h5M6 12h8M6 14.500h5',
  arrowstart: 'M4 16L16 4M4 9v7h7',
  shapes: 'M3 3h7.500v7.500H3z|M13 9a4 4 0 1 1 0 8 4 4 0 1 1 0-8z',
  shading: 'M3 3h14v14H3z|M6.500 3v14M9.500 3v14M12 3v14M14 3v14M15.500 3v14',
  everything: 'M3 3h6v6H3zM11 11h6v6h-6z|M11 6h6M14 3v6M3 14h6M6 11v6',
  insertmenu: 'M4 2.500h8l4 4v11H4z|M10 8v6M7 11h6',
  weblinks: 'M10 3a7 7 0 1 1 0 14 7 7 0 1 1 0-14z|M3 10h14M10 3c-4 4.500-4 9.500 0 14M10 3c4 4.500 4 9.500 0 14',
  edittext: 'M3 5V3.500h9V5M7.500 3.500v13M5.500 16.500h4|M15 6v10M13.500 5.500c1 0 1.500.5 1.500 1 0-.5.5-1 1.500-1M13.500 16.500c1 0 1.500-.5 1.500-1 0 .5.5 1 1.500 1',
  editobjects: 'M3 3h7v7H3z|M9 9l8 3.200-3.300 1.500L12.200 17z',
  editjoin: 'M3 3h9v5H3zM8 12h9v5H8z|M5 8v6.500h3M15 12V5.500h-3',
  unlinkbox: 'M3 3h14v5.500H3zM3 11.500h14V17H3z|M6 5.700h8M6 14.300h5',
  blend: 'M3 3h14v14H3z|M6 3v14M8.500 3v14M12 3v14',
  blendround: 'M3 3h14v14H3z|M10 6a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM10 8.500a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3z',
  flowbox: 'M2.500 3h6v14h-6zM11.500 3h6v14h-6z|M4.500 6.500h2M4.500 10h2M13.500 10h2M13.500 13.500h2M6.500 13.500c4 0 3-7 7-7M12 5l1.500 1.500L12 8',
  stopbox: 'M2.500 3h6v14h-6zM11.500 3h6v14h-6z|M4.500 6.500h2M4.500 10h2M4.500 13.500h2M13.500 6.500h2M13.500 10h2M13.500 13.500h2',
  linesbox: 'M3 2.800h14v3.400H3zM3 8.300h14v3.400H3zM3 13.800h14v3.400H3z|M5.500 4.500h7M5.500 10h9M5.500 15.500h5',
  centerx: 'M4 2.500h12v15H4z|M7.500 8h5v4h-5zM5 10h1.200M13.800 10H15',
  centery: 'M4 2.500h12v15H4z|M7.500 8h5v4h-5zM10 4v2.500M10 13.500V16',
  round: 'M10 3.500a6.500 6.500 0 1 1 0 13 6.500 6.500 0 1 1 0-13z',
  clip: 'M3 3h2M8 3h2M13 3h2M17 3v2M17 8v2M17 13v2M17 17h-2M12 17h-2M7 17H5M3 17v-2M3 12v-2M3 7V5|M10 6a4 4 0 1 1 0 8 4 4 0 1 1 0-8z',
  unclip: 'M3 3h14v14H3z|M10 6.500a3.500 3.500 0 0 1 3.500 3.500M10 13.500A3.500 3.500 0 0 1 6.500 10M5.500 14.500l9-9',
  outside: 'M9 4H3.500v12.500H16V11|M11.500 3H17v5.500M17 3l-7.500 7.500',
  rounded: 'M6.500 5h7a3.500 3.500 0 0 1 3.500 3.500v3a3.500 3.500 0 0 1-3.500 3.500h-7A3.500 3.500 0 0 1 3 11.500v-3A3.500 3.500 0 0 1 6.500 5z',
  polygon: 'M10 3l7 5-2.700 8.500H5.700L3 8z',
  polyline: 'M3 15l4.500-8 4 5.500L17 4|M3 15h.1M7.500 7h.1M11.500 12.500h.1M17 4h.1',
  curve: 'M3 14c1.500-9 5-11 6.500-6.500S14 14.500 17 5',
  whiteout: 'M2.500 4.500h15M2.500 15.500h15M2.500 10h2|M6.500 7.500h8.500v5H6.500zM17 10h.5',
  signsend: 'M2.500 14.500h8|M3 11.500c2-.8 4.500-6 3.500-7.300S4 7.500 5.300 9.500s2.700-1 3.500-1|M11 12.500h6M14.500 10l2.500 2.500-2.500 2.500',
  signsent: 'M4 2.500h8l3.500 3.500v5M4 2.500v15h4|M6.500 7h5M6.500 10h4|M10.500 14.500l2.500 2.500 4.500-5',
  assistant: 'M3 4.500h14v9.500H9l-4 3v-3H3z|M10 6.200l.9 2.200 2.200.9-2.200.9-.9 2.200-.9-2.200-2.200-.9 2.200-.9z',
  summary: 'M4 2.500h12v15H4z|M7 6h6M7 9h6M7 12h3',
  explain: 'M7.500 14.500c0-2-2.500-3-2.500-6a5 5 0 0 1 10 0c0 3-2.500 4-2.500 6zM8 17.500h4|M10 14v-4.500M8.300 8.500L10 9.700l1.700-1.200',
  keypoints: 'M8.500 5h8.500M8.500 10h8.500M8.500 15h8.500|M3 5l1.200 1.200L6.300 4M3 10l1.200 1.200L6.300 9M3 15l1.200 1.200L6.300 14',
  reword: 'M3 5h9M3 9h6M3 13h4|M9.500 16.500l.7-2.700 5.600-5.600 2 2-5.600 5.600z',
  translate: 'M2.500 4.500h9M7 2.500v2M4 11.500c3-1.500 5-4 5.500-7M4.500 7.500c1 2 2.700 3.200 5 4|M10 17.500l3.500-8.500 3.500 8.500M11.200 14.700h4.600',
  quickbar: 'M2.500 5.500h15v9h-15zM5.500 8.500v3M8.500 8.500v3|M13.500 8v4M11.500 10h4',
  contents: 'M3 3h14v14H3z|M6 6.500h8M6 9h5M6 11.500h3.500v3H6zM12 11.500h2v3h-2z',
  options: 'M3 5.500h6M13 5.500h4M3 14.500h2M9 14.500h8|M11 3.500a2 2 0 1 1 0 4 2 2 0 1 1 0-4zM7 12.500a2 2 0 1 1 0 4 2 2 0 1 1 0-4z',
  clouds: 'M5.500 15.500a3.500 3.500 0 0 1-.4-7 5 5 0 0 1 9.600-.7 3.900 3.900 0 0 1-.4 7.700z',
  cloudsave: 'M6 13.500H5a3.300 3.300 0 0 1 0-6.600 5 5 0 0 1 9.600-.7 3.700 3.700 0 0 1 .4 7.300h-1|M10 17V9.500M7 12.200l3-3 3 3',
  spelling: 'M3 11l3.200-8 3.200 8M4 8.500h4.500M12 3v8M12 7.500c0-3 4.500-3 4.500.7s-4.500 3.700-4.500.7|M7 15l2.500 2.500L15 13',

  // Comments: pictures of notes, several at once, copies.
  noteNote: 'M3 3.500h14v13H3z|M6 7.500h8M6 10.500h8M6 13.500h5',
  noteComment: 'M4.500 4h11A1.500 1.500 0 0 1 17 5.500v6a1.500 1.500 0 0 1-1.500 1.500H9.500L6 16.500V13H4.500A1.500 1.500 0 0 1 3 11.500v-6A1.500 1.500 0 0 1 4.500 4z|M6 7.500h8M6 10h5',
  noteHelp: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14z|M7.800 8.200c0-3 4.400-3 4.400 0 0 1.700-2.200 1.900-2.200 3.600M10 14v.1',
  noteKey: 'M7 5a4 4 0 1 0 3.700 5.500H17v3.500M14.500 10.500v2.500|M6.500 9h.1',
  noteInsert: 'M10 4l6.500 12.500L10 13l-6.500 3.500z',
  noteNewParagraph: 'M10 2.500l5.500 7h-11z|M5 17.500v-5l3.500 5v-5M11.500 17.500v-5h2a1.500 1.500 0 0 1 0 3h-2',
  noteParagraph: 'M4 2.500h12v15H4z|M13 6H9a2 2 0 0 0 0 4h1M10 6v8M12.200 6v8',
  noteCheck: 'M3.500 10.500l4.500 5 8.500-11',
  noteCross: 'M4.500 4.500l11 11M15.500 4.500l-11 11',
  noteStar: 'M10 3l2.200 4.800 5.200.6-3.900 3.500 1.100 5.100-4.600-2.600L5.400 17l1.100-5.100L2.600 8.400l5.200-.6z',
  samewidth: 'M3 4h14v4H3zM3 12h14v4H3z|M3 10h14',
  sameheight: 'M4 3h4v14H4zM12 3h4v14h-4z|M10 3v14',
  samesize: 'M3 3h7v6H3zM10 11h7v6h-7z|M13 3h4v4M3 13v4h4',
  group: 'M3 3h2.500M3 3v2.500M17 3h-2.500M17 3v2.500M3 17h2.500M3 17v-2.500M17 17h-2.500M17 17v-2.500|M6 6h5v4H6zM9.500 10v4H14V8h-3',
  ungroup: 'M3 3h7v6H3z|M10 11h7v6h-7z',
  pasteon: 'M13 4.500h2.500v12h-11v-12H7M7 3h6v3H7z|M7.500 9h5M7.500 12h5',
  pastesame: 'M13 4.500h2.500v12h-11v-12H7M7 3h6v3H7z|M10 8.500v5M7.500 11h5',
  hidenotes: 'M4 4h12v9h-5l-3.500 3.500V13H4z|M3 17L17 3',
  opennotes: 'M3 4h8v6H6.500L4.500 12v-2H3z|M13 8h4v6h-1.500v2L13.500 14H9v-2',
  findhere: 'M5 3h6v11l-3-2.500L5 14z|M17 10h-4.500M14.500 7.500L12 10l2.500 2.500',
  calculator: 'M4.500 2.500h11v15h-11zM7 5.500h6v2.500H7z|M7.200 11h.1M10 11h.1M12.800 11h.1M7.200 14h.1M10 14h.1M12.800 14h.1',
  sample: 'M3 15.500L7 5l4 10.500M4.500 12h5|M13 6h4M13 10h4M13 14h4',
};
/** What comes after a bar in a path is drawn in the accent colour. */
export const icon = (name) => svg('svg', { viewBox: '0 0 20 20', class: 'icon', 'aria-hidden': 'true' }, ...(PATHS[name] ?? PATHS.tools).split('|').map((d, i) => svg('path', i ? { d, class: 'second' } : { d })));

/** A button with an icon, a label, or both. `label` is always read out. */
export function button(o) {
  const b = h('button', { type: 'button', class: o.class, title: o.title ?? (o.text ? null : o.label), 'aria-label': o.text ? null : o.label, 'aria-pressed': o.pressed == null ? null : String(o.pressed), disabled: o.disabled, onclick: o.onclick });
  if (o.icon) b.append(icon(o.icon));
  if (o.text) b.append(h('span', {}, o.text));
  return b;
}

const bus = new EventTarget();
export const on = (name, fn) => bus.addEventListener(name, (e) => fn(e.detail));
export const emit = (name, detail) => bus.dispatchEvent(new CustomEvent(name, { detail }));

export const $ = (id) => document.getElementById(id);
export const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
export const size = (bytes) => (bytes < 1000 ? `${bytes} bytes` : bytes < 1e6 ? `${(bytes / 1e3).toFixed(0)} KB` : `${(bytes / 1e6).toFixed(bytes < 1e7 ? 2 : 1)} MB`);
export const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;

export const APP = 'Quillfold';
export const isMac = /Mac/.test(navigator.platform);
/** Whether the key for shortcuts is held: Command on a Mac, Ctrl elsewhere. AltGr counts as Ctrl with Alt on Windows, and types letters. */
export const mod = (e) => (isMac ? e.metaKey : e.ctrlKey && !e.altKey);
const SLASH = isMac ? '/' : /[\\/]/;
export const fileName = (path) => path.split(SLASH).pop();

/** Choices that are remembered on this computer. */
export const prefs = {
  get(key, fallback) {
    try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch { return fallback; }
  },
  set(key, value) {
    try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* Full or blocked: it is only a convenience. */ }
  },
};

let hideToast;
/** `act` adds a button: {text, run}. */
export function toast(text, kind = '', act = null) {
  const t = $('toast');
  t.className = kind;
  t.replaceChildren(h('span', {}, text), act ? button({ class: 'act', text: act.text, onclick: () => { t.className = 'off'; act.run(); } }) : '', button({ icon: 'close', label: 'Dismiss', onclick: () => (t.className = 'off') }));
  clearTimeout(hideToast);
  hideToast = setTimeout(() => (t.className = 'off'), kind === 'error' || act ? 9000 : 4500);
}

// Bars are drawn anew when something changes. A button that this happens to between pressing and letting go still counts as pressed.
let pressed = null;
const nameOf = (b) => [b.closest('[id]')?.id, b.dataset.id, b.ariaLabel ?? b.textContent].join('|');
addEventListener('pointerdown', (e) => { const b = e.button === 0 && e.target.closest?.('button'); pressed = b ? { b, name: nameOf(b) } : null; }, true);
addEventListener('pointerup', (e) => {
  const was = pressed;
  pressed = null;
  if (!was || was.b.isConnected) return;
  const now = document.elementFromPoint(e.clientX, e.clientY)?.closest('button');
  if (now && nameOf(now) === was.name) now.click();
}, true);

/** Thrown when the person backs out of something. Not an error to show. */
export const CANCELLED = new Error('cancelled');
export const report = (e) => {
  if (e === CANCELLED) return;
  if (e?.stack && e.name !== 'Error') console.error(e);
  toast(e?.message || String(e), 'error');
};
/** Wraps an event handler, so that whatever goes wrong in it is shown. */
export const safely = (fn) => async (...a) => { try { return await fn(...a); } catch (e) { report(e); } };

/** Shows a dialog and resolves with the value of the button that closed it, or null. */
export function dialog({ title, body = [], actions, wide, setup }) {
  return new Promise((resolve) => {
    const d = h('dialog', { class: wide === true ? 'wide' : wide || '', 'aria-label': title });
    const form = h('form', { method: 'dialog' },
      h('h2', {}, title),
      ...[body].flat().map((b) => (typeof b === 'string' ? h('p', {}, b) : b)),
      h('footer', {}, actions.map((a) => h('button', { type: 'submit', value: a.value, class: [a.primary && 'primary', a.danger && 'danger', a.apart && 'apart'].filter(Boolean).join(' '), formNoValidate: true }, a.text))),
    );
    // Enter in a field means the main button, not the first one.
    form.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && e.target.tagName === 'INPUT') {
        e.preventDefault();
        form.querySelector('footer .primary, footer .danger')?.click();
      }
    });
    d.append(form);
    d.addEventListener('close', () => { d.remove(); resolve(d.returnValue || null); });
    document.body.append(d);
    setup?.(d);
    d.showModal();
    (d.querySelector('[autofocus], input, textarea') ?? form.querySelector('footer .primary'))?.focus();
  });
}

export async function ask({ title, label, value = '', type = 'text', ok = 'OK', note }) {
  const input = h('input', { type, value, 'aria-label': label });
  const r = await dialog({ title, body: [note, h('label', { class: 'field' }, label, input)].filter(Boolean), actions: [{ text: 'Cancel', value: '' }, { text: ok, value: 'ok', primary: true }] });
  if (r !== 'ok') throw CANCELLED;
  return input.value;
}

/** Reads “1, 3-5” as page indexes. Null if it is not that. */
export function pageList(text, n) {
  const out = new Set();
  for (const part of text.split(',').map((t) => t.trim()).filter(Boolean)) {
    const m = /^(\d+)(?:\s*[-–]\s*(\d+))?$/.exec(part);
    if (!m) return null;
    const [a, b] = [+m[1], +(m[2] ?? m[1])];
    if (a < 1 || b > n || a > b) return null;
    for (let i = a; i <= b; i++) out.add(i - 1);
  }
  return out.size ? [...out].sort((a, b) => a - b) : null;
}

/**
 * Asks for several things at once. Fields: {id, label, type, value, note, options, min, max, step, placeholder, when}.
 * Types: text, area, number, color, check, select (options: [[value, label]]), password, date, range, files.
 * `when(values)` hides a field while it returns false. `check(values)` returns a complaint, or nothing.
 * `extra` holds more elements below the fields; `change(values, dialog)` runs at the start and after every change.
 * Resolves with {id: value}. Backing out throws CANCELLED.
 */
export async function askForm({ title, note, fields, ok = 'OK', danger, check, extra = [], change, wide = true }) {
  const complaint = h('p', { class: 'complaint', role: 'alert', hidden: true });
  const rows = fields.map((f) => {
    const { id, label, type = 'text', value, options } = f;
    const props = { id: `f-${id}`, 'aria-label': label, min: f.min, max: f.max, step: f.step, placeholder: f.placeholder };
    let el;
    if (type === 'select') el = h('select', props, options.map(([v, text]) => h('option', { value: v, selected: v === value }, text)));
    else if (type === 'area') el = h('textarea', { ...props, rows: f.rows ?? 3, value: value ?? '' });
    else if (type === 'check') el = h('input', { ...props, type: 'checkbox', checked: !!value });
    else el = h('input', { ...props, type, value: value ?? '' });
    const row = h('label', { class: type === 'check' ? 'field tick' : 'field' }, type === 'check' ? [el, h('span', {}, label)] : [h('span', {}, label), el], f.note && h('small', {}, f.note));
    const get = () => (type === 'check' ? el.checked : type === 'number' || type === 'range' ? (el.value === '' ? null : +el.value) : el.value);
    return { f, el, row, get };
  });
  const values = () => Object.fromEntries(rows.map((r) => [r.f.id, r.get()]));
  let box;
  const refresh = () => {
    const v = values();
    for (const r of rows) r.row.hidden = !!r.f.when && !r.f.when(v);
    complaint.hidden = true;
    change?.(v, box);
  };
  return new Promise((resolve, reject) => {
    dialog({
      title, wide,
      body: [note, h('div', { class: 'fields', oninput: refresh, onchange: refresh }, rows.map((r) => r.row)), ...[extra].flat(), complaint].filter(Boolean),
      actions: [{ text: 'Cancel', value: '' }, { text: ok, value: 'ok', primary: !danger, danger }],
      setup: (d) => {
        box = d;
        refresh();
        d.querySelector('footer button[value=ok]').addEventListener('click', (e) => {
          const v = values();
          const wrong = rows.find((r) => !r.row.hidden && !r.el.checkValidity());
          const why = wrong ? `${wrong.f.label}: ${wrong.el.validationMessage}` : check?.(v);
          if (!why) return;
          e.preventDefault();
          complaint.textContent = why;
          complaint.hidden = false;
          wrong?.el.focus();
        });
      },
    }).then((r) => (r === 'ok' ? resolve(values()) : reject(CANCELLED)), reject);
  });
}

/** Shows how far a long job is. `work(step, stopped)` calls step(done, total, text); stopped() says whether to give up. */
export async function progress(title, work) {
  let stop = false;
  const bar = h('progress', { max: 1, 'aria-label': title });
  const text = h('p', {}, 'Starting…');
  let box;
  const closed = dialog({ title, body: [bar, text], actions: [{ text: 'Stop', value: '' }], setup: (d) => { box = d; d.addEventListener('cancel', (e) => { e.preventDefault(); stop = true; }); d.querySelector('footer button').addEventListener('click', (e) => { e.preventDefault(); stop = true; text.textContent = 'Stopping…'; }); } });
  try {
    return await work((done, total, say) => { bar.max = total; bar.value = done; if (!stop) text.textContent = say ?? `${done} of ${total}`; }, () => stop);
  } finally { box.close(); await closed; }
}

// Whether a button of the mouse is down.
let held = false;
for (const [type, down] of Object.entries({ pointerdown: true, pointerup: false, pointercancel: false, keydown: false })) addEventListener(type, (e) => { held = down && e.pointerType === 'mouse'; }, true);
/** A menu under a button. Items: {text, run, disabled} or null for a line. */
export function popupMenu(anchor, items) {
  const m = h('div', { class: 'menu', role: 'menu', popover: 'auto' }, items.map((i) => i
    ? h('button', { type: 'button', role: i.on == null ? 'menuitem' : 'menuitemradio', 'aria-checked': i.on == null ? null : String(i.on), dataset: i.id ? { id: i.id } : {}, disabled: i.disabled, onclick: () => { m.hidePopover(); i.run(); } }, i.icon && icon(i.icon), i.icon ? h('span', {}, i.text) : i.text)
    : h('hr')));
  // An open window lets nothing outside of it be used.
  (anchor.closest?.('dialog') ?? document.body).append(m);
  m.addEventListener('toggle', (e) => {
    if (e.newState !== 'closed') return;
    m.remove();
    // What was chosen may have put the keyboard somewhere already, such as into a new field.
    if (!document.activeElement || document.activeElement === document.body) anchor.focus();
  });
  m.addEventListener('keydown', (e) => {
    const all = [...m.querySelectorAll('button:enabled')];
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) { e.preventDefault(); all.at((all.indexOf(document.activeElement) + step) % all.length)?.focus(); }
  });
  // Measured first: opening this may close the popup that the button is in.
  const r = anchor.getBoundingClientRect();
  const open = () => {
    m.showPopover();
    m.style.left = `${clamp(r.left, 6, innerWidth - m.offsetWidth - 6)}px`;
    // Below it, or above where the window ends too soon.
    const [top, last] = [r.bottom + 4, innerHeight - m.offsetHeight - 6];
    const above = (r.top ?? r.bottom + 4) - m.offsetHeight - 4;
    m.style.top = `${top <= last ? top : above >= 6 ? above : Math.max(6, last)}px`;
    m.querySelector('button:enabled')?.focus();
  };
  // On a Mac the right button asks for its menu when it goes down. WebKit would close it again when the button is let go.
  if (held) addEventListener('pointerup', () => setTimeout(open), { once: true, capture: true }); else open();
}
