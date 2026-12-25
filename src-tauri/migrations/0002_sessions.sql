-- Sessions SSH : valeurs par défaut des dossiers, clés d'hôte approuvées, espaces de travail.
-- Toujours aucun secret : une clé d'hôte est publique.

ALTER TABLE folder ADD COLUMN default_username TEXT;
ALTER TABLE folder ADD COLUMN default_key_path TEXT;
ALTER TABLE folder ADD COLUMN default_jump_id TEXT REFERENCES connection(id);

-- Rattachée à l'hôte et au port, pas à la connexion : elle reste connue si la connexion est supprimée.
CREATE TABLE host_key (
    host        TEXT NOT NULL,
    port        INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    public_key  TEXT NOT NULL,
    accepted_at TEXT NOT NULL,
    PRIMARY KEY (host, port, public_key)
) STRICT, WITHOUT ROWID;

CREATE TABLE workspace (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL CHECK (length(trim(name)) > 0),
    tabs       TEXT NOT NULL CHECK (json_valid(tabs)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
) STRICT;
