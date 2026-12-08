"""Bases de test chiffrées par l'outil SQLCipher de référence.

Usage (développement seulement) :
    python -m venv venv && venv/Scripts/pip install sqlcipher3-wheels
    venv/Scripts/python engine/tests/data/sqlcipher/make_fixtures.py
Les fichiers produits sont commités ; ce script sert à les reproduire.
"""
import os
import sqlcipher3

HERE = os.path.dirname(os.path.abspath(__file__))
KEY_HEX = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
ROWS = [(1, "alpha"), (2, "bêta"), (3, "gamma")] + [(i, "x" * 40) for i in range(4, 304)]


def make(path, pragmas):
    if os.path.exists(path):
        os.remove(path)
    c = sqlcipher3.connect(path)
    for p in pragmas:
        c.execute(p)
    c.execute("CREATE TABLE t(id INTEGER, nom TEXT)")
    c.executemany("INSERT INTO t VALUES (?, ?)", ROWS)
    c.commit()
    c.close()


def make_wal(path):
    """Base en mode WAL dont le journal n'est pas fusionné : copie faite connexion ouverte."""
    import shutil
    tmp = path + ".tmp"
    for f in (tmp, tmp + "-wal", tmp + "-shm", path, path + "-wal"):
        if os.path.exists(f):
            os.remove(f)
    c = sqlcipher3.connect(tmp)
    c.execute(f"PRAGMA key = \"x'{KEY_HEX}'\"")
    c.execute("PRAGMA journal_mode = WAL")
    c.execute("PRAGMA wal_autocheckpoint = 0")
    c.execute("CREATE TABLE t(id INTEGER, nom TEXT)")
    c.executemany("INSERT INTO t VALUES (?, ?)", ROWS[:3])
    c.commit()
    c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
    c.execute("INSERT INTO t VALUES (4, 'delta')")  # seulement dans le WAL
    c.commit()
    shutil.copy(tmp, path)
    shutil.copy(tmp + "-wal", path + "-wal")
    c.close()
    for f in (tmp, tmp + "-wal", tmp + "-shm"):
        if os.path.exists(f):
            os.remove(f)


SESSION_ID = "05" + "aa" * 32
OTHER_KEY = "ff" * 32


def make_session(root):
    """Profils Session (%APPDATA%/Session) : clé correcte, mot de passe, clé fausse."""
    import json
    import shutil
    base = os.path.join(root, "session")
    if os.path.exists(base):
        shutil.rmtree(base)
    cases = {"ok": {"key": KEY_HEX}, "mdp": {"dbHasPassword": True}, "cle": {"key": OTHER_KEY}}
    for case, cfg in cases.items():
        d = os.path.join(base, case, "AppData", "Roaming", "Session")
        os.makedirs(os.path.join(d, "sql"))
        cfg = dict(cfg, **{"window": {"width": 800}, "opengroup-pruning": True})
        with open(os.path.join(d, "config.json"), "w") as f:
            json.dump(cfg, f)
        c = sqlcipher3.connect(os.path.join(d, "sql", "db.sqlite"))
        c.execute(f"PRAGMA key = \"x'{KEY_HEX}'\"")
        c.executescript("""
            CREATE TABLE items(id STRING PRIMARY KEY ASC, json TEXT);
            CREATE TABLE conversations(id STRING PRIMARY KEY ASC, active_at INTEGER, type STRING,
                displayNameInProfile TEXT, nickname TEXT, isApproved BOOLEAN);
            CREATE TABLE messages(id STRING PRIMARY KEY ASC, json TEXT, conversationId STRING,
                source STRING, type STRING, sent_at INTEGER, received_at INTEGER, body TEXT);
        """)
        c.execute("INSERT INTO items VALUES ('number_id', ?)",
                  (json.dumps({"id": "number_id", "value": SESSION_ID + ".1"}),))
        c.execute("INSERT INTO items VALUES ('theme-setting', ?)",
                  (json.dumps({"id": "theme-setting", "value": "classic-dark"}),))
        bob, grp = "05" + "bb" * 32, "03" + "cc" * 32
        c.execute("INSERT INTO conversations VALUES (?, 1765200000000, 'private', 'Bob', 'B.', 1)", (bob,))
        c.execute("INSERT INTO conversations VALUES (?, 1765100000000, 'group', 'Groupe', NULL, 1)", (grp,))
        c.executemany("INSERT INTO messages VALUES (?, '{}', ?, ?, ?, ?, ?, ?)", [
            ("m1", bob, bob, "incoming", 1765190000000, 1765190001000, "salut"),
            ("m2", bob, SESSION_ID, "outgoing", 1765195000000, 1765195000000, "ok"),
            ("m3", grp, "05" + "dd" * 32, "incoming", 1765100000000, 1765100002000, "réunion"),
        ])
        c.commit()
        c.close()


def main():
    make(os.path.join(HERE, "v4_raw.db"), [f"PRAGMA key = \"x'{KEY_HEX}'\""])
    make(os.path.join(HERE, "v4_pass.db"), ["PRAGMA key = 'motdepasse'"])
    make(os.path.join(HERE, "v3_pass.db"), ["PRAGMA key = 'motdepasse'", "PRAGMA cipher_compatibility = 3"])
    make_wal(os.path.join(HERE, "v4_wal.db"))
    make_session(os.path.dirname(HERE))
    with open(os.path.join(HERE, "keys.txt"), "w") as f:
        f.write(KEY_HEX + "\n")


if __name__ == "__main__":
    main()
