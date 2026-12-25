-- Coffre-fort. Seuls des contenus chiffrés sont écrits : ni mot de passe, ni mot de passe maître,
-- ni clé utilisable. Noms, catégories et utilisateurs restent lisibles, comme ceux des connexions.

CREATE TABLE vault_meta (
    id           INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    memory_kib   INTEGER NOT NULL,
    iterations   INTEGER NOT NULL,
    lanes        INTEGER NOT NULL,
    salt         BLOB NOT NULL,
    -- Clé du coffre, enveloppée par le mot de passe maître puis, si elle existe, par la clé de secours.
    wrapped_key  BLOB NOT NULL,
    recovery_key BLOB,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
) STRICT;

CREATE TABLE secret (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL CHECK (length(trim(name)) > 0),
    category   TEXT NOT NULL CHECK (category IN
        ('ssh_password', 'account', 'ssh_key', 'passphrase', 'token', 'database', 'docker', 'rdp', 'other')),
    username   TEXT,
    public_key TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
) STRICT;

-- La version la plus récente est celle en service. Les précédentes forment l'historique.
CREATE TABLE secret_version (
    id         TEXT PRIMARY KEY NOT NULL,
    secret_id  TEXT NOT NULL REFERENCES secret(id) ON DELETE CASCADE,
    sealed     BLOB NOT NULL,
    created_at TEXT NOT NULL
) STRICT;
CREATE INDEX secret_version_recent ON secret_version(secret_id, id DESC);

-- Un secret peut servir à plusieurs connexions.
ALTER TABLE connection ADD COLUMN login_secret_id TEXT REFERENCES secret(id);
ALTER TABLE connection ADD COLUMN sudo_secret_id TEXT REFERENCES secret(id);
CREATE INDEX connection_login_secret ON connection(login_secret_id) WHERE login_secret_id IS NOT NULL;
CREATE INDEX connection_sudo_secret ON connection(sudo_secret_id) WHERE sudo_secret_id IS NOT NULL;
