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


def main():
    make(os.path.join(HERE, "v4_raw.db"), [f"PRAGMA key = \"x'{KEY_HEX}'\""])
    make(os.path.join(HERE, "v4_pass.db"), ["PRAGMA key = 'motdepasse'"])
    make(os.path.join(HERE, "v3_pass.db"), ["PRAGMA key = 'motdepasse'", "PRAGMA cipher_compatibility = 3"])
    make_wal(os.path.join(HERE, "v4_wal.db"))
    with open(os.path.join(HERE, "keys.txt"), "w") as f:
        f.write(KEY_HEX + "\n")


if __name__ == "__main__":
    main()
