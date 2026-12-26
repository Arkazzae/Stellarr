/*
 * A webhook and a bot write under a row of the instance's own, whose username
 * is generated: the kind, a colon and an id. Registration allows a colon in no
 * name, so nobody can have such a username and nobody can be called by it. A
 * screen that would print it after an "@" leaves it out.
 */

/** Whether this is the username of a bot's row and not of an account. */
export function isBotUsername(username: string): boolean {
  return username.startsWith("bot:");
}
