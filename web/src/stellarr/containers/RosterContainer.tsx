import { useEffect, useMemo, useState } from "react";

import type { RosterBot } from "@/ports";
import type { PersonVM } from "@/components/view-models";

import { Roster, type RosterMenu } from "@/components/roster/Roster";
import { useMediaQuery } from "@/hooks/useMediaQuery";
import {
  useDirectory,
  useFriends,
  usePorts,
  useProfile,
  useSession,
  useUi,
} from "@/state/hooks";

import { relationTo } from "./relationTo";
import { useMemberMenu } from "./useMemberMenu";

export function RosterContainer() {
  const { people, inVoice, server } = useDirectory();
  const bots = useRosterBots(server.id);
  const ui = useUi();
  const profile = useProfile();
  const friends = useFriends();
  const { user } = useSession();
  const memberMenu = useMemberMenu();

  // From 1024 up, a closed list is the avatar column, not "no roster"; the
  // shell paints the track, the panel still has to know it is on screen.
  const wide = useMediaQuery("(min-width: 1024px)", true);

  // Presence is the only grouping. Voice state decorates a row with its
  // speaking ring but does not pull the person into a category of their own,
  // which would reshuffle the list whenever someone joins or leaves a call.
  // Someone seated anywhere is listed as their seat shows them; the ring is
  // the row's own to follow, so the list does not render while people talk.
  const { online, offline, voiceUserIds } = useMemo(() => {
    const seated = new Map(inVoice.map((person) => [person.id, person]));
    const presented = [...people, ...bots].map((person) => {
      const seat = seated.get(person.id);
      if (person.bot && seat) return { ...seat, bot: true };
      return seat ?? person;
    });
    return {
      online: presented.filter((person) => person.presence !== "offline"),
      offline: presented.filter((person) => person.presence === "offline"),
      voiceUserIds: new Set(seated.keys()),
    };
  }, [people, inVoice, bots]);

  const menu: RosterMenu = {
    ...memberMenu,
    relationOf: (userId) => relationTo(userId, user?.id, friends),
    onAddFriend: (userId) => {
      const person = people.find((candidate) => candidate.id === userId);
      if (person !== undefined) void friends.addFriend(person.displayName);
    },
    onRemoveFriend: friends.remove,
    onBlock: friends.block,
    onUnblock: friends.unblock,
    ...(user === null ? {} : { selfId: user.id }),
  };

  // A conversation has no channel roster, and the grid gives the track no
  // width there, so the panel leaves the tab order and the accessibility tree
  // as well as the screen instead of lurking at zero pixels.
  const inServer = ui.space === "server";

  return (
    <Roster
      open={inServer && ui.rosterOpen}
      mini={inServer && wide && !ui.rosterOpen}
      online={online}
      offline={offline}
      voiceUserIds={voiceUserIds}
      onExpand={() => ui.setRosterOpen(true)}
      onCollapse={() => ui.setRosterOpen(false)}
      onOpenProfile={(id, anchor) => {
        const bot = bots.find((row) => row.id === id);
        if (bot) profile.toggle(id, anchor, { kind: "bot", name: bot.displayName });
        else profile.toggle(id, anchor);
      }}
      menu={menu}
    />
  );
}

// Never add workers to the directory of people eligible for roles,
// friendships, moderation or channel mentions.
function useRosterBots(serverId: string): PersonVM[] {
  const { botCommands } = usePorts();
  const [roster, setRoster] = useState<{ serverId: string; bots: RosterBot[] }>();
  useEffect(() => {
    const read = botCommands.roster;
    if (!read) return;
    let pending: AbortController | undefined;
    function refresh() {
      if (!read) return;
      pending?.abort();
      pending = new AbortController();
      const { signal } = pending;
      void read(signal).then((bots) => {
        if (!signal.aborted) setRoster({ serverId, bots });
      }).catch(() => { /* An older server has no roster route. */ });
    }
    const unsubscribe = botCommands.onCommandsChanged(serverId, refresh);
    window.addEventListener("online", refresh);
    window.addEventListener("focus", refresh);
    refresh();
    return () => {
      pending?.abort();
      unsubscribe();
      window.removeEventListener("online", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, [botCommands, serverId]);
  return useMemo(() => roster?.serverId === serverId ? roster.bots.map((bot): PersonVM => ({
    id: bot.authorId,
    displayName: bot.name,
    initials: bot.name.slice(0, 2).toUpperCase(),
    presence: bot.online ? "online" : "offline",
    bot: true,
  })) : [], [roster, serverId]);
}
