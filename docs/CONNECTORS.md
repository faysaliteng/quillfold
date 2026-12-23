# Connecting cloud and signing services

Quillfold can open and save files in cloud services and send a PDF to people who sign it. It talks to each service directly,
from your computer. There is no Quillfold server in between, and nothing goes online before you press a button.

**What was tested, and what was not:** everything ran against a test server that plays these services after their public
documentation. Nobody has tried it with a real account yet. Please
[tell us](https://github.com/faysaliteng/quillfold/issues) what happens if you do.

## Every service must know the program once

These companies let only registered programs in. Registering creates an account and accepts terms, so a person has to do it. The
downloads from this project carry **no** registration yet. Until they do, you or your firm can register Quillfold yourself:
press **Cloud**, choose the service, then **Set Up**. The window lists each step and has the return addresses ready to copy.

| Service | Who registers | What it takes | Limits set by the service |
| --- | --- | --- | --- |
| OneDrive, SharePoint | you, your firm, or this project | An app registration in Microsoft Entra, platform “Mobile and desktop applications”, return address `http://localhost`. Rights: `Files.ReadWrite`, `offline_access`, `openid`, `profile`. For SharePoint also `Files.ReadWrite.All` and `Sites.Read.All`. No secret. | Many firms block programs whose publisher Microsoft has not checked. The check needs a partner account and an own domain. |
| Google Drive | you, your firm, or this project | A project in Google Cloud with the Drive API and the Picker API, the right `drive.file`, and a client of the type “Desktop app” (ID and secret). | Quillfold sees only files that you choose in Google's own window or that it made. While the project is “in testing”, Google asks you to sign in every seven days. |
| Dropbox | you, your firm, or this project | A scoped app with full access and PKCE. Its name must not contain “Dropbox”. Return addresses `http://localhost:47814/` and `http://localhost:47815/`. | From 50 people on, Dropbox has to approve the app. |
| Box | your firm | An own Box app with ID and secret, return address `http://127.0.0.1/box`. | |
| DocuSign | you, your firm, or this project | An app without a secret (PKCE) in a free developer account, same return addresses as Dropbox. | With a developer account, documents have no legal force. Real ones need a review by DocuSign and a paid account. |
| Foxit eSign | you | The API key and secret of your own account, if your plan includes them. | |

Your sign-in and any secret are kept in the macOS Keychain or the Windows Credential Manager, never in a file.

## Microsoft sensitivity labels

Quillfold reads the label that is written in a PDF and shows it. It cannot set labels, and it cannot open files that
Microsoft's rights service has encrypted.

## What cannot be built

- **Opening files protected by Microsoft Purview, or setting labels.** This needs closed libraries from Microsoft and
  [a signed agreement](https://learn.microsoft.com/en-us/information-protection/develop/setup-configure-mip) before a program may be given to others.
- **iManage.** There is no public description of its interface. That, and the ID that a program needs, come
  [from iManage itself](https://docs.imanage.com/cc-help/10.4.0/en/FAQ_for_Applications.html).

## For whoever builds the downloads

Registrations are not in the source. A build takes them from these variables, and works without them:

| Variable | Kind on GitHub |
| --- | --- |
| `QUILLFOLD_MICROSOFT_CLIENT` | Variable |
| `QUILLFOLD_DROPBOX_CLIENT` | Variable |
| `QUILLFOLD_DOCUSIGN_CLIENT` | Variable |
| `QUILLFOLD_GOOGLE_CLIENT` | Variable |
| `QUILLFOLD_GOOGLE_SECRET` | Secret |

Set them under Settings, Secrets and variables, Actions. The next release then brings them along. Names and logos of the services
are covered in [TRADEMARKS.md](TRADEMARKS.md).
