# Bots

A bot is a program that answers slash commands in the channels where a server owner installs it. A member types `/rzut 2d6`, the bot's program receives the command, and one text reply appears in the channel under the bot's name. The program runs outside Stellarr, on a host its operator chooses, and connects to your instance by itself.

This page is for the owner of an instance and for the owners of its servers. To write a bot, see [Writing a bot](../sdk/bots.md).

| Who | What they do |
| --- | --- |
| Instance owner | Admits a bot in **Cockpit → Bots**, records who runs it, hands that operator a credential, approves updates, and can disable or remove the bot for the whole instance. |
| Server owner | Installs an admitted bot on their server, chooses the channels it answers in, and accepts changes to it. Only the owner can do this. Holding `manageServer` is not enough. |
| Server member | Uses a command in a channel where the bot is installed and sees the bot's reply there. |
| Bot operator | Runs the program, its secrets, and any data it keeps. This is the author of the bot, or you, if you host it yourself. |
| Stellarr | Keeps the catalog, the installations, the channel permissions, the message history and the audit log. It starts every command and decides whether a reply may be stored. |

## What a bot can and cannot do

In this version a bot does one thing: it answers a command a member chose to run.

- **It receives** the command's name, the values the member typed into its fields, and identifiers for the server, the channel and the member. The member's identifier is different on every server and changes again if the bot is reinstalled, so two bots cannot match their members. The bot never receives the member's name, profile, roles, other messages, direct messages or voice data.
- **It replies** with one text message in the channel where the command was used, or declines to answer.
- **It cannot** read what is said in a channel, send a message nobody asked for, choose another channel, or edit or delete anything.

The bot holds no permissions of its own. The server owner's choice of channels is its grant, and a reply is accepted only while the member who used the command can still see the channel and write in it. A private channel needs nothing more than to be selected.

> [!IMPORTANT]
> Whoever runs the program receives what members type into its commands. That is why Stellarr records the operator and shows it to every server owner before they install the bot.

## Admit a bot

An author gives you a manifest, a file named `stellarr.bot.json` that lists the bot's name, its commands and who made it. You admit the bot once for the whole instance.

1. Sign in as the instance owner and open **Cockpit → Bots**.
2. Choose **Admit a bot**, pick the manifest file or paste its text, and choose **Review**. Nothing is stored yet.
3. Read the bot's commands and the permission it asks for, **Receive a command someone invokes and reply to it in its channel**. If the file is faulty, Stellarr names the fault, and `stellarr bot validate` lists every fault in a file (see [Writing a bot](../sdk/bots.md#check-a-manifest)).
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
| **Answering** or **Not answering** | **Not answering** means the program is connected but its last five commands in a row timed out, so Stellarr has stopped sending it commands for a while. |

## Install a bot on a server

Only the owner of the server can install a bot.

1. Open **Server settings → Integrations → Bots**. The list shows every enabled bot with its author, its operator and whether it is online.
2. Choose **Install** on the bot.
3. Read the screen. It shows who made the bot and who runs it (a note says so when they differ), the revision, every command with its fields, and what a command sends: the command and what the member typed after it, with identifiers for the member, the server and the channel, and nothing else. It also says that the bot's reply is visible to everyone who can read the channel and names the member who used the command.
4. Choose the text channels the bot may answer in, then complete the second step when asked.

You must choose at least one text channel, and none is chosen to begin with. A channel you create later is not included until you choose it. To change the channels, open **Manage** on the bot and choose **Save channels**. That needs no second step. If you deselect or delete the last channel, the bot stays installed with no commands and is marked **Needs a channel**.

**Uninstall** removes the bot's commands from every channel at once and cancels whatever is waiting for an answer. Replies the bot already posted stay where they are. Installing it again starts a new installation with a new identity for its members. Deleting a server uninstalls every bot on it, and giving the server to a new owner gives that owner the installations.

## What members see

- **The command list.** The composer's list has a **Bots** group, shown only in a channel where a bot has commands. Each entry shows the bot's name and its identifier, and a link opens the bot's card with its operator before anything is sent. A note under the command says that what you type goes to whoever runs the bot. A bot's commands are not offered in a thread.
- **Names that clash.** When a bot's command has the same name as one of Stellarr's own or another bot's, typing the name runs nothing: the list shows every match and the member picks one.
- **The reply.** It appears as a message from the bot, with the `bot` label, and a line above it names the member and the command, for example "Ada used /rzut". The line does not show what Ada typed, and Stellarr does not keep it.
- **While the bot works.** The member who used the command sees a line that says Stellarr is waiting for the bot. Nobody else sees it.
- **When there is no reply.** If the bot declines, the member alone sees a notice with the bot's reason, if it gave one. If the bot does not answer in time, or the server's settings changed while the command ran, the member alone sees a notice and the command goes back into the message field to send again. If the bot is not available, the member is told to try again in a moment.

The reply is an ordinary message in most respects: members can reply to it, react to it, open a thread on it and pin it under their own permissions. Nobody can edit it. A member with `manageMessages` can delete it, and so can the member who used the command. It has the same limits as a [webhook message](webhooks.md#how-a-message-looks-to-members): `@name`, `@everyone`, `@here`, `@wszyscy` and `@obecni` stay plain text, so nobody is notified, and no previews are fetched.

Slow mode applies to the member who used the command, as if they had posted, and the time is given back if the command ends without a message. While a command is pending the member cannot post another message in that channel under slow mode.

> [!NOTE]
> A client older than the release that introduced the labels shows a bot's reply as an ordinary message without the line naming who used the command. Stellarr raises the minimum client version when the feature ships, so such clients are refused at sign-in.

## Updates

An author releases an update as a new manifest with a higher version. A faulty release is replaced by a higher version, never by going back to a lower one. A version you approved once cannot be approved again with different contents.

In **Cockpit → Bots** open the bot's actions, choose **Update**, pick the new manifest and choose **Review**. Stellarr lists the differences from the approved revision and says what will happen:

| What changed | What happens |
| --- | --- |
| Only names, descriptions, the author's details or the version | Every installation moves to the new revision at once. |
| Commands were removed and nothing else needs consent | Every installation moves at once, and the removed commands stop working at once. |
| Anything else: the requested permission, an added command, an added or removed option, a changed type, or an option that became required or optional | Each installation stays on the revision its owner accepted, with that revision's commands and options. The owner is asked to accept the new one. |

Choose **Approve** with the new version (for example **Approve 1.1.0**) and complete the second step. Stellarr tells you how many installations moved at once and how many stay on an earlier revision.

> [!IMPORTANT]
> **Deploy the new program before you approve.** From the approval on, every installation whose owner accepts is sent commands in the new shape. The operator has to be running a program that handles it first. Stellarr tells the operator's program which revisions are in use, so an old revision still has to be handled while an installation is on it.

The owner of a server sees **Revision … is waiting** on the bot's pane, with the differences, and chooses **Accept revision** (a second step). Until then the installation keeps working as before.

### How long an old revision keeps working

A revision that a newer one replaced keeps working on the servers that did not accept the newer one for a number of days that you set. The default is 30. Change it in **Cockpit → Bots**, under **Superseded revisions**, as **Days a superseded revision stays supported**, from 1 to 365. A change applies at once to counts already running.

The count of a revision starts when the first newer revision is approved: with 1.1.0 approved and 1.2.0 approved later, 1.0.0 runs out 30 days after 1.1.0. When it runs out, that installation shows **Waiting for a new revision to be accepted** and has no commands until its owner accepts the newer revision. Members see the commands disappear without a reload.

## Change the operator

If someone else takes over running a bot, record it: choose **Change operator** in the bot's actions and enter the new name and address.

- Stellarr says how many installations the change suspends before you save. Each of them has no commands and shows **Waiting for a new operator to be accepted** until its server owner accepts the new operator. Commands already waiting for an answer are cancelled. Nothing is sent to the new operator until an owner accepts.
- The change **replaces the credential**. The old one stops working at once and its program is disconnected, so the previous operator cannot keep using it. The new credential is shown once, for you to give to the new operator.
- Changing the operator back to the one an installation accepted resumes that installation without a new acceptance, but the credential is replaced again.

Any edit of the recorded name or address counts as a change. Use it only for a real hand-over.

**Replace credential** in the same menu does the same to the credential alone: the old one stops, its program is disconnected, whatever was waiting for an answer is cancelled, and a new credential is shown once.

## Disable, enable and remove

- **Disable** with the switch in the bot's row. The bot disappears from the list of bots a server owner can install, its program is disconnected, and commands waiting for an answer are cancelled. Installations and their channel choices stay. The program keeps trying to connect once a minute, so **enabling** it again needs nothing from the operator. A command cancelled by disabling is not revived.
- **Remove** revokes the credential, disconnects the program and retires every installation. Replies the bot already posted keep their author and the `bot` label. Removing needs a second step.

## Limits

| Limit | Value |
| --- | --- |
| Time the bot has to answer | 15 seconds from the moment Stellarr accepts the command |
| Commands per member | 5 per 10 seconds |
| Commands waiting for an answer | 64 per installation and 256 per bot |
| Reply length | 1 to 2,000 characters (UTF-16 units) of text that is not blank |
| Text a member types into one field | 1 to 512 bytes, with no control characters |
| Commands and fields in a manifest | Up to 32 commands, each with up to 8 fields |
| A bot that went offline | Its commands stay listed for 30 seconds more, and using one answers that the bot is not available. After that they are hidden until it returns. |
| A bot that stops answering | After 5 timeouts in a row Stellarr stops sending it commands for 60 seconds, answering "not available" at once. Then it sends one as a trial. A reply or a decline resumes normal work, and another timeout doubles the pause, up to 10 minutes. |

A member over a limit is told how long to wait. Nothing is queued: a command that cannot be accepted now is not sent later. The numbers are a starting point and may change.

## Audit

The server's audit log records, with the member who acted, when a bot is installed, when its channels are edited, when a revision is accepted, when a new operator is accepted and when it is uninstalled. What the cockpit does to the catalog (admitting, approving an update, changing the operator, replacing the credential, enabling, disabling and removing) is recorded as an `operator` entry in the audit log of the instance server. Command arguments, credentials and the reasons bots give for declining are never recorded.

## Backups

A restore brings back the catalog and the installations the backup contains, including bots removed since. For that reason the restore **revokes every bot credential in the copy** and deletes every command that was waiting for an answer. No bot connects after a restore until you open **Cockpit → Bots** and choose **Replace credential** for it, then give the new credential to its operator. Accepted revisions and accepted operators come back as the copy had them. See [Restoring a backup](backups.md#restoring-a-backup).

## Troubleshooting

| Symptom | Check |
| --- | --- |
| A command does not appear in the list | The bot is enabled, installed on this server, and has not been offline for more than 30 seconds. The channel is one the owner chose. The member can see the channel and write in it. The installation is not marked **Needs a channel**, **Waiting for a new revision to be accepted** or **Waiting for a new operator to be accepted**. The command was not removed by an update. |
| The member sees that the bot is not available | The program is offline or has not reconnected, or it stopped answering and Stellarr is pausing commands to it (**Not answering**). Look at the program's log. |
| The member sees that the bot did not answer in time | The program received the command and neither replied nor declined within 15 seconds, or it is slow. The command is back in the message field. |
| A bot cannot be installed | It is not paired yet or it is disabled. |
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
| 1002, 1009 | The program sent something the instance could not read, or a message over 32 KiB. | Not expected from the SDK. Report it to the bot's author. |

A refused connection before any code (HTTP 401 or 429) appears in the log of the SDK only as a connection that could not be opened. HTTP 401 means the credential was not sent in a form Stellarr can read, which usually means a proxy removed the `Authorization` header (see [Reverse proxy and TLS](../install/reverse-proxy-and-tls.md#bot-workers)). HTTP 429 means more than 30 failed attempts in a minute from one address, and the program waits and tries again.
