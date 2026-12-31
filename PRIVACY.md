# Privacy Policy: Denlo Mail

Last updated: 31 December 2026

Denlo Mail is a mail app made by Dhiva Labs. This policy covers the app on
Android, Windows and Linux, its command-line program and its local bridge for
AI assistants, and this website.

## Summary

Denlo Mail collects nothing. It has no account of its own, no advertising, no
analytics and no crash reporting, and Dhiva Labs runs no server that your mail
or your data passes through. Your mail goes straight between your device and
your own mail provider.

## Data stored on your device

Kept in the app's own data folder: private app storage on Android,
`%LOCALAPPDATA%\denlomail` on Windows and `~/.local/share/denlomail` on Linux.
The Snap keeps it in `~/snap/denlo-mail/common/denlomail`, and Windows may keep
the data of the Microsoft Store version in that app's own part of `%LOCALAPPDATA%`.

- **Mail** (`mail.db`): the mails the app has fetched, with a search index, your
  folders and labels, and the names and addresses in those mails. The newest 500
  mails of a folder are fetched the first time.
- **Accounts and settings** (also `mail.db`): your mail addresses, the server
  names, your signature, your colours and other choices, and the proxies you
  set up, without their passwords.
- **Pictures** (`pictures.db`): pictures shown in mails, small previews of
  attached files and logos of senders, up to 150 MB. The oldest are dropped first.
- **Attachments you open** (`opened`): a copy for the app that opens it. The
  folder is emptied the next time Denlo Mail starts.

These files are not encrypted by the app. They are protected by your device's
screen lock and your user account like your other files. On Android, they are
left out of the system's cloud backup.

### Passwords

Passwords and sign-in tokens, also those of proxies, are kept in your system's
key store and never in the files above: the Android Keystore, the Windows
Credential Manager, or the Secret Service (GNOME Keyring or KWallet) on Linux.
A Snap can't reach that key store itself. There, they are in an encrypted file
in the data folder, and the key to it comes from your desktop's key store.

## Network use

Denlo Mail connects to:

- **Your mail provider**, to fetch, sort and send your mail, always encrypted.
  While the app is open it looks for new mail every few minutes. What your
  provider does with your mail is covered by its own policy.
- **Microsoft's sign-in service**, partly in your browser, if you add an account
  that way.
- **Addresses that help to set up an account.** When you add one, the part of
  your address after the @ is looked up to find the right servers: with your
  name server, at your provider's own site, and in Mozilla's public list at
  autoconfig.thunderbird.net. The part before the @ is not sent.
- **Pictures in mails.** Mails can show pictures that are kept on the sender's
  web server. That server sees your IP address, or your proxy's, and when the
  picture was fetched. Known tracking pictures are left out. In Settings you
  choose whether pictures are fetched ahead for the list, only when you open a
  mail, or never. Mail in Junk fetches none by itself.
- **Logos of senders.** To show an organisation's logo, the app asks that
  organisation's own web site for it. It never does so for mail in Junk, for
  free mail providers or for people. Choosing never to fetch pictures turns this
  off as well.
- **Your own proxy**, if you set one up. The connections above then go through
  it. When a proxy is in use, name lookups for a new account and for logos ask
  the public name servers 9.9.9.9 and 1.1.1.1 through that proxy.

The app makes no other connections: no update checks and no usage reports. A
store you install it from may update it, under that store's own policy.

## Labels

A label is stored at your mail provider as a keyword of the mail, so your other
devices can show it. If your provider doesn't keep keywords, the label stays on
your device only.

## AI assistants

On a computer, the separate program `denlo-mail-bridge` can let an AI assistant
on that same computer use your mail. It is off for every account until you
allow it in Settings, where you choose between nothing, reading, and reading
and saving drafts. It can never send mail. What an assistant reads goes to the
company behind that assistant, under that company's terms. The app keeps a list
of the last 2,000 things assistants did on your device. The bridge isn't part
of the Android app.

## Permissions on Android

The app asks for internet access and for the state of the network, to fetch
your mail and to notice when you are back online. It does not read your
contacts, files, location or anything else on the phone. Files are attached
only when you pick or share them.

## Deleting your data

- **One account:** remove it in Settings. Its mail, its password and all stored
  pictures are erased from the device. Your mail stays with your provider.
- **Everything on Android:** uninstall the app.
- **Everything on a computer:** remove your accounts in Settings, uninstall the
  app, then delete the data folder named above.

We hold no data from the app, so there is nothing to ask us to delete.

## Children

Denlo Mail does not collect personal information from anyone, including
children.

## Changes

If this policy changes, the new version is published at this address with a new
date.

## Contact

Questions about this policy: reachout@dhivalabs.com
