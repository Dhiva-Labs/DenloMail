# Store texts and release checklist

## Name and short texts

| Where | Text |
|---|---|
| Name in every store | Denlo Mail |
| Google Play, short description (80 characters at most) | A quick, private mail app for the address you already have. Free, no ads. |
| Snap Store, summary (79 at most) | A quick, private mail app for the address you already have |
| Microsoft Store, short description | A quick, free mail app that keeps your mail on your device and sends nothing to us. |
| Category | Communication (Google Play), Productivity (Microsoft Store), Productivity and Social (Snap Store) |
| Search words | mail, email, inbox, imap, private mail, mail client, labels, proxy |

## Full description

Denlo Mail is a quick, free mail app for Android, Windows and Linux. It works with the mail address you already have, and nothing is sent to us.

QUICK
Lists scroll smoothly from top to end, and mails open without a wait. When there is nothing to do, the app rests.

MAILS AS THEY WERE MADE
Pictures, colours and tables show the way the sender made them, at a size you can read on a phone. Photos and files already show up in the list, and answers stay together as one conversation.

ALL YOUR ACCOUNTS
Read all accounts in one inbox, or one at a time with its own folders. Add any account that offers IMAP. The app finds the right servers for you.

TABS
Offers, updates, forums and social mail wait in tabs of their own, apart from mail that people write to you. Move a mail to another tab, with all mail from its sender if you like, or turn the tabs off.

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

## Each store

Raise `version` in `Cargo.toml` for every release, `versionCode` in `android/app/build.gradle.kts`, and add an entry to `debian/changelog` and to the metainfo file in `packaging/linux`. Try each package before it goes out.

### Google Play

1. `packaging/android/build.sh` makes `dist/android/denlo-mail.aab`, signed with the upload key that `android/keystore.properties` names.
2. Create the app in the Play Console: Denlo Mail, app, free. The id is `com.dhivalabs.denlomail`.
3. Fill in the forms with the answers above and below, and add `store/icon-512.png`, `store/feature.png` and the pictures in `store/phone` and `store/tablet`.
4. Upload the bundle to the internal test first, install it from there, then promote it.
5. A personal developer account has to run a closed test with at least 12 people for 14 days before it can ask for production.

**Data safety.** For Google, "collected" means that data leaves the device, also when it goes only to the person's own mail provider. So the answers there are not "none":

| Question | Answer |
|---|---|
| Collects or shares data | Yes, collects. Nothing is shared: mail goes where the person sends it |
| Encrypted on the way | Yes |
| Can people have their data deleted | Yes, https://denlomail.dhivalabs.com/data/ |
| Name, email address, user IDs | Collected, needed; for app functionality and account management |
| Emails | Collected, needed; for app functionality |
| Photos, videos, sound files, files and documents | Collected, optional (attachments); for app functionality |
| Location, contacts, calendar, app activity, crash logs, device IDs | Not collected |

**Other forms.** Sign-in needed: yes, with the test account for reviewers. Ads: no. Advertising ID: no. News, health, finance or government app: no. Age: 18 and over, so that the rules for children's apps don't apply. Content rating: communication app, people can exchange mail with anyone, no content of our own.

**What's new.** The first version. Mails as they were made, tabs, labels, all accounts in one inbox, seven looks and a proxy.

### Snap Store

The name `denlo-mail` is reserved. GitHub builds the Snap for amd64 and arm64 with every push to `main`; the packages are under "Artifacts" of the run.

```sh
snapcraft upload --release=edge denlo-mail_<version>_amd64.snap
```

Move it on with `snapcraft release denlo-mail <revision> stable`. The entry was filled from `snap/snapcraft.yaml` once, and is edited on the store's website since then, where the pictures (`store/computer`, `store/banner.png`), the categories and the links were added. Change texts in both places, or switch "Update metadata on release" back on in the store's settings.

### PPA

`packaging/linux/source.sh noble resolute stonking` makes the source packages in `dist/ppa`, with every crate inside, because Launchpad builds without a network. With `KEY=<GPG key>` they are signed for the upload:

```sh
dput dhiva-apps dist/ppa/denlo-mail_<version>-1~resolute1_source.changes
```

### Microsoft Store

1. Reserve the name Denlo Mail in Partner Center. Under "Product identity" it has to say `Dhiva-Labs.DenloMail` and the publisher that `packaging/windows/msix/build.ps1` has; otherwise change them there.
2. GitHub builds and tests the package with every push to `main`: `denlo-mail-msix` under "Artifacts" of the run. The Store signs it.
3. The app needs `runFullTrust`. The reason for the form: "Denlo Mail is a desktop program with its own window. It needs full trust to run as one, to keep mail in the person's app data, to use the Windows Credential Manager and to save attachments to Downloads."
4. The Store takes no version that starts with 0, so `build.ps1` adds one to the first number: 0.1.0 becomes 1.1.0.0.
5. Add `store/icon-300.png` and the pictures in `store/computer`.
6. The first submission can go to a private audience, a list of Microsoft accounts. After a public one that can't be chosen any more.

**Features** (200 characters each at most):

- Mails show the way the sender made them, with pictures, colours and tables
- All accounts in one inbox, or one at a time with its own folders
- Tabs keep offers, updates, forums and social mail apart from mail that people write to you
- Labels with colours that your mail provider keeps, so other devices show them too
- Photos and files already show up in the list
- Seven looks, each light and dark
- Bold, lists, colours, links, pictures and files when you write, and a few seconds to take a mail back
- A proxy (SSH, SOCKS5 or HTTP) for the whole app or for one account
- No account with us, no advertising, no analytics; known tracking pictures are left out

**Search words** (seven at most): mail, email, inbox, IMAP, mail client, private mail, labels

**Form answers.** Category: Productivity. Price: free. Handles personal information: yes, with the privacy policy above. Website: https://denlomail.dhivalabs.com. Support: reachout@dhivalabs.com. Purchases, game recording, pen, AI-made content: no. Backup to OneDrive: no, because mail stays on the device. Age rating: communication app, people can exchange mail with anyone, no content of our own.

**Notes for certification.** The app needs a mail account to show anything. Give the test account for reviewers here: address, password, and that the app finds the servers by itself.

## Before the first release

- [x] Settle the Android id. It is `com.dhivalabs.denlomail`, and can't be changed after the first release.
- [x] Make an upload key for Google Play.
- [ ] Keep a copy of that key and its password in a second safe place.
- [x] Choose a licence: GPL 3.0 or later.
- [x] Build the Android app for all kinds of processors.
- [x] Put the website online, so that the privacy policy has its address.
- [ ] Make a test mail account for the reviewers of Google Play and Microsoft.
- [x] Register an app with Microsoft, so that Outlook.com accounts can sign in. It is called Denlo Mail in the Entra admin center.
