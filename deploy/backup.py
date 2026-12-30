"""Take bounded, consistent per-database snapshots without stopping edgepanel."""
from contextlib import closing
from datetime import date
from pathlib import Path
import os
import shutil
import sqlite3
import tempfile

os.umask(0o077)
root = Path('/var/lib/edgepanel-backup')
data = Path('/opt/edgepanel/data')
today = root / date.today().isoformat()
if today.exists():
    raise SystemExit(0)
if shutil.disk_usage(root).free < 256 * 1024**2:
    raise SystemExit('Less than 256 MiB free')
stage = Path(tempfile.mkdtemp(dir=root))
try:
    for name in ('panel.db', 'system.db'):
        source = data / name
        if source.is_symlink() or not source.is_file():
            raise RuntimeError(name)
        with closing(sqlite3.connect(source.as_uri() + '?mode=ro', uri=True)) as src, \
                closing(sqlite3.connect(stage / name)) as dest:
            src.backup(dest, pages=128)
            if dest.execute('PRAGMA quick_check').fetchall() != [('ok',)]:
                raise RuntimeError(name)
    stage.rename(today)
finally:
    if stage.exists():
        shutil.rmtree(stage)
for old in sorted(root.glob('????-??-??'))[:-7]:
    if old.is_dir() and not old.is_symlink():
        shutil.rmtree(old)
