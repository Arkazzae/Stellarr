-- What a bot posts on its own: the channels a server's owner lets an
-- installation post in, and the keys of what it has posted.

-- Apart from "BotInstallationChannels", where commands work: neither gives the
-- other. "ChannelId" has no foreign key; the trigger below removes the row
-- with its channel. An installation from before this table has no row, so it
-- may post nowhere until its owner says where.
CREATE TABLE IF NOT EXISTS "BotInstallationMessageChannels" (
    "InstallationId" TEXT NOT NULL,
    "ChannelId" TEXT NOT NULL,
    CONSTRAINT "PK_BotInstallationMessageChannels" PRIMARY KEY ("InstallationId", "ChannelId"),
    CONSTRAINT "FK_BotInstallationMessageChannels_BotInstallations_InstallationId" FOREIGN KEY ("InstallationId") REFERENCES "BotInstallations" ("Id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "IX_BotInstallationMessageChannels_ChannelId" ON "BotInstallationMessageChannels" ("ChannelId");

-- A key a bot sent with a message to a channel, so that a repeat posts nothing;
-- the same key in another channel is another message. "TextDigest" is keyed
-- (bots/digest.rs); the text itself is kept in the message alone. "MessageId"
-- outlives the message.
CREATE TABLE IF NOT EXISTS "BotMessageKeys" (
    "InstallationId" TEXT NOT NULL,
    "ChannelId" TEXT NOT NULL,
    "Key" TEXT NOT NULL,
    "TextDigest" TEXT NOT NULL,
    "MessageId" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    CONSTRAINT "PK_BotMessageKeys" PRIMARY KEY ("InstallationId", "ChannelId", "Key"),
    CONSTRAINT "FK_BotMessageKeys_BotInstallations_InstallationId" FOREIGN KEY ("InstallationId") REFERENCES "BotInstallations" ("Id") ON DELETE CASCADE
);

DROP TRIGGER IF EXISTS "Channels_BotInstallationMessageChannels_AfterDelete";
CREATE TRIGGER "Channels_BotInstallationMessageChannels_AfterDelete"
AFTER DELETE ON "Channels"
BEGIN
    DELETE FROM "BotInstallationMessageChannels" WHERE "ChannelId" = old."Id";
END;
