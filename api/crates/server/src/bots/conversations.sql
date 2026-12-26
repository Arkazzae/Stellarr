-- What called a bot. "Kind" of "BotInteractions" is 0 for a command, 1 for a
-- mention, 2 for a reply and 3 for a message written to it in private, whose
-- conversation is then "ChannelId". "SourceMessageId" is the message of the last
-- three, a plain column: deleting the message ends the interaction in the same
-- transaction (messages/edit.rs), and the row is swept with the others.
CREATE INDEX IF NOT EXISTS "IX_BotInteractions_SourceMessageId" ON "BotInteractions" ("SourceMessageId")
WHERE "SourceMessageId" IS NOT NULL;
