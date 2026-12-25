-- Certificats TLS que le système refuse, comme ceux qu'un serveur signe lui-même, et que l'utilisateur
-- a acceptés après avoir vu leur empreinte. Un seul par serveur : un autre certificat repose la question.
CREATE TABLE trusted_certificate (
    host        TEXT NOT NULL COLLATE NOCASE,
    port        INTEGER NOT NULL,
    sha256      TEXT NOT NULL,
    accepted_at TEXT NOT NULL,
    PRIMARY KEY (host, port)
) STRICT;
