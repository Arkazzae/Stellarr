-- A member's private conversation with a bot outlives the server the bot was
-- installed on, and still says which bot it was and who ran it. That is in
-- "IntegrationAuthors", whose rows went with their server; now they go with the
-- account alone, which the housekeeping deletes once nothing refers to it
-- (`integrations::UNNAMED_AUTHORS`). SQLite cannot drop a foreign key, so the
-- table is made again without it.
CREATE TABLE "IntegrationAuthorsKept" (
    "UserId" TEXT NOT NULL CONSTRAINT "PK_IntegrationAuthors" PRIMARY KEY,
    "ServerId" TEXT NOT NULL,
    "Kind" INTEGER NOT NULL,
    "Slug" TEXT NULL,
    "OperatorName" TEXT NULL,
    "OperatorUrl" TEXT NULL,
    CONSTRAINT "FK_IntegrationAuthors_Users_UserId" FOREIGN KEY ("UserId") REFERENCES "Users" ("Id") ON DELETE CASCADE
);
INSERT INTO "IntegrationAuthorsKept" ("UserId", "ServerId", "Kind", "Slug", "OperatorName", "OperatorUrl")
SELECT "UserId", "ServerId", "Kind", "Slug", "OperatorName", "OperatorUrl" FROM "IntegrationAuthors";
DROP TABLE "IntegrationAuthors";
ALTER TABLE "IntegrationAuthorsKept" RENAME TO "IntegrationAuthors";
CREATE INDEX "IX_IntegrationAuthors_ServerId" ON "IntegrationAuthors" ("ServerId");
