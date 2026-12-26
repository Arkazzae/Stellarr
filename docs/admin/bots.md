# Bots

A bot is a program that answers slash commands, answers members who write to it, posts messages of its own, plays sound in a voice channel, or does several of these, in the channels a server owner chooses. A member types `/rzut 2d6`, the bot's program receives the command, and one text reply appears in the channel under the bot's name. A member writes "@helium what is on this picture?", and the bot answers under that message. Or a program that watches a repository posts a line about each push. The program runs outside Stellarr, on a host its operator chooses, and connects to your instance by itself.

This page is for the owner of an instance and for the owners of its servers. To write a bot, see [Writing a bot](../sdk/bots.md).

| Who | What they do |
| --- | --- |
| Instance owner | Admits a bot in **Cockpit → Bots**, records who runs it, hands that operator a credential, approves updates, and can disable or remove the bot for the whole instance. |
| Server owner | Installs an admitted bot on their server, chooses the channels it answers in and the channels it may post in, and accepts changes to it. Only the owner can do this. Holding `manageServer` is not enough. |
| Server member | Uses a command, mentions the bot or replies to it in a channel where the bot is installed, and sees its answer there. |
| Bot operator | Runs the program, its secrets, and any data it keeps. This is the author of the bot, or you, if you host it yourself. |
| Stellarr | Keeps the catalog, the installations, the channel permissions, the message history and the audit log. It starts every command and every call, and decides what a bot may read and whether a reply or a message may be stored. |

## What a bot can and cannot do

A bot does what its manifest asks for, and you see that before you admit or install it. There are five things it can ask for.

| In the manifest | On the screen |
| --- | --- |
| `commands.respond` | **Receive a command someone invokes and reply to it in its channel** |
| `mentions.respond` | **Answer when somebody writes @{id} or replies to it**, with the bot's own identifier in place of `{id}` |
| `history.read` | **Read the recent messages of the channel when somebody calls it there, with names, times and attachments** |
| `messages.send` | **Post messages without anyone asking, in the channels a server's owner chooses for that** |
| `direct.respond` | **Answer members who write to the bot in private** |
| `voice.play` | **Join a voice channel when somebody in it calls the bot, and play sound there. It hears nothing.** |

What is true of every bot:

- **It hears nothing by itself.** What members say in a channel is not sent to it. It learns that something was said only when a member calls it: with a command, or, if it has `mentions.respond`, with a message that names it or replies to it.
- **What it receives then** are identifiers for the server, the channel and the member, and for a command its name and the values the member typed into its fields. The member's identifier is different on every server and changes again if the bot is reinstalled, so two bots cannot match their members by it.
- **It answers** with one text message in the channel where it was called, or declines.
- **It posts messages of its own** only with `messages.send`, only in the channels the server owner chose for that, and at most 30 a minute on each server. For that it learns the identifiers of those channels, and not their names or anything said in them.
- **It plays in a voice channel** only with `voice.play`, and only when a member who sits there calls it. It learns which channel that is and how many people are in it, and never who they are or what they say: there is no way for it to be sent their voices. You choose no voice channels for it. A member can bring it to a voice channel they can join themselves.
- **Private messages** require `direct.respond`. A member starts the conversation from the bot's card. The bot can read messages and attachments in that conversation while it answers. The operator receives them, and the conversation has no end-to-end encryption. Blocking the bot stops the exchange. No channel selection is required for private messages.
- **It never** receives private messages between other people, voice data, profiles, roles, e-mail addresses or anything from a channel the server owner did not choose, and it cannot edit or delete anything.

What a bot can read in a server text channel depends on its permissions.

| Permission | What the bot can read |
| --- | --- |
| None of the two below | Nothing. It never receives a member's name or a message. |
| `mentions.respond` | When a member mentions it or replies to it: that message and the one it replies to, with the names and the usernames of who wrote them, the times and the attached files, and the names of the channel and the server. |
| `history.read` | The same for the messages before that one, or before a command: up to the last 200 in that channel, and up to 100 MB of their files. |

It can read them only until it has answered, for five minutes at most, and only while the member who called it can see the channel themselves. What is said after the call is not shown to it. A bot whose program keeps what it was shown still has it afterwards, as a member who read the channel would.

The bot holds no permissions of its own. The server owner's choice of channels is its grant. A reply is accepted, and a message is shown, only while the member who called the bot can still see the channel and write in it, and a message of the bot's own only while its channel is chosen. This is checked at the moment the message is stored or shown, so nothing arrives and nothing is read after you take a channel away. A private channel needs nothing more than to be selected.

> [!IMPORTANT]
> Whoever runs the program receives what members type into its commands. With `mentions.respond` they receive the messages written to the bot, and with `history.read` also what other members said in the channel before. A bot that uses an outside service, such as a language model, may pass it on. That is why Stellarr records the operator and shows it to every server owner before they install the bot. Choose the channels with that in mind: `history.read` reaches back to before the bot was installed.

## Admit a bot

An author gives you a manifest, a file named `stellarr.bot.json` that lists the bot's name, its commands and who made it. You admit the bot once for the whole instance.

1. Sign in as the instance owner and open **Cockpit → Bots**.
2. Choose **Admit a bot**, pick the manifest file or paste its text, and choose **Review**. Nothing is stored yet.
3. Read the bot's commands and the permissions it asks for, in the words of [the table above](#what-a-bot-can-and-cannot-do). If the file is faulty, Stellarr names the fault, and `stellarr bot validate` lists every fault in a file (see [Writing a bot](../sdk/bots.md#check-a-manifest)).
4. Enter the operator's **name** and **address** (an `https://` link). Stellarr fills both from the manifest's author. Change them when someone else runs the bot, for example when you host it yourself.
5. Choose **Admit bot** and complete the second step when asked.
6. Copy the credential Stellarr shows and give it to the operator.

Every change you make on the Bots page except the review asks for a fresh second step under the instance's [MFA policy](account-security.md#instance-mfa-policy-operators).

> [!IMPORTANT]
> Stellarr shows the credential **once** and stores only a verifier. Hand it to the operator through a private channel, not through chat or an email you do not trust. Anyone who has it can connect as the bot. If it is lost, choose **Replace credential** in the bot's actions to get a new one.

Admitting the exact same file again changes nothing and makes no new credential. A manifest with an `id` that is already in the catalog is an update, not a new bot.

### Pairing and status

The operator puts the credential into the program's settings and starts it. The first connection that Stellarr accepts completes the pairing. From then on the bot's row shows these states:

| State | Meaning |
| --- | --- |
| **Enabled** or **Disabled** | Whether you allow the bot on this instance. The switch in the row changes it. |
| **Paired** or **Not paired yet** | Whether its program has ever connected. A server owner can install a bot only after it is paired and while it is enabled. |
| **Online** or **Offline** | Whether the program is connected now. A paired bot stays in the catalog while it is offline. |
| **Answering** or **Not answering** | **Not answering** means the program is connected but the last five commands and messages in a row that called it timed out, so Stellarr has stopped calling it for a while. |

## Install a bot on a server

Only the owner of the server can install a bot.

1. Open **Server settings → Integrations → Bots**. The list shows every enabled bot with its author, its operator and whether it is online.
2. Choose **Install** on the bot.
3. Read the screen. It shows who made the bot and who runs it (a note says so when they differ), the revision, every command with its fields, and what a command sends: the command and what the member typed after it, with identifiers for the member, the server and the channel, and nothing else. It also says that the bot's reply is visible to everyone who can read the channel and names the member who used the command. For a bot that answers people, reads messages or posts messages of its own, it says that too, with what the operator learns and who sees the messages.
4. Choose the text channels. **Channels for commands** are where the bot may answer. For a bot that answers mentions the list is called **Channels where members can call it**, and it is the same one for commands, mentions and reading. **Channels for messages of its own** are where it may post without being asked. You see only the list the bot has a use for. Then complete the second step when asked.

The two lists are separate: a channel where members may call the bot is not one it may fill by itself, unless you choose it in both. You must choose at least one channel in either, and none is chosen to begin with. A channel you create later is not included until you choose it. To change the channels, open **Manage** on the bot and choose **Save channels**. That needs no second step. If you deselect or delete the last channel, the bot stays installed, does nothing, and is marked **Needs a channel**.

**Uninstall** removes the bot's commands from every channel at once, cancels whatever is waiting for an answer, and ends its messages. What the bot already posted stays where it is. Installing it again starts a new installation with a new identity for its members. Deleting a server uninstalls every bot on it, and giving the server to a new owner gives that owner the installations.

## What members see

- **The command list.** The composer's list has a **Bots** group, shown only in a channel where a bot has commands. Each entry shows the bot's name and its identifier, and a link opens the bot's card with its operator before anything is sent. A note under the command says that what you type goes to whoever runs the bot. A bot's commands are not offered in a thread.
- **Names that clash.** When a bot's command has the same name as one of Stellarr's own or another bot's, typing the name runs nothing: the list shows every match and the member picks one.
- **The bots they can call.** Typing `@` lists the bots that answer mentions in that channel, beside the members. For one that reads the messages before the call the list says **Reads recent messages here when called**, and so does the bot's card.
- **The reply.** It appears as a message from the bot, with the `bot` label, and a line above it names the member and the command, for example "Ada used /rzut". The line does not show what Ada typed, and Stellarr does not keep it.
- **An answer to a message.** A member who writes `@helium` in a message, or replies to something the bot said, calls it. The answer appears as a reply to that message, and the member gets a notification of it, since it may come minutes later. Nobody else is notified. While the bot works, the channel sees that it is writing.
- **A message of the bot's own.** It appears from the bot, with the `bot` label and no line above it, since nobody used a command. It counts as unread like any message, and it notifies nobody.
- **While a command runs.** The member who used it sees a line that says Stellarr is waiting for the bot. Nobody else sees it.
- **When there is no reply.** If the bot declines, the member alone sees a notice with the bot's reason, if it gave one. If the bot does not answer in time, or the server's settings changed while the command ran, the member alone sees a notice and the command goes back into the message field to send again. If the bot is not available, the member is told to try again in a moment. A message that called the bot stays in the channel whatever happens: the member alone is told that the bot is not available, did not answer in time, or declined.

- **A bot that plays.** It is shown in the voice channel below the people, with what it plays. It takes no place of the channel's user limit, and everybody can set its volume or mute it for themselves, as for a person. It leaves when it is told to, after two minutes without a listener, or when its program is gone for 30 seconds. One bot plays in a channel at a time.

**Who is called.** Only a new message of a member calls a bot. An edit, a scheduled message, a poll, a webhook's message and another bot's message do not, so two bots cannot keep each other talking. When a member of the server has the same username as the bot's identifier, `@name` is the member, and the bot is called by a reply. One message calls three bots at most.

**Moderating a bot that plays.** A member with `moderateMembers` can remove it from a voice channel, move it to another one, and mute it for everybody. Muted, it stays muted when it is called again, until a moderator lets it be heard or the instance restarts. Uninstalling or disabling the bot, replacing its credential, or changing its operator takes it out of the channel at once.

What a bot posts is an ordinary message in most respects: members can reply to it, react to it, open a thread on it and pin it under their own permissions. Nobody can edit it. A member with `manageMessages` can delete it, and a reply can also be deleted by the member who called the bot. It is formatted as a [webhook message](webhooks.md#how-a-message-looks-to-members): `@name`, `@everyone`, `@here`, `@wszyscy` and `@obecni` stay plain text, so nobody is notified, and no previews are fetched.

Slow mode applies to the member who used the command, as if they had posted, and the time is given back if the command ends without a message. While a command is pending the member cannot post another message in that channel under slow mode. Slow mode does not apply to messages of the bot's own, as it does not to webhooks. A message that calls a bot takes the time any message of that member takes, and the bot's answer takes none.

> [!NOTE]
> A client older than the release that introduced the labels shows a bot's reply as an ordinary message without the line naming who used the command. Stellarr raises the minimum client version when the feature ships, so such clients are refused at sign-in.

## Updates

An author releases an update as a new manifest with a higher version. A faulty release is replaced by a higher version, never by going back to a lower one. A version you approved once cannot be approved again with different contents.

In **Cockpit → Bots** open the bot's actions, choose **Update**, pick the new manifest and choose **Review**. Stellarr lists the differences from the approved revision and says what will happen:

| What changed | What happens |
| --- | --- |
| Only names, descriptions, the author's details or the version | Every installation moves to the new revision at once. |
| Commands were removed and nothing else needs consent | Every installation moves at once, and the removed commands stop working at once. |
| Anything else: the requested permissions, an added command, an added or removed option, a changed type, or an option that became required or optional | Each installation stays on the revision its owner accepted, with that revision's commands and options. The owner is asked to accept the new one. |

Choose **Approve** with the new version (for example **Approve 1.1.0**) and complete the second step. Stellarr tells you how many installations moved at once and how many stay on an earlier revision.

> [!IMPORTANT]
> **Deploy the new program before you approve.** From the approval on, every installation whose owner accepts is sent commands in the new shape. The operator has to be running a program that handles it first. Stellarr tells the operator's program which revisions are in use, so an old revision still has to be handled while an installation is on it.

The owner of a server sees **Revision … is waiting** on the bot's pane, with the differences, and chooses **Accept revision** (a second step). Until then the installation keeps working as before.

A bot that asks in an update to answer mentions or to read messages can do neither on a server until its owner accepts the new revision. From then on it can in every channel chosen for its commands, so look at those channels before you accept. An update that gives one of the two up takes it away at once on every server. The same holds for playing in voice channels, which needs no channels to be chosen: once the owner accepts, members can call the bot to any voice channel they can join.

A bot that asks to post messages of its own in an update cannot do it on a server until its owner accepts the new revision, and then still nowhere until the owner chooses channels for it under **Manage**. An update that gives the permission up stops the bot's messages at once on every server. If the owner accepts such a revision, the channels chosen for messages are forgotten, so a later revision cannot bring them back by itself.

### How long an old revision keeps working

A revision that a newer one replaced keeps working on the servers that did not accept the newer one for a number of days that you set. The default is 30. Change it in **Cockpit → Bots**, under **Superseded revisions**, as **Days a superseded revision stays supported**, from 1 to 365. A change applies at once to counts already running.

The count of a revision starts when the first newer revision is approved: with 1.1.0 approved and 1.2.0 approved later, 1.0.0 runs out 30 days after 1.1.0. When it runs out, that installation shows **Waiting for a new revision to be accepted** and has no commands and posts nothing until its owner accepts the newer revision. Members see the commands disappear without a reload.

## Change the operator

If someone else takes over running a bot, record it: choose **Change operator** in the bot's actions and enter the new name and address.

- Stellarr says how many installations the change suspends before you save. Each of them has no commands, posts nothing and shows **Waiting for a new operator to be accepted** until its server owner accepts the new operator. Commands already waiting for an answer are cancelled. Nothing is sent to the new operator until an owner accepts.
- The change **replaces the credential**. The old one stops working at once and its program is disconnected, so the previous operator cannot keep using it. The new credential is shown once, for you to give to the new operator.
- Changing the operator back to the one an installation accepted resumes that installation without a new acceptance, but the credential is replaced again.

Any edit of the recorded name or address counts as a change. Use it only for a real hand-over.

**Replace credential** in the same menu does the same to the credential alone: the old one stops, its program is disconnected, whatever was waiting for an answer is cancelled, and a new credential is shown once.

## Disable, enable and remove

- **Disable** with the switch in the bot's row. The bot disappears from the list of bots a server owner can install, its program is disconnected, and commands waiting for an answer are cancelled. Installations and their channel choices stay. The program keeps trying to connect once a minute, so **enabling** it again needs nothing from the operator. A command cancelled by disabling is not revived.
- **Remove** revokes the credential, disconnects the program and retires every installation. What the bot already posted keeps its author and the `bot` label. Removing needs a second step.

## Limits

| Limit | Value |
| --- | --- |
| Time the bot has to answer a command | 15 seconds from the moment Stellarr accepts it, or 5 minutes for a bot with `history.read` |
| Time it has to answer a mention or a reply | 5 minutes |
| Commands and calls per member | 5 per 10 seconds, together |
| Commands and calls waiting for an answer | 64 per installation and 256 per bot |
| Bots one message calls | 3 |
| Length of a command's reply, and of a message of the bot's own | 1 to 2,000 characters (UTF-16 units) of text that is not blank |
| Length of an answer to a mention or a reply | As a member's message: 20,000 characters, and up to 100,000 when the rest is code in a fenced block |
| What a bot reads for one answer | 200 messages and 100 MB of files |
| Requests to read | 600 per minute for each bot, over all its servers |
| Messages of a bot's own | 30 per minute on each server. The SDK sends what is over the limit a little later. |
| Channels for messages of its own | Up to 100 on each server |
| Bots playing in a voice channel | One in each channel, and each bot in one channel of a server |
| Attempts to join a voice channel | 10 per minute for each bot on each server |
| Sound a bot plays | Up to 256 kbit/s, sent once to the instance and from there to each listener |
| Text a member types into one field | 1 to 512 bytes, with no control characters |
| Commands and fields in a manifest | Up to 32 commands, each with up to 8 fields |
| A bot that went offline | Its commands stay listed for 30 seconds more, and using one answers that the bot is not available. After that they are hidden until it returns. A mention is answered with that at once. |
| A bot that stops answering | After 5 timeouts in a row Stellarr stops calling it for 60 seconds, answering "not available" at once. Then it sends one as a trial. A reply or a decline resumes normal work, and another timeout doubles the pause, up to 10 minutes. |

A member who uses a command over a limit is told how long to wait, and one whose message calls a bot over a limit is told that the bot is not available. Nothing is queued: a command or a call that cannot be accepted now is not sent later. The numbers are a starting point and may change.

## Audit

The server's audit log records, with the member who acted, when a bot is installed, when its channels are edited (those for commands and those for its own messages, each under its own name), when a revision is accepted, when a new operator is accepted and when it is uninstalled. What the cockpit does to the catalog (admitting, approving an update, changing the operator, replacing the credential, enabling, disabling and removing) is recorded as an `operator` entry in the audit log of the instance server. Command arguments, credentials and the reasons bots give for declining are never recorded. The messages a bot posts have no entries of their own: they are in the channel, under its name. What a bot reads is not recorded one by one. That a bot was called to a voice channel is recorded, with the member, the bot and the channel, and so is a moderator removing it or moving it; what it played is not. The entries say who let it read, in which channels and since when, and the instance's request log has a line for each request with the time and the identifiers, and with no text, name or file name.

## Backups

A restore brings back the catalog and the installations the backup contains, including bots removed since. For that reason the restore **revokes every bot credential in the copy** and deletes every command and call that was waiting for an answer. No bot connects after a restore until you open **Cockpit → Bots** and choose **Replace credential** for it, then give the new credential to its operator. Accepted revisions, accepted operators and the chosen channels come back as the copy had them, so a server owner who took a channel away from a bot since the backup should do it again before you give out the new credential. The keys that keep a bot from posting the same message twice are deleted, because the messages may not be in the copy. See [Restoring a backup](backups.md#restoring-a-backup).

## Troubleshooting

| Symptom | Check |
| --- | --- |
| A command does not appear in the list | The bot is enabled, installed on this server, and has not been offline for more than 30 seconds. The channel is one the owner chose. The member can see the channel and write in it. The installation is not marked **Needs a channel**, **Waiting for a new revision to be accepted** or **Waiting for a new operator to be accepted**. The command was not removed by an update. |
| `@name` does not call the bot | It is listed when you type `@` in that channel. If not, look for what the row above lists, and under **Manage** whether the accepted revision answers mentions. If a member of the server has that username, `@name` is the member: reply to a message of the bot instead. An edited message calls nobody. |
| The member sees that the bot is not available | The program is offline or has not reconnected, it stopped answering and Stellarr is pausing calls to it (**Not answering**), or the member called bots more than five times in ten seconds. Look at the program's log. |
| The member sees that the bot did not answer in time | The program was called and neither replied nor declined in the time it has, or it is slow. A command is back in the message field; a message stays in the channel. |
| A bot cannot be installed | It is not paired yet or it is disabled. |
| A bot does not come to the voice channel | The member sits in a voice channel of this server and could join it by themselves. No other bot plays there, and this one plays in no other channel of the server. Under **Manage** the accepted revision asks to play: if not, look for **Revision … is waiting**. |
| A bot is in the voice channel and nobody hears it | It is not muted by a moderator, and not by you or turned down in its menu. Its program may be paused or have nothing to play: the channel shows whether it plays. |
| A bot does not post its own messages | The bot is **Online**. Under **Manage** at least one channel is ticked in **Channels for messages of its own**. If that list is missing, the revision you accepted does not ask to post: look for **Revision … is waiting**. The installation is not marked **Waiting for a new revision to be accepted** or **Waiting for a new operator to be accepted**. Otherwise the program's log has the code of the refusal ([what each means](../sdk/bots.md#when-a-message-is-not-posted)). |
| The program cannot connect | See the table below. |

### What the log shows

The operator's program reports why it stopped or cannot connect. These are the close codes of the connection:

| Code | Meaning | What to do |
| --- | --- | --- |
| 4401 | The credential is unknown, revoked or replaced. Changing the operator, replacing the credential, removing the bot and restoring a backup all do this. | The operator needs the new credential from you. The program does not retry. |
| 4403 | The bot is disabled in Cockpit. | Enable it. The program tries again once a minute. |
| 4001 | Another program connected with the same credential and took over. | Run one program per credential. The program that was replaced does not retry. |
| 1013 | The instance is overloaded, or a second program connected within 5 seconds of another with the same credential. | The program retries after a pause. If two programs share the credential, stop one. |
| 1012 | The instance is restarting. | The program reconnects by itself. |
| 1001 | The instance heard nothing from the program for 45 seconds. | The program reconnects by itself. Check for a blocked event loop or a network that drops the connection. |
| 1002, 1009 | The program sent something the instance could not read, or a message over 640 KiB. | Not expected from the SDK. Report it to the bot's author. |

A connection that is refused before any code (HTTP 401 or 429) or never gets through appears in the log of the SDK as one that could not be opened. Releases of the SDK from `0.6.4` on add a line that starts with `why it could not be opened:` and names what they found, for example a certificate that is not trusted or a proxy that does not pass WebSocket upgrades on. HTTP 401 means the credential was not sent in a form Stellarr can read, which usually means a proxy removed the `Authorization` header (see [Reverse proxy and TLS](../install/reverse-proxy-and-tls.md#bot-workers)). HTTP 429 means more than 30 failed attempts in a minute from one address, and the program waits and tries again.
