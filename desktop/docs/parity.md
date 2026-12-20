# Web and desktop parity audit

Post-0.3.0 baseline at `912fb9376`. Paths below are relative to [web](../../web/src/stellarr/) and [native scenes](../crates/demo/src/). A working operation in a modal counts as partial when its layout or interaction differs. Pending means the comparison still needs a hands-on test. Unsupported identifies known functional limits.

The shell comparison used a loopback production Vite build with the [synthetic rail API](../../web/bench/rail/fixture.mjs), four loose text channels, two voice channels and one section. Chrome used a disposable profile with the hub held open. The native reference used the [CPU chat example](../crates/demo/examples/chat.rs). Viewports were 1280 × 800, 980 × 700 and 680 × 680. These fixtures differ in language, history, members and permissions. Compare layout and hierarchy only. Other rows are source reviews. Live synchronization, assistive technology and Windows and Linux hardware tests remain pending.

| Screen and web reference | Native evidence | Remaining gap at baseline |
| --- | --- | --- |
| Sign-in, registration, recovery · pages/ | login.rs | Multi-step forms implemented. Native instance picker and demo change the entry layout. Provider handoff and passkey prompts need platform tests. |
| Server and channel rails · components/shell/rail | shell.rs, view.rs | Widths align at 68 and 248 px. DM tile, footer controls, category carets and voice grouping differ. Dragging channels or participants needs work. |
| Room header · components/room/RoomHeader | view.rs | 52 px bar matches. Inbox lives under +. Search, older history and channel controls differ. |
| People and mini profile · components/roster, containers/MiniProfileContainer | shell.rs, social/home.rs | Avatar column starts 16 px too low at 1280. Presence reduced to two states. Rows lack profile and context actions. Friends have a separate profile. |
| Messages · components/room/transcript | view.rs, inline.rs, code.rs | Grouped history, reactions and editing present. Toolbar, rich cards, emoji and long-script wrapping need comparison. Full paragraph bidi unsupported. |
| Composer and uploads · components/room/composer | editor.rs, suggestions.rs, chat_ops/attachments.rs | Drafts, formatting, commands and multi-file upload present. Send affordance, preview sheet and keyboard navigation differ. |
| Search, pins and threads · components/room/panels, containers/useThreadLayout | chat_ops.rs | Modal lists and thread replies lack docked and expanded layouts and in-place history jumps. |
| Inbox, events and schedules · containers/NotificationInboxContainer, EventWindowHost, ScheduledDialogContainer | chat_ops/agenda.rs | Read, RSVP and schedule flows available. Text date entry and paged dialogs differ from web. Live delivery pending. |
| Friends and DMs · containers/FriendsRoomContainer, DmChatContainer | social.rs, social/home.rs | Contacts, requests, profiles and chats present. DM file selection limited to one. Responsive call and profile layouts pending. |
| Encryption · containers/EncryptionDialogsContainer | social.rs, [client encryption](../crates/client/src/e2ee.rs) | Unlock, key changes and verification present. Trust is session-only. Inline encrypted previews unsupported. |
| Voice, video and sharing · containers/CallStage, components/voice | shell/media.rs, shell.rs | Voice strip and device controls present. Cycling individual streams differs from the stage. Video requires FFmpeg. Soundboard and shortcut parity pending. |
| User settings · containers/UserSettingsContainer, AppAppearance | appearance.rs, chat_ops/settings.rs, chat_ops/security.rs | Account and security actions available. Custom palettes fall back to Midnight. Native UI is Polish. Theme, wallpaper and provider flows need review. |
| Server settings and moderation · containers/ServerSettingsDialog, useMemberMenu | chat_ops/admin.rs, chat_ops/moderation.rs | Permission and moderation forms exist. Contextual entry points and per-role visibility need comparison. |
| Activities · containers/ActivityHost | chat_ops/activities.rs | Native quizzes supported. Arbitrary downloaded scripts unsupported by design. See [activity limits](activities.md). |

## Follow-up comparison through 6d51c5ba1

Both renderers now use the same Polish test data for the comparison. The production web fixture and a native `ChatScene::connected` scene show six identities, four text channels, two empty voice rooms, ordinary member permissions and three messages. Compare 1440 × 900 for the full roster, 1280 × 800 for the avatar strip, 980 × 700 for a hidden roster and 680 × 680 for hidden rails.

- [Rail and room](../crates/demo/src/view.rs) now align category headers, channel spacing, DM and directory tiles, inbox and panel actions. The account menu contains sign out. Local find uses Ctrl+F.
- [People](../crates/demo/src/roster.rs) now show idle, busy and offline marks and open profile cards. The card uses a plain header and opens a separate DM. Relationship and moderation controls remain incomplete.
- [History](../crates/demo/src/live.rs) has localized timestamps and day boundaries. [Channel tools](../crates/demo/src/channel_panel.rs) now display search, pins and thread lists and navigate by message ID. Expanded thread behavior still needs review.
- Remaining visible differences include native font weight, server tile shading, composer focus and narrow touch controls.

## Section and voice rail follow-up through 2b6ab7cb

The 1440 × 900 comparison uses the [web rail](../../web/src/stellarr/components/shell/rail/Rail.tsx) with a synthetic API and a [native scene](../crates/demo/src/shell/navigation.rs) with the same Polish names, IDs, permissions and messages. Two sections each contain two text rooms and one voice room. The first voice room has two participants, one muted. A third section is empty.

- [Native rail actions](../crates/demo/src/shell/navigation/drag.rs) include pointer reordering of sections and rooms, moves across sections, self joins and staff moves of other participants. Channel managers can create rooms and open section settings from the rail. The API checks the submitted layout against a fresh snapshot.
- [Hub handling](../crates/client/src/worker/navigation.rs) applies known channel and section permutations without fetching history. Access changes and reconnects request a scoped bootstrap. A lost text room causes a subscription rebuild and cache pruning. The replacement scene restores drafts only for surviving IDs in the same account and server. Server updates refresh the displayed name.
- [Wire tests](../crates/client/tests/wire.rs) cover reordered sections, channel placement and reconnect. [Loopback API tests](../crates/client/tests/support/empty.rs) exercise a second session and granting then withdrawing the last readable room. [Scene tests](../crates/demo/src/shell/navigation/tests.rs) exercise identity, permissions and stale drops with detached voice data.
- The web drag preview moves the row and shifts neighboring content. Native draws an insertion marker or target outline. Keyboard reordering still uses settings. Keyboard grab mode, screen reader announcements, automatic edge scrolling, section drag animations and custom server icons remain gaps. Test real voice transfers and touch input on Windows and Linux separately.
