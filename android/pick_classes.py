"""Copies some classes of a library, with all classes that they mention."""
import re
import sys
import zipfile

library, target, *wanted = sys.argv[1:]
with zipfile.ZipFile(library) as archive:
    names = set(archive.namelist())
    waiting = [f"{name}.class" for name in wanted]
    copied = set()
    while waiting:
        name = waiting.pop()
        if name in copied or name not in names:
            continue
        copied.add(name)
        archive.extract(name, target)
        mentioned = re.findall(rb"org/bouncycastle/[\w/$]+", archive.read(name))
        waiting += [f"{found.decode()}.class" for found in mentioned]
missing = [name for name in wanted if f"{name}.class" not in copied]
if missing:
    sys.exit(f"not in the library: {missing}")
