-- Files in the shared storage of activities (`session.storage.files`): the
-- bytes are an object in the store under a random key, the row says whose
-- they are. Channel is '' for the instance scope, as in shared_store.sql.
-- Every way a row goes queues its object for deletion, the delete of an
-- account's rows by the foreign key included.
CREATE TABLE IF NOT EXISTS "ActivityStoredFiles" (
    "Id" TEXT NOT NULL PRIMARY KEY,
    "Source" TEXT NOT NULL, "Activity" TEXT NOT NULL, "Channel" TEXT NOT NULL,
    "Name" TEXT NOT NULL, "ContentType" TEXT NOT NULL, "SizeBytes" INTEGER NOT NULL,
    "UploadedById" TEXT NOT NULL REFERENCES "Users"("Id") ON DELETE CASCADE,
    "ObjectKey" TEXT NOT NULL,
    "CreatedAt" INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS "ActivityStoredFilesByScope" ON "ActivityStoredFiles" ("Source", "Activity", "Channel", "Id");
CREATE INDEX IF NOT EXISTS "ActivityStoredFilesByUploader" ON "ActivityStoredFiles" ("UploadedById");
CREATE INDEX IF NOT EXISTS "ActivityStoredFilesByChannel" ON "ActivityStoredFiles" ("Channel") WHERE "Channel" <> '';
CREATE TRIGGER IF NOT EXISTS "ActivityStoredFiles_Objects_AfterDelete"
AFTER DELETE ON "ActivityStoredFiles"
BEGIN
    INSERT OR IGNORE INTO "ObjectDeletions" ("ObjectKey", "QueuedAt")
    VALUES (old."ObjectKey", strftime('%Y-%m-%d %H:%M:%f', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS "ActivityInstalls_Files_AfterDelete"
AFTER DELETE ON "ActivityInstalls"
BEGIN
    DELETE FROM "ActivityStoredFiles" WHERE "Source" = old."Source" AND "Activity" = old."Activity";
END;
CREATE TRIGGER IF NOT EXISTS "Channels_ActivityFiles_AfterDelete"
AFTER DELETE ON "Channels"
BEGIN
    DELETE FROM "ActivityStoredFiles" WHERE "Channel" = old."Id";
END;
CREATE TRIGGER IF NOT EXISTS "DirectConversations_ActivityFiles_AfterDelete"
AFTER DELETE ON "DirectConversations"
BEGIN
    DELETE FROM "ActivityStoredFiles" WHERE "Channel" = old."Id";
END;
