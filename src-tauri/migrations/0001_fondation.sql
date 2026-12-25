-- Fondation : arborescence, connexions, historique des sessions, préférences.
-- Aucune colonne ne contient de secret. Une connexion référencera ses secrets
-- à partir de la migration du coffre-fort (phase 5).

CREATE TABLE folder (
    id          TEXT PRIMARY KEY NOT NULL,
    parent_id   TEXT REFERENCES folder(id),
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    environment TEXT CHECK (environment IN ('production', 'preproduction', 'development', 'personal')),
    color       TEXT,
    icon        TEXT,
    position    INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT,
    CHECK (parent_id IS NULL OR parent_id <> id)
) STRICT;
CREATE INDEX folder_parent ON folder(parent_id, position) WHERE deleted_at IS NULL;

CREATE TABLE connection (
    id                 TEXT PRIMARY KEY NOT NULL,
    folder_id          TEXT REFERENCES folder(id),
    name               TEXT NOT NULL CHECK (length(trim(name)) > 0),
    protocol           TEXT NOT NULL CHECK (protocol IN ('ssh', 'sftp', 'scp', 'ftp', 'ftps', 'telnet', 'rdp', 'vnc', 'serial')),
    host               TEXT NOT NULL,
    port               INTEGER CHECK (port BETWEEN 1 AND 65535),
    username           TEXT,
    auth_method        TEXT NOT NULL DEFAULT 'ask' CHECK (auth_method IN ('ask', 'password', 'key', 'agent', 'certificate')),
    jump_connection_id TEXT REFERENCES connection(id),
    options            TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(options)),
    description        TEXT,
    favorite           INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    color              TEXT,
    icon               TEXT,
    position           INTEGER NOT NULL DEFAULT 0,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    deleted_at         TEXT
) STRICT;
CREATE INDEX connection_folder ON connection(folder_id, position) WHERE deleted_at IS NULL;
CREATE INDEX connection_favorite ON connection(favorite) WHERE favorite = 1 AND deleted_at IS NULL;

CREATE TABLE tag (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color      TEXT,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE connection_tag (
    connection_id TEXT NOT NULL REFERENCES connection(id) ON DELETE CASCADE,
    tag_id        TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
    PRIMARY KEY (connection_id, tag_id)
) STRICT, WITHOUT ROWID;

-- Début, fin et résultat d'une session. Jamais la sortie du terminal.
CREATE TABLE session_history (
    id            TEXT PRIMARY KEY NOT NULL,
    connection_id TEXT NOT NULL REFERENCES connection(id) ON DELETE CASCADE,
    started_at    TEXT NOT NULL,
    ended_at      TEXT,
    outcome       TEXT CHECK (outcome IN ('closed', 'failed', 'interrupted')),
    CHECK ((ended_at IS NULL) = (outcome IS NULL))
) STRICT;
CREATE INDEX session_history_recent ON session_history(connection_id, started_at DESC);
CREATE INDEX session_history_open ON session_history(connection_id) WHERE ended_at IS NULL;

CREATE TABLE setting (
    key        TEXT PRIMARY KEY NOT NULL,
    value      TEXT NOT NULL CHECK (json_valid(value)),
    updated_at TEXT NOT NULL
) STRICT, WITHOUT ROWID;
