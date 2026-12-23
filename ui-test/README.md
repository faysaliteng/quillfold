# Clicking through the window

These checks use Quillfold like a person does: they press the buttons, fill in the windows, drag with the mouse and type
on the keyboard, in a real browser. Every option of every tool has a case of its own. What comes out is judged by other
programs (poppler, pypdf and Pillow), never by our own engine, and after each case undo and redo are checked as well.

You need Node 22 or newer, Google Chrome, poppler (`pdftoppm`, `pdftotext`, `pdfinfo`), and Python 3 with `pypdf` and
`pillow`. The set `convert` also needs `openpyxl`, and LibreOffice to open what was written. The set `secure` also needs
`cryptography` and OpenSSL 3, and starts a small time stamp server on this computer only,
which ends by itself after a quiet hour. All its certificates and passwords are made up and stay in files.

```sh
(cd app && cargo build --profile checks --features devserver --bin devserver)
node ui-test/run.mjs marks order files batch core view window cloud secure annotate edit objects convert forms output archive ai     # everything
node ui-test/run.mjs --parts=1 speed                       # how smooth editing is, alone, so that nothing else slows it
node ui-test/run.mjs --only='^redact' core                 # only cases whose name fits
```

| File | What it covers |
| --- | --- |
| `marks.py` | Watermark, header and footer, Bates numbers, background, removing marks |
| `order.py` | Crop, resize, turn, duplicate, reverse, swap, replace, interleave, insert, delete, extract, split, own numbers of pages |
| `files.py` | Pages and pictures as picture files, making a file smaller, hidden data, flattening, properties, word count |
| `batch.py` | The same steps for many files |
| `core.py` | Opening, saving, passwords, combining, finding, redacting, forms, comments, signatures |
| `edit.py` | Editing text: typing, fonts, sizes, colours, styles, lists, indents, spacing, joining, splitting, spelling, find and replace |
| `objects.py` | Pictures, drawings and shadings: choosing, moving, sizing, turning, order, alignment, cutting to a frame, effects, editing in another app |
| `speed.py` | How long typing, dragging, sizing and the first click into a paragraph take in the window |
| `forms.py` | Designing form fields, finding them, tab order, calculations, form data, repeated pages, the accessibility check, tags, reading order and descriptions |
| `secure.py` | Digital IDs, certificate signatures, time stamps, permissions, encryption for people, private data, whole pages, safety check |
| `annotate.py` | Text boxes, shapes, marks on text, stamps, measuring, answers, links, bookmarks, attached files, reports, comparing, articles, sound and video |
| `convert.py` | Text recognition, saving as Word, Excel, PowerPoint, web page, Markdown, rich and plain text, files of other kinds to PDF, new documents, the clipboard, the file check. LibreOffice reads and makes the office files, and `openpyxl` is needed for the sheets |
| `ai.py` | The assistant: setting it up, what is sent and when, answers, new words for chosen text, translated pages and copies. The models are played by `models.py`, a small server on this computer only |
| `cloud.py` | Files in the cloud: signing in, folders, search, opening, saving back, conflicts, copies, breaks and refusals. Sending for signature, and sensitivity labels. `clouds.py` plays all services on this computer; no real one is asked |
| `output.py` | Printing: the finished sheets and what the printer would be told, portfolios, the message with the file attached, pages of the web. Nothing is sent to a printer or a mail program. The web page comes from the test server itself |
| `archive.py` | Copies for archiving (PDF/A), copies as OFD, the check for a standard, for print and for screen readers, putting fonts inside, thin lines, where the paper is cut |
| `view.py` | Zoom, layouts, colours, magnifier, snapshot, full screen, the page grid, the keyboard, search and help |
| `window.py` | Work that survives a crash, documents that open where they were left, settings and keys, layers, back and forward, guides, panels, page changes and finding in several files |

A case is a list of steps for `drive.js` and a check for the saved file. `run.mjs` starts the test servers and a Chrome
without a window and with an empty profile, and passes mouse and keyboard on to it (`chrome.mjs`). Results are written to
`out/`, with a folder for every set.

With `--parts=4`, four windows work side by side, each with a server of its own. Every window takes the next case that
nobody has begun, and a set is judged while the next one runs. `--times` lists the slowest cases. After each step
`drive.js` waits until the window is at rest: every answer of the engine is there, no picture is being read, no short timer
runs, and two frames later nothing new has begun. So a step should not wait for a fixed time, unless it is about time.

Whether a copy for archiving really keeps the rules is not for us to say. `verapdf.py` lets veraPDF judge a folder of
copies, if it is on the computer (it needs Java). GitHub does that for every change:

```sh
ARCHIVE_SAMPLES="$PWD/tmp/judge" cargo test --profile checks --workspace --test archive samples
python3 ui-test/verapdf.py tmp/judge
```

Copies as OFD are judged by two readers that share no code with Quillfold or with each other: the Rust packages `ofd-core`
(MIT) and `sofd` (Apache-2.0). They draw every page, and the test compares it with ours. Only `sofd` can cut a drawing by a
path, and it is used on Mac and Windows only. So what is cut is judged by one of them only. The same goes for pages with
closed lines, whose last corner `sofd` leaves open, and with signs like `&`, next to which it loses blanks: these are judged
by `ofd-core` alone. Neither is shipped. They have a package of their own, so that they change nothing in the other tests:

```sh
cargo test --profile checks --manifest-path ofd-judge/Cargo.toml
```

## How long a person waits

```sh
node ui-test/wait.mjs                                     # five runs of everything, median and worst
node ui-test/wait.mjs --runs=3 text                       # only the long text
node ui-test/wait.mjs --server=old/devserver --server=new/devserver    # two versions in turns
node ui-test/wait.mjs --check                             # smaller files, once: fails if something is many times slower
```

`wait.py` makes the files: a text of 1,000 pages, a page with 50,000 lines, 200 scanned pages, 60 pages with many fonts,
and a form with 3,000 fields. `wait.js` measures in the window, in milliseconds, from the first cause to the picture on
the screen:

| Name | What it is |
| --- | --- |
| `open` | Until the first page can be seen |
| `jump`, `jumpWorst`, `back` | Until a page far away is sharp, and one that was just left |
| `zoom`, `zoomFar` | Until everything is sharp after zooming to 1.5 and to 6 times the size |
| `scrollLongest`, `scrollDropped`, `scrollEmpty`, `scrollSharp` | While the wheel turns: the longest frame, frames left out, the share of frames (in percent) with a page that has no picture yet; and the time until everything is sharp afterwards |
| `panLongest`, `panSoft`, `zoomLongest`, `zoomDropped` | The same while moving around far zoomed in, and while zooming. Soft is the share of frames that are not sharp yet |
| `panel` | Until the small pages can be seen |
| `find`, `findAgain`, `findFirst` | Searching all pages, again for other words, and until the first of the results is shown |
| `edit`, `save` | Until a new highlight can be seen, and until it is saved |
| `engineMB`, `windowMB`, `engineCPU`, `windowCPU` | Memory at the end, and time on the processor in all, which hardly depends on what else the computer does |

Compare two versions in the same call. Numbers from different days or computers say little.

## The installed app

What only the real app has, such as the clipboard of the system, the menu bar, dropped files, a crash, or drawing in 3D, is
tried by `ui-real/real.py`. It moves the real mouse, types on the real keyboard and overwrites the clipboard, so it refuses
to run anywhere but on GitHub's computers. Start the workflow "Real app" there by hand. A release runs it with the installers
that people will get, and offers them only if everything passes. Its pictures and files are kept with the run.
