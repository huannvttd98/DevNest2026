use rusqlite_migration::{M, Migrations};

/// Bump together with adding a migration below.
pub const LATEST_VERSION: usize = 5;

const V1: &str = r#"
CREATE TABLE connection_groups (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE connections (
    id                TEXT PRIMARY KEY NOT NULL,
    group_id          TEXT REFERENCES connection_groups(id) ON DELETE SET NULL,
    name              TEXT NOT NULL,
    host              TEXT NOT NULL,
    port              INTEGER NOT NULL DEFAULT 22 CHECK (port BETWEEN 1 AND 65535),
    username          TEXT NOT NULL,
    auth_type         TEXT NOT NULL CHECK (auth_type IN ('password', 'key')),
    key_source        TEXT CHECK (key_source IN ('path', 'vault')),
    key_path          TEXT,
    sort_order        INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    last_connected_at TEXT
);
CREATE INDEX idx_connections_group ON connections(group_id);

-- Encrypted secrets (see vault module). owner_id = connection id.
CREATE TABLE secrets (
    owner_id    TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('password', 'passphrase', 'private_key')),
    nonce       BLOB NOT NULL,
    ciphertext  BLOB NOT NULL,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (owner_id, kind)
);

CREATE TABLE known_hosts (
    host        TEXT NOT NULL,
    port        INTEGER NOT NULL,
    key_type    TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    added_at    TEXT NOT NULL,
    PRIMARY KEY (host, port, key_type)
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
"#;

/// v2: per-connection OpenSSH-style algorithm options (e.g. `HostKeyAlgorithms=+ssh-rsa`).
const V2: &str = "ALTER TABLE connections ADD COLUMN ssh_options TEXT NOT NULL DEFAULT '';";

/// v3: user-defined scripts (Scripts view / "Run on servers").
const V3: &str = r#"
CREATE TABLE scripts (
    id             TEXT PRIMARY KEY NOT NULL,
    name           TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    content        TEXT NOT NULL,
    needs_root     INTEGER NOT NULL DEFAULT 0,
    result_columns TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);
"#;

/// v4: `auth_type = 'agent'` (keys from a running SSH agent). SQLite cannot change a CHECK
/// constraint in place, so the table is rebuilt (nothing references `connections`).
const V4: &str = r#"
CREATE TABLE connections_v4 (
    id                TEXT PRIMARY KEY NOT NULL,
    group_id          TEXT REFERENCES connection_groups(id) ON DELETE SET NULL,
    name              TEXT NOT NULL,
    host              TEXT NOT NULL,
    port              INTEGER NOT NULL DEFAULT 22 CHECK (port BETWEEN 1 AND 65535),
    username          TEXT NOT NULL,
    auth_type         TEXT NOT NULL CHECK (auth_type IN ('password', 'key', 'agent')),
    key_source        TEXT CHECK (key_source IN ('path', 'vault')),
    key_path          TEXT,
    sort_order        INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    last_connected_at TEXT,
    ssh_options       TEXT NOT NULL DEFAULT ''
);
INSERT INTO connections_v4
    (id, group_id, name, host, port, username, auth_type, key_source, key_path,
     sort_order, created_at, updated_at, last_connected_at, ssh_options)
SELECT id, group_id, name, host, port, username, auth_type, key_source, key_path,
       sort_order, created_at, updated_at, last_connected_at, ssh_options
FROM connections;
DROP TABLE connections;
ALTER TABLE connections_v4 RENAME TO connections;
CREATE INDEX idx_connections_group ON connections(group_id);
"#;

/// v5: notes (saved commands and free text), optionally linked to a connection.
/// No foreign key on `connection_id`: see `database::notes`.
const V5: &str = r#"
CREATE TABLE notes (
    id            TEXT PRIMARY KEY NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('command', 'text')),
    title         TEXT NOT NULL,
    content       TEXT NOT NULL,
    folder        TEXT NOT NULL DEFAULT '',
    connection_id TEXT,
    pinned        INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);
CREATE INDEX idx_notes_connection ON notes(connection_id);
"#;

pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![M::up(V1), M::up(V2), M::up(V3), M::up(V4), M::up(V5)])
}
