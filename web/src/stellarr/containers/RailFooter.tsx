import { memo, useSyncExternalStore } from "react";

import { Icon } from "@stellarr/icons";
import { AccountRow } from "@/components/account/AccountRow";
import { ActivityIcon } from "@/components/activities/ActivityIcon";
import { VoiceDock } from "@/components/voice/VoiceDock";
import type { PersonVM } from "@/components/view-models";
import { initials } from "@/lib/format/format";
import { TALK_ACTION } from "@/lib/keybinds/keybinds";
import {
  useAccount,
  useActivities,
  useEmoji,
  useFriends,
  useKeybinds,
  useLanguage,
  usePorts,
  useSession,
  useUi,
  useVoiceCall,
} from "@/state/hooks";

/** Stands in until the boot payload lands; a rail renders one frame before it. */
const UNKNOWN_SELF: PersonVM = {
  id: "",
  displayName: "…",
  initials: "?",
  presence: "offline",
};

/**
 * The bottom of the rail, whichever rail is on screen.
 *
 * A call and the account row belong to the session, not to the server side of
 * the app: leaving a call has to stay reachable from a conversation, and the
 * two rails would drift apart the first time one of them was edited alone.
 */
export const RailVoiceDock = memo(function RailVoiceDock() {
  return (
    <>
      <RailActivityDock />
      <RailCallDock />
    </>
  );
});

/**
 * Your own activity, while it runs: where it is (in its window, enlarged in
 * the room, or out of sight) and, the whole row, the way to it. A press shows
 * the window, or minimises it while it shows; the cross beside closes it.
 */
const RailActivityDock = memo(function RailActivityDock() {
  const ui = useUi();
  const { personal, leave } = useActivities();
  const { t } = useLanguage();
  if (personal === null) return null;
  const name = personal.title;
  const windowed = ui.activityWindowOpen && !ui.activityOpen;
  const where = ui.activityOpen
    ? t("activities.dock.enlarged")
    : windowed
      ? t("activities.dock.window")
      : t("activities.dock.background");
  const action = windowed ? t("activities.dock.minimize", { name }) : t("activities.dock.show", { name });

  return (
    <div className="rail-activity">
      <button
        type="button"
        className="rail-activity-main"
        title={action}
        onClick={windowed ? ui.hideActivityWindow : ui.showActivityWindow}
      >
        <ActivityIcon install={personal.install} name={name} icon={personal.icon} size={22} />
        <span className="ds-name">{name}</span>
        <span className="ds-time">{where}</span>
      </button>
      <button
        type="button"
        className="rail-activity-close"
        aria-label={t("activities.closeNamed", { name })}
        title={t("activities.closeNamed", { name })}
        onClick={() => leave("personal")}
      >
        <Icon name="x" size={14} />
      </button>
    </div>
  );
});

const RailCallDock = memo(function RailCallDock() {
  const ui = useUi();
  // The dock's own slice of the call: a ring that flips in it renders nothing here.
  const voice = useVoiceCall();
  const { voice: session } = useActivities();
  const { ringing } = useFriends();
  const { bindings } = useKeybinds();
  const { voiceSettings, soundboard } = usePorts();
  const settings = useSyncExternalStore(
    voiceSettings.subscribe,
    voiceSettings.getSnapshot,
    voiceSettings.getSnapshot,
  );

  // The call's own view is on screen, with its bar: a channel's stage, or the
  // conversation whose call this is.
  const callViewOpen = (!ui.activityOpen && ui.space === "server" && ui.roomView === "voice") || ui.inConversationCall;
  // The call's activity you are inside goes on while its view is away.
  const activity =
    session !== null && voice.call !== null && session.place === voice.call.channelId ? { name: session.title } : null;

  return (
    <VoiceDock
      call={voice.call}
      others={voice.others}
      ringing={ringing}
      collapsed={callViewOpen}
      sounds={voice.sounds}
      soundboardSupported={voice.soundboardEnabled && voice.soundboard.canPlay}
      soundboardLive={soundboard.live}
      onManageSounds={voice.soundboard.canManage ? () => ui.openModal("soundboard") : undefined}
      settings={settings}
      // Named on the microphone in push to talk: with a text channel open,
      // the dock is the only microphone on screen.
      talkKey={bindings[TALK_ACTION]}
      onChangeSettings={(patch) => voiceSettings.update(patch)}
      suppressorDownload={voice.suppressorDownload}
      // Device pickers and the rest of the sound live in the voice settings,
      // as from the bar's arrow.
      onOpenSoundSettings={() => ui.openModal("voice")}
      cameraSupported={voice.cameraSupported}
      onToggleMute={voice.pressMicrophone}
      onToggleDeafen={voice.toggleDeafen}
      onToggleCamera={voice.toggleCamera}
      onToggleShare={voice.toggleShare}
      onLeave={ui.leaveCall}
      // A private call has no soundboard, so the dock offers none.
      onPlaySound={voice.privateCall ? undefined : voice.playSound}
      onReturnToChannel={ui.returnToChannel}
      activity={activity}
    />
  );
});

export const RailAccount = memo(function RailAccount() {
  const { user, presence, setPresence, logout } = useSession();
  const ui = useUi();
  const { emoji: customEmoji } = useEmoji();
  const { account, update } = useAccount();

  // The presence is the status you chose, not the one the socket implies: this
  // row is where you read back what you set.
  const self: PersonVM =
    user === null
      ? UNKNOWN_SELF
      : {
          id: user.id,
          displayName: user.displayName,
          initials: initials(user.displayName),
          presence,
          ...(user.avatarUrl === undefined ? {} : { avatarUrl: user.avatarUrl }),
        };

  return (
    <AccountRow
      user={self}
      // Held by the shell, so the composer's /status can open it too.
      open={ui.accountPanelOpen}
      onOpenChange={ui.setAccountPanelOpen}
      onOpenSettings={() => ui.openModal("account")}
      panel={{
        presence,
        customStatus: account.customStatus,
        customEmoji,
        onSetPresence: setPresence,
        onSaveCustomStatus: (customStatus) => {
          void update({ customStatus }).catch(() => undefined);
        },
        onLogout: () => {
          void logout();
        },
      }}
    />
  );
});
