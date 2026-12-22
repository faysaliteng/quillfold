<p align="center"><img src="brand/icon.svg" width="120" alt="Quillfold logo"></p>
<h1 align="center">Quillfold</h1>
<p align="center">A free, open source PDF editor for Mac and Windows.<br>
Change the text, pictures and drawings of a PDF on the page itself. No account, no subscription, no watermark.</p>

![Editing a paragraph on the page, with fonts, colours, lists and spacing on the right](docs/edit.png)

Quillfold works on your own computer. Your documents are not uploaded, there are no ads, and nothing is counted or reported.
It goes online only if you ask for it: when you open a web link, send a form, have a signature time-stamped by a server you name,
or ask whether a certificate was withdrawn. It names the address first.

- [Install](#install)
- [What it does](#what-it-does)
- [What it does not do](#what-it-does-not-do)
- [Build it yourself](#build-it-yourself)
- [How it is tested](#how-it-is-tested)

## Install

Get the newest version from the [Releases](https://github.com/faysaliteng/quillfold/releases/latest) page.

| System | File | Needs |
| --- | --- | --- |
| Mac, Apple silicon and Intel | `Quillfold_…_universal.dmg` | macOS 13 or newer |
| Windows | `Quillfold_…_x64-setup.exe` | Windows 10 or 11, 64 bit |

It was tried out on macOS 15 and 27 and on Windows Server 2025, which has the same base as Windows 11. Older systems should work,
but nobody has tried them yet.

The installers are not signed with a paid developer certificate, so your system warns you the first time.

**Mac:** open the `.dmg` and drag Quillfold to Applications. Open it once. When macOS says it cannot check the app, go to
System Settings, Privacy & Security, scroll down and press **Open Anyway**.

**Windows:** start the installer. If SmartScreen appears, press **More info**, then **Run anyway**.

To be sure that a file was built here from this code, compare it with `SHA256SUMS.txt` on the release page, or run:

```sh
gh attestation verify <file> -R faysaliteng/quillfold
```

## What it does

### Edit

![A drawing chosen on the page, with arrange, align and effects on the right](docs/objects.png)

- **Text:** click a paragraph and type; lines wrap again by themselves. Font, size, colour, bold, italic, underline, strike
  through, raised and lowered letters, alignment, bullets, numbering, indents, text direction (also right to left), and the spacing of lines, paragraphs, letters
  and words. Other signs for lists and numbers. Text can run on over pages. Join or split text boxes, turn them, copy them to
  another page, check spelling, find and replace.
- **Objects:** choose all things or only text, pictures, drawings or shadings. Move, size, turn, mirror, lean, align,
  distribute, change the order, cut to a frame and change that frame, make see-through, fill with
  colours that run into each other, swap a picture, or open it in another app and take the
  result back.
- **Add:** text, pictures, eight shapes, article boxes, sound and video, attached files.
- **Links and bookmarks:** links, web addresses found by themselves, cross references, and bookmarks made from headings.

### Organise
Insert, delete, extract, move, duplicate, replace, swap, split, combine and interleave pages. Rotate, crop and resize.
Watermarks, backgrounds, headers and footers, Bates numbers, and page numbers of their own, such as i, ii, iii. Make files smaller
and see what takes the space. Put files of any kind into a portfolio. Run the same steps on many files.

### Convert
Turn a PDF into Word, Excel, PowerPoint, a web page, Markdown, rich text, plain text or pictures. Make a PDF from text,
Markdown, web pages (saved ones or an address), tables, pictures, the clipboard or a template, and from Office files if LibreOffice is
installed. Save a copy for archiving (PDF/A-1b, 2b, 2u, 3b), and check whether a file is ready for an archive or a print shop.
Recognise the text of scans with what your system offers, and correct doubtful words.

### Comment
Highlights, underlines, notes, text boxes, callouts, shapes, pencil, stamps (also your own) and tick marks. Measure lengths
and areas. Answer comments, give them a state, print a summary, and exchange them as FDF or XFDF. Compare two versions.

### Forms

![Designing a form](docs/form.png)

Fill in forms, or design them: text, tick boxes, radio buttons, lists, dates, pictures, buttons and signatures. Find fields
by themselves, set the order, calculate with formulas, repeat pages, and bring data in or out as FDF, XFDF, CSV or JSON. Barcode
fields (QR code, Data Matrix, PDF417) that hold what was filled in, and buttons that open pages, show or hide fields, or send the form.

### Print and send
See the sheets before they are printed: several pages on a sheet, booklets, posters across many sheets, both sides. Save the sheets as
a PDF instead. Start a message in your mail program with the PDF attached.

### Protect
Redaction that really removes what is underneath. Find private data, remove hidden information. Passwords and permissions
with AES-256, encryption for certain people. Sign by hand or with a certificate, choose how the signature looks, lock fields when
signing, and add a time stamp. Check signatures against the certificates that you or your system trust, ask whether one was withdrawn,
and keep the proof in the file so that it can be checked later. Files that hold programs or scripts are pointed out; files and
folders that you trust open their links without a question.

### Read
Bookmarks, layers, named places, search (also in attached files and in a whole folder), read aloud, magnifier, page grid, side by side,
full screen, page colours, light and dark. Guides that things snap to, and your own keyboard shortcuts. After a crash, unsaved work is
offered again, and the last documents can be opened by themselves.
Check a document for accessibility, put it right step by step, tag it, set its reading order and describe its pictures.

## What it does not do

Better to know this before you rely on it:

- It is a new program. Keep a copy of important documents.
- **Text recognition** uses the system's own reader. Which languages work depends on your system and its
  version: macOS 15, for example, does not offer Dutch, Polish or Hindi yet, and no Mac offers Bengali. Badly blurred pages are not read.
- A **longer paragraph** can reach into the one below. Quillfold then offers to move the rest of the page down, or to go on on the
  next page. It does not do so without being asked.
- **Accessibility:** the check finds common problems, but it is no certificate.
- **Archiving:** pages that PDF/A cannot hold as they are, for example because of see-through things in PDF/A-1b, become pictures with
  the text behind them, if you agree. Files that cannot follow the standard get no copy.
- **Signatures:** it does not use smart cards or the system's keychain.
- **Scripts** in documents never run. Common sums and formats in forms work without them.
- **Recovery** does not hold words that are still open in a text box, and the steps to undo are gone.
- **Permissions**, such as "no printing", are a request that other programs can ignore. Quillfold shows them but does not stop
  you from copying or printing.
- **Printing** was tested up to the finished sheets and what the printer is told, not on paper.
- No 3D models and no scanning. No shared online reviews and no cloud signing.
- Form fields, links and media follow the PDF standard and were checked with other open source programs, but not with Adobe Acrobat.

Found something wrong? Please [open an issue](https://github.com/faysaliteng/quillfold/issues) and say what you did, what
happened and which system you use. Only attach a PDF if everyone may see it.

## Build it yourself

You need [Rust](https://rustup.rs) and Node 22 or newer. On Windows also the Visual Studio C++ build tools.

```sh
git clone https://github.com/faysaliteng/quillfold.git
cd quillfold
node scripts/get-pdfium.mjs          # downloads PDFium and checks its checksum
cd app
npx @tauri-apps/cli@2.13.1 dev       # starts the app
npx @tauri-apps/cli@2.13.1 build     # makes the installer
```

| Folder | What is in it |
| --- | --- |
| `engine` | Everything that reads and writes PDF, in Rust |
| `app/src` | The program around it, in Rust with [Tauri](https://tauri.app) |
| `app/ui` | The window, in plain HTML, CSS and JavaScript without a framework |
| `ui-test` | Tests that use the window like a person does |

Edits are surgical: Quillfold changes only the parts of a page that you change, and leaves the rest of the file as it was.

## How it is tested

```sh
cargo test --workspace               # needs poppler, and OpenSSL 3 (on a Mac: brew install poppler openssl@3)
```

On top of these, more than three thousand cases show the app's window in Chrome, press its buttons with a mouse and keyboard, choose the
options of the tools, save, and let *other* programs judge the file: poppler, pypdf, OpenSSL and LibreOffice. The copies for archiving are judged by
[veraPDF](https://verapdf.org). After each change, undo
and redo are checked as well. See [ui-test/README.md](ui-test/README.md). Both run on macOS and Windows. Each installer is also
installed and opened on both systems before it is offered.

## Licence and thanks

Quillfold is free software under the [MIT licence](LICENSE).

It stands on the work of others, above all [PDFium](https://pdfium.googlesource.com/pdfium/) by the Chromium authors, built by
[pdfium-binaries](https://github.com/bblanchon/pdfium-binaries), [lopdf](https://github.com/J-F-Liu/lopdf) and
[Tauri](https://tauri.app). All parts and their licences are listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
