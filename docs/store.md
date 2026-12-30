# Store texts and release checklist

## Name and short texts

| Where | Text |
|---|---|
| Name in every store | Denlo Mail |
| Google Play, short description (80 characters at most) | A quick, private mail app for the address you already have. Free, no ads. |
| Snap Store, summary (79 at most) | A quick, private mail app for the address you already have |
| Microsoft Store, short description | A quick, free mail app that keeps your mail on your device and sends nothing to us. |
| Category | Communication (Google Play), Productivity (Microsoft Store), Social/Networking (Snap Store) |
| Search words | mail, email, inbox, imap, private mail, mail client, labels, proxy |

## Full description

Denlo Mail is a quick, free mail app for Android, Windows and Linux. It works with the mail address you already have, and nothing is sent to us.

QUICK
Lists scroll smoothly from top to end, and mails open without a wait. When there is nothing to do, the app rests.

MAILS AS THEY WERE MADE
Pictures, colours and tables show the way the sender made them, at a size you can read on a phone. Photos and files already show up in the list, and answers stay together as one conversation.

ALL YOUR ACCOUNTS
Read all accounts in one inbox, or one at a time with its own folders. Add any account that offers IMAP. The app finds the right servers for you.

LABELS
Give any mail a name and a colour, and reach your labels from the side bar at any time. Your provider keeps them, so your other devices show them too.

SEVEN LOOKS
From lime and blackberry to plain white or graphite. Each comes light and dark.

WRITE PROPERLY
Bold, lists, colours, links and pictures in the text, files, a signature, and a few seconds to take a mail back after sending.

THROUGH A PROXY
For mail servers that only let certain addresses in: SSH, SOCKS5 or HTTP, for the whole app or for one account. If the proxy fails, your mail waits. The app never goes around it.

PRIVATE
No account with us, no advertising, no analytics. Your mail goes straight between your device and your provider. Passwords stay in your system's protected storage, and known tracking pictures are left out.

GOOD TO KNOW
New mail is fetched while the app is open. It doesn't notify you while it is closed yet. Mails are not end-to-end encrypted.

## Answers for the store forms

- **Privacy policy:** https://denlomail.dhivalabs.com/privacy/ (from `PRIVACY.md`)
- **Data collected by Dhiva Labs:** none. No data is shared with others by us. The app sends mail and sign-in details only to the mail provider that the person sets up, encrypted.
- **Can people ask for their data to be deleted:** there is none with us. Removing an account in the app erases it from the device.
- **Ads:** none. **Purchases:** none. **Account with us:** none.
- **Permissions on Android:** internet access and the state of the network.
- **Age rating:** no violence, no gambling, no adult content. People can receive mail from anyone, so answer yes where a form asks about messages between users.
- **For reviewers:** they need a mail account to look inside the app. Make a test account for them, and never give them a real one.

## Before the first release

- [ ] Settle the Android id. It is `com.dhivalabs.lightmail` now, and can't be changed after the first release.
- [ ] Make a signing key for the stores and keep a copy in a safe place. Test builds use the debug key.
- [ ] Choose a licence if the code becomes public.
- [ ] Put the website online, so that the privacy policy has its address.
- [ ] Try the Windows version on a real Windows computer.
- [ ] Build the Android app for all kinds of processors: `packaging/android/build.sh` without `-Pabis`.
- [ ] Register an app with Microsoft, so that Outlook.com accounts can sign in.
