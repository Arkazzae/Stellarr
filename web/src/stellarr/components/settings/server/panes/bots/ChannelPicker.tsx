import { useLanguage } from "@/state/hooks";

export interface ChannelPickerProps {
  /** What the channels are chosen for. */
  label: string;
  /** The server's text channels. */
  channels: readonly { id: string; name: string }[];
  selected: ReadonlySet<string>;
  onChange: (selected: ReadonlySet<string>) => void;
  disabled?: boolean;
}

/** Which text channels a bot may do one thing in: one checkbox for each, none ticked until the owner ticks it. */
export function ChannelPicker({ label, channels, selected, onChange, disabled = false }: ChannelPickerProps) {
  const { t } = useLanguage();

  if (channels.length === 0) return <p className="set-note">{t("srv.bots.noChannels")}</p>;

  return (
    <div className="ss-picks" role="group" aria-label={label}>
      {channels.map((channel) => (
        <label className="sec-row" key={channel.id}>
          <input
            type="checkbox"
            checked={selected.has(channel.id)}
            disabled={disabled}
            onChange={(event) => {
              const next = new Set(selected);
              if (event.target.checked) next.add(channel.id);
              else next.delete(channel.id);
              onChange(next);
            }}
          />
          <span className="sec-copy">
            <b>#{channel.name}</b>
          </span>
        </label>
      ))}
    </div>
  );
}
