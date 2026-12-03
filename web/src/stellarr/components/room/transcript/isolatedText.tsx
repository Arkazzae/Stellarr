import type { ReactNode } from "react";

import type { MessageKey, Translator } from "@/i18n";

// Private-use characters: nothing a catalog or a value of ours says contains them.
const OPEN = "";
const CLOSE = "";
const MARKER = new RegExp(`(${OPEN}\\d+${CLOSE})`);
const INDEX = new RegExp(`^${OPEN}(\\d+)${CLOSE}$`);

/**
 * A sentence of the catalog with each value in a run isolated for direction.
 *
 * What a manifest says (a bot's name, a command, the reason for a decline) can
 * hold characters that reorder what is beside it, so it never joins the
 * sentence as plain text: the translator is given a marker in its place, and
 * the marker is replaced by the value inside a `<bdi>`. The values are never
 * handed to the translator.
 */
export function isolatedMessage(
  t: Translator,
  key: MessageKey,
  values: Readonly<Record<string, string>>,
): ReactNode[] {
  const names = Object.keys(values);
  const markers = Object.fromEntries(names.map((name, index) => [name, `${OPEN}${index}${CLOSE}`]));
  return t(key, markers)
    .split(MARKER)
    .map((part, at) => {
      const index = INDEX.exec(part)?.[1];
      const name = index === undefined ? undefined : names[Number(index)];
      return name === undefined ? part : <bdi key={at}>{values[name]}</bdi>;
    });
}
