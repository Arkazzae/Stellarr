-- Incoming webhooks, and the rows that stand for the author of a message an
-- integration posts.
--
-- A webhook goes with its server through the foreign key and with its channel
-- through a trigger, since channels have no foreign key to hang one on. No
-- trigger deletes the author row ("Users"): a deleted channel or server takes
-- messages and webhooks through separate triggers whose order SQLite does not
-- promise, so the delete route retires the author and a housekeeping sweep
-- collects the rest. "AuthorId" is therefore a plain column: a foreign key on
-- it would block deleting either row first.

-- Which server an author row belongs to, which it keeps after its webhook or
-- installation is gone. "Kind" is 1 for a webhook and 2 for a bot. The slug
-- and the operator are the bot's.
CREATE TABLE IF NOT EXISTS "IntegrationAuthors" (
    "UserId" TEXT NOT NULL CONSTRAINT "PK_IntegrationAuthors" PRIMARY KEY,
    "ServerId" TEXT NOT NULL,
    "Kind" INTEGER NOT NULL,
    "Slug" TEXT NULL,
    "OperatorName" TEXT NULL,
    "OperatorUrl" TEXT NULL,
    CONSTRAINT "FK_IntegrationAuthors_Users_UserId" FOREIGN KEY ("UserId") REFERENCES "Users" ("Id") ON DELETE CASCADE,
    CONSTRAINT "FK_IntegrationAuthors_Servers_ServerId" FOREIGN KEY ("ServerId") REFERENCES "Servers" ("Id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "IX_IntegrationAuthors_ServerId" ON "IntegrationAuthors" ("ServerId");

-- A webhook posts to one channel as its author row. "SecretHash" is the hash
-- of the secret in its URL.
CREATE TABLE IF NOT EXISTS "Webhooks" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_Webhooks" PRIMARY KEY,
    "ServerId" TEXT NOT NULL,
    "ChannelId" TEXT NOT NULL,
    "AuthorId" TEXT NOT NULL,
    "Name" TEXT NOT NULL,
    "SecretHash" TEXT NOT NULL,
    "CreatedById" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "RotatedAt" TEXT NULL,
    CONSTRAINT "FK_Webhooks_Servers_ServerId" FOREIGN KEY ("ServerId") REFERENCES "Servers" ("Id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "IX_Webhooks_ServerId" ON "Webhooks" ("ServerId");
CREATE INDEX IF NOT EXISTS "IX_Webhooks_ChannelId" ON "Webhooks" ("ChannelId");

-- The message a post with an idempotency key made, so that a retry answers
-- with it instead of posting again.
CREATE TABLE IF NOT EXISTS "WebhookIdempotencyKeys" (
    "WebhookId" TEXT NOT NULL,
    "Key" TEXT NOT NULL,
    "ContentHash" TEXT NOT NULL,
    "MessageId" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    CONSTRAINT "PK_WebhookIdempotencyKeys" PRIMARY KEY ("WebhookId", "Key"),
    CONSTRAINT "FK_WebhookIdempotencyKeys_Webhooks_WebhookId" FOREIGN KEY ("WebhookId") REFERENCES "Webhooks" ("Id") ON DELETE CASCADE
);

DROP TRIGGER IF EXISTS "Channels_Webhooks_AfterDelete";
CREATE TRIGGER "Channels_Webhooks_AfterDelete"
AFTER DELETE ON "Channels"
BEGIN
    DELETE FROM "Webhooks" WHERE "ChannelId" = old."Id";
END;

-- A message an integration posts is not its author's post, so it does not
-- start slow mode: the trigger skips a marked message as it skips a system one.
DROP TRIGGER IF EXISTS "Messages_PostTime_AfterInsert";
CREATE TRIGGER "Messages_PostTime_AfterInsert"
AFTER INSERT ON "Messages" WHEN new."IsSystem" = 0 AND new."IntegrationKind" IS NULL
BEGIN
    INSERT INTO "ChannelPostTimes" ("ChannelId", "UserId", "LastPostedAt")
    VALUES (new."ChannelId", new."AuthorId", new."CreatedAt")
    ON CONFLICT ("ChannelId", "UserId") DO UPDATE
    SET "LastPostedAt" = max("LastPostedAt", excluded."LastPostedAt");
END;
