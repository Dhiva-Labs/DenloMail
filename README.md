<img src="packaging/linux/denlomail.png" width="96" alt="">

# Denlo Mail

A light, quick mail app for Android, Windows and Linux, with one shared core in Rust and one set of screens. It works with any IMAP account, keeps mail on the device and sends nothing to anyone but the mail provider: see the [privacy policy](PRIVACY.md).

![Denlo Mail on a computer](docs/pictures/computer.png)

![Denlo Mail on a phone: the inbox, the offers in their own tab, a designed mail and the dark look](docs/pictures/phone.png)

## Get it

There are [pre-releases to try](https://github.com/Dhiva-Labs/DenloMail/releases) for Android, Windows and Linux. Google Play, the Microsoft Store, the Snap Store and the PPA are [being prepared](docs/store.md).

## What is in here

| Part | What it does |
|---|---|
| `core` | Accounts, server lookup, sign-in, sync, offline storage and search, sending |
| `engine` | Runs the core beside the window, so the window never waits |
| `kit` | The window and its own drawing layer: layout, words, scrolling, touch, keyboard. Draws with the processor on a computer and with the graphics chip on a phone |
| `page` | Shows designed mail the way its sender made it, without scripts and without any network of its own. `page/engine` is our own locked-down copy of an open-source HTML engine |
| `pen` | Writing with formatting |
| `app` | The screens, for all systems |
| `android` | The Android app around it |
| `cli` | `denlo-mail-cli`, the core on the command line |
| `bridge` | `denlo-mail-bridge`, a local MCP server for AI assistants |
| `packaging`, `snap`, `debian` | What each store needs |
| `docs`, `store` | Store texts, pictures and the release checklist |

## Build

```sh
packaging/linux/build.sh                   # Linux: dist/linux
packaging/windows/build.sh                 # Windows, from Linux with MinGW-w64
packaging/android/build.sh                 # Android, with cargo-ndk and NDK 28
```

`packaging/linux/install.sh` installs what is in `dist/linux` for one user, with a menu entry; `install.sh remove` takes it away and leaves the mail.

The Android build is signed with the key that `android/keystore.properties` names, or with the test key without that file.

## Keys

| Key | Does | Key | Does |
|---|---|---|---|
| Up, Down | Next or previous mail | E | Archive |
| C or Ctrl+N | Write | Delete | Move to Trash |
| R, A, F | Reply, reply to all, forward | S | Star |
| / or Ctrl+K | Search | U | Mark as unread |
| F5 | Fetch new mail | Z | Undo |
| Ctrl+Enter | Send | Escape | Go back |

Archiving and deleting wait six seconds and sending ten before they happen, so they can be undone.

## Tabs

The inbox has five tabs: Primary for mail from people, Social, Promotions, Updates and Forums. The app works out on the device where a mail belongs, from its headers, its sender and its words; nothing is sent anywhere for that. "Move to a tab" puts a mail somewhere else, and the mail of its sender too if you like, now and later. In Settings, under "Look and colours", a switch brings back one list for everything.

## Labels

A label is a name with a colour that any mail can have, whichever folder it is in. The server keeps it as a keyword of the mail, so other devices with this app see it too, and Thunderbird shows its five usual ones. Where a server doesn't keep keywords, the label stays on this device.

## Pictures and privacy

Pictures in mail are fetched by the engine, through the account's proxy if it has one, and never directly when it has. Tracking pictures are left out. The settings can hold pictures back until a mail is opened, or leave out all from the internet. Mail in Junk never fetches any by itself.

## Mail providers

Any account with IMAP works. The app finds the servers by itself and says what has to be done first.

| Provider | What it asks for |
|---|---|
| Hostinger, Titan, Namecheap, GoDaddy, Rediffmail Pro and most own domains | The normal password |
| Gmail and Google Workspace | 2-Step Verification, then an [app password](https://myaccount.google.com/apppasswords) |
| Yahoo, AOL, iCloud, Fastmail, Mail.ru | An app password |
| Zoho, GMX, WEB.DE, Yandex | IMAP has to be turned on in the mailbox first |
| Outlook.com, Hotmail, Microsoft 365 | Microsoft's own sign-in, see below |
| Proton Mail, Tuta | Not possible: they let no other mail app in, or only through a program of their own |

Microsoft takes no passwords from mail apps any more, only sign-ins from apps that are registered there. The registration is a public desktop client with the redirect address `http://localhost` and the permissions `IMAP.AccessAsUser.All`, `SMTP.Send` and `offline_access`. Its public id belongs in `REGISTERED` in `core/src/oauth.rs`; `denlo-mail-cli microsoft-id <id>` sets another one.

## Proxy

For mail servers that only let certain addresses in. The server then sees the proxy's address instead of yours. Settings has one proxy for the whole app; each account can follow it, have its own, or use none.

- **SSH**: any server you can sign in to, with a password or your SSH keys. Nothing has to be set up on it. The app shows the server's key the first time and refuses another one later.
- **SOCKS5**: also Tor, at 127.0.0.1 port 9050.
- **HTTP**: a web proxy that allows `CONNECT` to the mail ports.

Fetching, sending and Microsoft's tokens go through it, and names are looked up at its end. If it fails, the mail waits; the app never goes around it. Two things stay outside: a mail server on this same computer, and pages that open in your browser. Looking up the servers of a new address through a proxy asks the public name servers 9.9.9.9 and 1.1.1.1 for its domain.

## Not there yet

- New mail while the app is closed. While it is open it looks every 3 minutes.
- Screen readers on Android; on a computer they work.
- Mac and iPhone. Nothing in the code rules them out: the window, drawing and storage layers all exist there too.

## Licence

Copyright (C) 2026 Dhiva Labs. Denlo Mail is free software: you may use, share and change it under the [GNU General Public License](LICENSE), version 3 or any later version. It comes without any warranty.

`page/engine` is a changed copy of [Blitz](https://github.com/DioxusLabs/blitz) and keeps its own licences, MIT or Apache 2.0. The font and the line drawings have theirs beside them in `kit`. `packaging/licences.py` collects the licences of everything that is built in into `dist/LICENCES.txt`, which goes along with the programs, and stops if one of them asks for more than that.

## Command line

```sh
cargo build --release
denlo-mail-cli add you@gmail.com --name "Your Name"   # asks for the password
denlo-mail-cli sync
denlo-mail-cli search invoice december
denlo-mail-cli read 12
denlo-mail-cli send --from you@gmail.com --to someone@example.com --subject Hello --text "Hi"
denlo-mail-cli proxy ssh://me@server.example.com                          # for the whole app
denlo-mail-cli proxy socks5://127.0.0.1:9050 --account you@gmail.com      # for one account
denlo-mail-cli proxy none                                                 # off again
```

On Linux mail is stored in `~/.local/share/denlomail/mail.db`, readable only by you but not encrypted. Passwords are in the system's key store on all three systems.

## AI assistants

An assistant sees nothing until you open an account to it:

```sh
denlo-mail-cli assistant you@gmail.com read    # search and read
denlo-mail-cli assistant you@gmail.com draft   # also save drafts
denlo-mail-cli assistant you@gmail.com off
denlo-mail-cli assistant                       # what assistants did
```

There is no tool for sending, because a stranger's mail could talk an assistant into forwarding private messages. Drafts wait in the Drafts folder for you.

An assistant that runs on this computer and supports local MCP servers can start `denlo-mail-bridge` itself. Mail an assistant reads goes to the company behind that assistant. Assistants that run only on a website can't reach the bridge, since that would need a public server.

## Test

```sh
cargo test --profile quick          # some tests have a time limit that an unoptimised build misses
DENLOMAIL_GREENMAIL=greenmail-standalone.jar cargo test --profile quick -- --include-ignored
DENLOMAIL_GREENMAIL=greenmail-standalone.jar tests/end_to_end.py
tests/window.py <data folder> <folder for pictures>              # the real window, on a screen of its own
```
