-- An account's own scope of an activity's shared storage
-- (`session.storage.mine`), kept in the tables of shared_store.sql and
-- shared_files.sql with '@' and the account's id as its Channel. Nobody else
-- reaches it, so it goes with the account: its records here, its files by
-- the uploader's foreign key, which is always that account.
CREATE TRIGGER IF NOT EXISTS "Users_ActivityOwnStore_AfterDelete"
AFTER DELETE ON "Users"
BEGIN
    DELETE FROM ActivityRecords WHERE Channel = '@' || old."Id";
END;
