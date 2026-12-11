CREATE TABLE installation_identity (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    fingerprint BLOB NOT NULL CHECK (typeof(fingerprint) = 'blob' AND length(fingerprint) = 16)
);
INSERT INTO installation_identity(singleton, fingerprint) VALUES (1, randomblob(16));
