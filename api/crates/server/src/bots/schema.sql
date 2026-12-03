-- Bots: the catalog an operator admits, the revisions of each entry, what a
-- server installed, the channels an installation may answer in, and the
-- invocations waiting for an answer.
--
-- A bot goes with its server through the foreign keys and with its channel
-- through a trigger, since channels have no foreign key to hang one on. No
-- trigger deletes an author row ("Users"), for the reason given in
-- webhooks/schema.sql: "BotInstallations"."AuthorId" is a plain column, and the
-- uninstall route retires the author while a housekeeping sweep collects the
-- rest.

-- An application of the catalog. "CredentialHash" is null while the entry has
-- no valid credential; many entries may be without one, none may share one.
-- "PairedAt" is set by the first authenticated connection.
CREATE TABLE IF NOT EXISTS "BotApps" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_BotApps" PRIMARY KEY,
    "Slug" TEXT NOT NULL,
    "CurrentVersion" TEXT NOT NULL,
    "OperatorName" TEXT NOT NULL,
    "OperatorUrl" TEXT NOT NULL,
    "CredentialHash" TEXT NULL,
    "PairedAt" TEXT NULL,
    "IsEnabled" INTEGER NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "UQ_BotApps_Slug" UNIQUE ("Slug"),
    CONSTRAINT "UQ_BotApps_CredentialHash" UNIQUE ("CredentialHash")
);

-- Every revision of an application that an operator approved, with the bytes
-- that were submitted.
CREATE TABLE IF NOT EXISTS "BotRevisions" (
    "AppId" TEXT NOT NULL,
    "Version" TEXT NOT NULL,
    "Digest" TEXT NOT NULL,
    "Manifest" TEXT NOT NULL,
    "ApprovedAt" TEXT NOT NULL,
    CONSTRAINT "PK_BotRevisions" PRIMARY KEY ("AppId", "Version"),
    CONSTRAINT "FK_BotRevisions_BotApps_AppId" FOREIGN KEY ("AppId") REFERENCES "BotApps" ("Id") ON DELETE CASCADE
);

-- An application installed on a server, at the revision and for the operator
-- its owner accepted. "ActorKey" is 32 random bytes that derive the actor id
-- the bot sees.
CREATE TABLE IF NOT EXISTS "BotInstallations" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_BotInstallations" PRIMARY KEY,
    "ServerId" TEXT NOT NULL,
    "AppId" TEXT NOT NULL,
    "AuthorId" TEXT NOT NULL,
    "Version" TEXT NOT NULL,
    "OperatorName" TEXT NOT NULL,
    "OperatorUrl" TEXT NOT NULL,
    "ActorKey" BLOB NOT NULL,
    "InstalledById" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    CONSTRAINT "UQ_BotInstallations_ServerId_AppId" UNIQUE ("ServerId", "AppId"),
    CONSTRAINT "FK_BotInstallations_Servers_ServerId" FOREIGN KEY ("ServerId") REFERENCES "Servers" ("Id") ON DELETE CASCADE,
    CONSTRAINT "FK_BotInstallations_BotApps_AppId" FOREIGN KEY ("AppId") REFERENCES "BotApps" ("Id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "IX_BotInstallations_AppId" ON "BotInstallations" ("AppId");
CREATE INDEX IF NOT EXISTS "IX_BotInstallations_ServerId" ON "BotInstallations" ("ServerId");

-- The channels an installation may answer in. "ChannelId" has no foreign key;
-- a trigger below removes the row with its channel.
CREATE TABLE IF NOT EXISTS "BotInstallationChannels" (
    "InstallationId" TEXT NOT NULL,
    "ChannelId" TEXT NOT NULL,
    CONSTRAINT "PK_BotInstallationChannels" PRIMARY KEY ("InstallationId", "ChannelId"),
    CONSTRAINT "FK_BotInstallationChannels_BotInstallations_InstallationId" FOREIGN KEY ("InstallationId") REFERENCES "BotInstallations" ("Id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "IX_BotInstallationChannels_ChannelId" ON "BotInstallationChannels" ("ChannelId");

-- One invocation of a command. It goes with its server only: the installation,
-- application and channel are plain columns, since the row outlives an
-- uninstall until housekeeping. "State" is 0 pending, 1 answered, 2 declined,
-- 3 timeout, 4 invalid. "JournalSeq" is the highest "RealtimeChanges"."Seq" at
-- acceptance. "WrotePostTime" and "ReplacedPostTime" are the slow-mode time the
-- acceptance wrote and the one it replaced.
CREATE TABLE IF NOT EXISTS "BotInteractions" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_BotInteractions" PRIMARY KEY,
    "ServerId" TEXT NOT NULL,
    "InstallationId" TEXT NOT NULL,
    "AppId" TEXT NOT NULL,
    "ChannelId" TEXT NOT NULL,
    "InvokerId" TEXT NOT NULL,
    "RequestId" TEXT NOT NULL,
    "Command" TEXT NOT NULL,
    "ArgumentsDigest" TEXT NOT NULL,
    "State" INTEGER NOT NULL,
    "ExpiresAt" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "EndedAt" TEXT NULL,
    "JournalSeq" INTEGER NOT NULL,
    "WrotePostTime" TEXT NULL,
    "ReplacedPostTime" TEXT NULL,
    "MessageId" TEXT NULL,
    "ReplyDigest" TEXT NULL,
    "DeclineReason" TEXT NULL,
    CONSTRAINT "UQ_BotInteractions_Request" UNIQUE ("InstallationId", "ChannelId", "InvokerId", "RequestId"),
    CONSTRAINT "FK_BotInteractions_Servers_ServerId" FOREIGN KEY ("ServerId") REFERENCES "Servers" ("Id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "IX_BotInteractions_State_ExpiresAt" ON "BotInteractions" ("State", "ExpiresAt");
CREATE INDEX IF NOT EXISTS "IX_BotInteractions_AppId_State" ON "BotInteractions" ("AppId", "State");
CREATE INDEX IF NOT EXISTS "IX_BotInteractions_InstallationId" ON "BotInteractions" ("InstallationId");
CREATE INDEX IF NOT EXISTS "IX_BotInteractions_ServerId" ON "BotInteractions" ("ServerId");

DROP TRIGGER IF EXISTS "Channels_BotInstallationChannels_AfterDelete";
CREATE TRIGGER "Channels_BotInstallationChannels_AfterDelete"
AFTER DELETE ON "Channels"
BEGIN
    DELETE FROM "BotInstallationChannels" WHERE "ChannelId" = old."Id";
END;

-- A change to whether an account is in recovery can end what a live
-- connection may do, so it enters the journal as any change to the account
-- does, as kind 'user'. This replaces the trigger of realtime_changes.sql,
-- which existing databases have already run.
DROP TRIGGER IF EXISTS RealtimeUsersUpdate;
CREATE TRIGGER RealtimeUsersUpdate
AFTER UPDATE OF Id, SessionVersion, IsDisabled, SecurityRecoveryRequired ON Users
WHEN OLD.Id IS NOT NEW.Id
  OR OLD.SessionVersion IS NOT NEW.SessionVersion
  OR OLD.IsDisabled IS NOT NEW.IsDisabled
  OR OLD.SecurityRecoveryRequired IS NOT NEW.SecurityRecoveryRequired
BEGIN
    INSERT INTO RealtimeChanges(Kind, Subject, ServerId)
    VALUES ('user', NEW.Id, NULL);
    INSERT INTO RealtimeChanges(Kind, Subject, ServerId)
    SELECT 'user', OLD.Id, NULL
    WHERE OLD.Id IS NOT NEW.Id;
END;
