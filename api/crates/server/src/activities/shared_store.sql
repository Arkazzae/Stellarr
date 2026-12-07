-- Shared storage of activities (`session.storage`), keyed like
-- ActivityProgress without the account: an Update keeps it and an Uninstall
-- deletes it. Channel is '' for the instance scope, or the id of the voice
-- channel or direct conversation whose call ran the activity.
CREATE TABLE IF NOT EXISTS ActivityRecords (
    Source TEXT NOT NULL, Activity TEXT NOT NULL, Channel TEXT NOT NULL, Key TEXT NOT NULL,
    -- Revisions come from ActivityStoreRevisions, so none is given twice;
    -- Previous is the one this write replaced (0 when it created the record).
    Revision INTEGER NOT NULL, Previous INTEGER NOT NULL,
    Value TEXT NOT NULL, Bytes INTEGER NOT NULL,
    Author TEXT REFERENCES Users(Id) ON DELETE SET NULL,
    UpdatedAt INTEGER NOT NULL,
    PRIMARY KEY (Source, Activity, Channel, Key)
);
CREATE INDEX IF NOT EXISTS ActivityRecordsByAuthor ON ActivityRecords (Author);
CREATE INDEX IF NOT EXISTS ActivityRecordsByChannel ON ActivityRecords (Channel) WHERE Channel <> '';
CREATE TABLE IF NOT EXISTS ActivityBoards (
    Source TEXT NOT NULL, Activity TEXT NOT NULL, Channel TEXT NOT NULL, Board TEXT NOT NULL,
    UserId TEXT NOT NULL REFERENCES Users(Id) ON DELETE CASCADE,
    Score REAL NOT NULL, Data TEXT, UpdatedAt INTEGER NOT NULL,
    PRIMARY KEY (Source, Activity, Channel, Board, UserId)
);
CREATE INDEX IF NOT EXISTS ActivityBoardsRanked ON ActivityBoards (Source, Activity, Channel, Board, Score, UpdatedAt, UserId);
CREATE INDEX IF NOT EXISTS ActivityBoardsByUser ON ActivityBoards (UserId);
CREATE INDEX IF NOT EXISTS ActivityBoardsByChannel ON ActivityBoards (Channel) WHERE Channel <> '';
CREATE TABLE IF NOT EXISTS ActivityStoreRevisions (
    Source TEXT NOT NULL, Activity TEXT NOT NULL, Revision INTEGER NOT NULL,
    PRIMARY KEY (Source, Activity)
);
CREATE TRIGGER IF NOT EXISTS ActivityInstalls_Store_AfterDelete
AFTER DELETE ON ActivityInstalls
BEGIN
    DELETE FROM ActivityRecords WHERE Source = old.Source AND Activity = old.Activity;
    DELETE FROM ActivityBoards WHERE Source = old.Source AND Activity = old.Activity;
    DELETE FROM ActivityStoreRevisions WHERE Source = old.Source AND Activity = old.Activity;
END;
CREATE TRIGGER IF NOT EXISTS Channels_ActivityStore_AfterDelete
AFTER DELETE ON "Channels"
BEGIN
    DELETE FROM ActivityRecords WHERE Channel = old."Id";
    DELETE FROM ActivityBoards WHERE Channel = old."Id";
END;
CREATE TRIGGER IF NOT EXISTS DirectConversations_ActivityStore_AfterDelete
AFTER DELETE ON "DirectConversations"
BEGIN
    DELETE FROM ActivityRecords WHERE Channel = old."Id";
    DELETE FROM ActivityBoards WHERE Channel = old."Id";
END;
