-- The GIF provider the operator chose for the instance, recognised once when
-- it was saved: its type ('giphy' or 'custom'), the address as it was written
-- down then ('giphy' for GIPHY, the base of a custom provider), and for a
-- custom provider the manifest it gave, validated, as JSON. No row: nothing
-- chosen, which an installation from before the choice existed starts with.
CREATE TABLE IF NOT EXISTS "GifProviders" (
    "ServerId" TEXT NOT NULL CONSTRAINT "PK_GifProviders" PRIMARY KEY,
    "Kind" TEXT NOT NULL,
    "Address" TEXT NOT NULL,
    "Manifest" TEXT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_GifProviders_Servers_ServerId" FOREIGN KEY ("ServerId") REFERENCES "Servers" ("Id") ON DELETE CASCADE
);
