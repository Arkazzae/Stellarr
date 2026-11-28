import { memo, type KeyboardEvent, type MouseEvent } from "react";

import { Icon } from "@stellarr/icons";
import { ActivityIcon } from "@/components/activities/ActivityIcon";
import type { DragHandleProps } from "@/lib/drag/useRailDrag";
import { useLanguage } from "@/state/hooks";

export interface ChannelButtonProps {
  kind: "text" | "voice";
  name: string;
  /** Marks the channel the room is showing with `aria-current="page"`. */
  active?: boolean;
  /** Voice only; hidden at zero. */
  count?: number;
  /** Spoken form of the count, such as "2 osoby w rozmowie". */
  countLabel?: string;
  /** Messages that arrived while you were elsewhere: brightens the row and adds a badge. */
  unread?: number;
  /** This user's notification mute; shown independently of the unread badge. */
  muted?: boolean;
  /** Text only. Non-zero when the channel has a nested thread list. */
  threadCount?: number;
  threadsOpen?: boolean;
  threadsId?: string;
  onToggleThreads?: () => void;
  /** Shown on hover to whoever may edit the channel. */
  onOpenSettings?: () => void;
  /**
   * Voice only: the activity that runs on the channel, its icon at the end of
   * the row. Its words say who is inside and what a press does; the press
   * joins it, or goes back to it for someone already inside. A full one is
   * only a mark, with nothing to press.
   */
  activity?: ChannelActivity;
  onSelect: () => void;
  /** Right-click. Without it the browser's own menu is left alone. */
  onContextMenu?: (event: MouseEvent<HTMLElement>) => void;
  /**
   * Makes the main button the handle the rail sorts this row by. The rail
   * owns the pointer, the keyboard and the transform, which it puts on the
   * element around the row; a press has to travel a few pixels before it is
   * a drag, which is what lets the button be both handle and click target.
   */
  drag?: DragHandleProps;
}

export interface ChannelActivity {
  install: string;
  name: string;
  icon: string | null;
  label: string;
  /** Null where a press could not seat you: the activity is full. */
  onPress: (() => void) | null;
}

const MAX_UNREAD_SHOWN = 99;

/**
 * One channel row of the rail.
 *
 * The row is a visual group of sibling buttons (select, disclose threads, open
 * settings), never a button holding buttons, so touch and assistive technology
 * do not have to resolve nested targets. When sorting is on, only the main
 * button is the drag handle.
 */
export const ChannelButton = memo(function ChannelButton({
  kind,
  name,
  active,
  count,
  countLabel,
  unread = 0,
  muted = false,
  threadCount = 0,
  threadsOpen = false,
  threadsId,
  onToggleThreads,
  onOpenSettings,
  activity,
  onSelect,
  onContextMenu,
  drag,
}: ChannelButtonProps) {
  const { t } = useLanguage();

  const className = ["channel", active && "active", unread > 0 && "unread"]
    .filter(Boolean)
    .join(" ");

  const handleKeyDown =
    drag === undefined
      ? undefined
      : (event: KeyboardEvent<HTMLButtonElement>) => {
          // The handle hears every key first: Space picks the row up, and
          // while it is carried the arrows, Space, Enter, Tab and Escape are
          // the drag's. Enter still follows the channel, carried or not.
          drag.onKeyDown(event);
          if (event.key !== "Enter") return;
          event.preventDefault();
          onSelect();
        };

  const showThreadsToggle =
    kind === "text" && threadCount > 0 && onToggleThreads !== undefined;
  const threadsLabel = t(
    threadsOpen ? "shell.hideChannelThreads" : "shell.showChannelThreads",
    { name },
  );

  return (
    <div className={className} onContextMenu={onContextMenu}>
      <button
        type="button"
        className="channel-main"
        aria-current={active ? "page" : undefined}
        {...drag}
        onClick={onSelect}
        onKeyDown={handleKeyDown}
      >
        <span className="glyph" aria-hidden="true">
          {kind === "text" ? "#" : <Icon name="speaker" size={14} />}
        </span>
        <span className="name">{name}</span>
        {kind === "text" && muted ? (
          <span
            className="ch-muted"
            aria-label={t("channel.notificationsMuted")}
            title={t("channel.notificationsMuted")}
          >
            <Icon name="bellSlash" size={13} />
          </span>
        ) : null}
        {unread > 0 ? (
          <span className="ch-unread" aria-label={t("shell.unreadChannel", { count: unread })}>
            {unread > MAX_UNREAD_SHOWN ? `${MAX_UNREAD_SHOWN}+` : unread}
          </span>
        ) : null}
        {kind === "voice" ? (
          <span className="count" hidden={!count} aria-label={countLabel}>
            {count ?? 0}
          </span>
        ) : null}
      </button>
      {showThreadsToggle ? (
        <button
          type="button"
          className="ch-threads-toggle"
          aria-expanded={threadsOpen}
          aria-controls={threadsId}
          aria-label={threadsLabel}
          title={threadsLabel}
          onClick={onToggleThreads}
        >
          <Icon name="caret" size={10} />
        </button>
      ) : null}
      {activity === undefined ? null : activity.onPress === null ? (
        <span className="ch-act" role="img" aria-label={activity.label} title={activity.label}>
          <ActivityIcon install={activity.install} name={activity.name} icon={activity.icon} size={18} />
        </span>
      ) : (
        <button
          type="button"
          className="ch-act"
          aria-label={activity.label}
          title={activity.label}
          onClick={activity.onPress}
        >
          <ActivityIcon install={activity.install} name={activity.name} icon={activity.icon} size={18} />
        </button>
      )}
      {onOpenSettings === undefined ? null : (
        <button
          type="button"
          className="ch-cog"
          aria-label={t("channel.settingsLabel", { name })}
          title={t("voiceBar.channelSettings")}
          onClick={onOpenSettings}
        >
          <Icon name="gear" size={13} />
        </button>
      )}
    </div>
  );
});
