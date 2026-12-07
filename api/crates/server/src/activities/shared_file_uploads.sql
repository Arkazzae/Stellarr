-- Objects of activity files on their way into the store. A key is noted here
-- before its object is written, and the note goes in the transaction that
-- writes the file's row, or with the object when the upload is refused. A
-- note left behind, by a crash between the two or a request cut short, is
-- queued for deletion by the housekeeping once its upload cannot still be
-- under way (housekeeping/unfinished.rs).
CREATE TABLE IF NOT EXISTS "ActivityFileUploads" (
    "ObjectKey" TEXT NOT NULL PRIMARY KEY,
    "StartedAt" TEXT NOT NULL
);
