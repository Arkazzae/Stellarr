import { memo, useCallback, useMemo, type MouseEventHandler, type RefCallback } from "react";

import { ChannelButton, type ChannelActivity } from "@/components/shell/rail/ChannelButton";
import type { ChannelMenuRaiser, RailSortRefs } from "@/components/shell/rail/railTypes";
import { carries } from "@/components/shell/rail/useRailMoves";
import { VoiceOccupantRow } from "@/components/shell/rail/VoiceOccupantRow";
import type { PersonVM, VoiceChannelVM } from "@/components/view-models";
import type { DragHandleProps } from "@/lib/drag/useRailDrag";
import { useLanguage } from "@/state/hooks";

export interface RailVoiceListProps {
  channels: VoiceChannelVM[];
  activeChannelId: string | null;
  /** Whose occupant row gets `.me`. */
  selfId: string;
  /** Whose move the server has not confirmed yet. */
  movingUserId: string | null;
  onJoin: (channelId: string) => void;
  /** Joins what runs on the channel, or goes back to it from inside. */
  onJoinActivity?: (channelId: string) => void;
  /** Already gated on who may edit; absent hides the cog. */
  onOpenSettings?: (channelId: string) => void;
  menuFor?: ChannelMenuRaiser;
  personMenuFor?: (person: PersonVM) => MouseEventHandler<HTMLElement>;
  /** Where this list sits in the rail's sort of channels. */
  sort: RailSortRefs;
  /** Staff may carry people other than themselves; you can always carry yourself. */
  canMoveOthers?: boolean;
  /** The handle that carries a seated person to another channel. */
  carry?: (channelId: string, personId: string) => DragHandleProps;
  /** Tells someone sitting down from someone moving here. */
  arrives?: (personId: string) => boolean;
}

interface VoiceChannelNodeProps {
  channel: VoiceChannelVM;
  active: boolean;
  selfId: string;
  /** Whose move is unconfirmed, when they sit here; null otherwise. */
  movingUserId: string | null;
  onJoin: (channelId: string) => void;
  onJoinActivity?: (channelId: string) => void;
  onOpenSettings?: (channelId: string) => void;
  menuFor?: ChannelMenuRaiser;
  personMenuFor?: (person: PersonVM) => MouseEventHandler<HTMLElement>;
  itemRef: RefCallback<HTMLElement>;
  drag?: DragHandleProps;
  canMoveOthers: boolean;
  carry?: (channelId: string, personId: string) => DragHandleProps;
  arrives?: (personId: string) => boolean;
}

/**
 * One voice channel with the people seated under it. Everything it takes
 * stays the same object while the channel does, so another channel's seat
 * moving, or the rail rendering for a message elsewhere, does not render it.
 */
const VoiceChannelNode = memo(function VoiceChannelNode({
  channel,
  active,
  selfId,
  movingUserId,
  onJoin,
  onJoinActivity,
  onOpenSettings,
  menuFor,
  personMenuFor,
  itemRef,
  drag,
  canMoveOthers,
  carry,
  arrives,
}: VoiceChannelNodeProps) {
  const { t } = useLanguage();
  const { id, name, sectionId, activity } = channel;
  const count = channel.occupants.length;
  const select = useCallback(() => onJoin(id), [onJoin, id]);
  // One mark for the channel, where each person inside used to carry one.
  const mark = useMemo<ChannelActivity | undefined>(() => {
    if (activity === undefined || onJoinActivity === undefined) return undefined;
    const inside = activity.participants.length;
    const mine = activity.participants.includes(selfId);
    // A press on a full one would seat you in the call and then fail at the activity.
    const full = !mine && activity.seats != null && inside >= activity.seats;
    const label = mine
      ? t("activities.markInside", { name: activity.name })
      : full
        ? t("activities.markFull", { name: activity.name, count: inside })
        : t("activities.markJoin", { name: activity.name, count: inside });
    return {
      install: activity.install,
      name: activity.name,
      icon: activity.icon,
      label,
      onPress: full ? null : () => onJoinActivity(id),
    };
  }, [activity, onJoinActivity, selfId, id, t]);
  const openSettings = useMemo(
    () => (onOpenSettings === undefined ? undefined : () => onOpenSettings(id)),
    [onOpenSettings, id],
  );
  const contextMenu = useMemo(
    () => menuFor?.({ id, kind: "voice", name, unread: 0, sectionId }),
    [menuFor, id, name, sectionId],
  );

  return (
    <div ref={itemRef} className="voice-channel-drop">
      <ChannelButton
        kind="voice"
        name={name}
        active={active}
        count={count}
        countLabel={t("shell.peopleInCall", { count })}
        onOpenSettings={openSettings}
        activity={mark}
        onSelect={select}
        onContextMenu={contextMenu}
        drag={drag}
      />
      <ul className="voice-occupants">
        {channel.occupants.map((person) => (
          <VoiceOccupantRow
            key={person.id}
            person={person}
            self={person.id === selfId}
            moving={movingUserId === person.id}
            drag={
              carry !== undefined && carries(person.id, { selfId, canMoveOthers, movingUserId })
                ? carry(id, person.id)
                : undefined
            }
            menuFor={personMenuFor}
            arrives={arrives}
          />
        ))}
      </ul>
    </div>
  );
});

/**
 * The voice channels of one rail group, each with the people seated under it.
 *
 * A voice row is three things at once: a click joins the call, the row's
 * button is the handle the rail sorts channels by, and the row with its people
 * is where a person carried from anywhere in the rail is dropped. Each person
 * is a handle of their own, so the two drags never start from the same press.
 */
export function RailVoiceList({
  channels,
  activeChannelId,
  selfId,
  movingUserId,
  onJoin,
  onJoinActivity,
  onOpenSettings,
  menuFor,
  personMenuFor,
  sort: { list, item, handle },
  canMoveOthers = false,
  carry,
  arrives,
}: RailVoiceListProps) {
  return (
    <div className="rail-list" ref={list}>
      {channels.map((channel) => (
        <VoiceChannelNode
          key={channel.id}
          channel={channel}
          active={channel.id === activeChannelId}
          selfId={selfId}
          movingUserId={
            channel.occupants.some((person) => person.id === movingUserId) ? movingUserId : null
          }
          onJoin={onJoin}
          onJoinActivity={onJoinActivity}
          onOpenSettings={onOpenSettings}
          menuFor={menuFor}
          personMenuFor={personMenuFor}
          itemRef={item(channel.id)}
          drag={handle?.(channel.id)}
          canMoveOthers={canMoveOthers}
          carry={carry}
          arrives={arrives}
        />
      ))}
    </div>
  );
}
