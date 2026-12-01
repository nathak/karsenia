#!/usr/bin/env python3
"""Keeps `target/` from growing: for every crate (and every test or example binary) only the newest build is kept, the older ones are removed.

    python3 tools/trim-target.py            # says what it would remove and how much space that is (changes nothing)
    python3 tools/trim-target.py --apply    # removes it
    python3 tools/trim-target.py [--apply] <folder>   # another folder than ./target (to try it)

Why: cargo names each build of a crate `name-<hash>` and never removes the old ones, so a folder that is built for months holds hundreds of
gigabytes of builds nobody uses. Nothing here is needed to build: a file removed that was still wanted is simply made again by the next build
(the only cost is its build time). Only files and folders under `target/` are touched; sources and the git history never are.

Groups (in each `debug`/`release` folder of `target/` and of `target/<triple>/`):
  deps/         files `name-<16 hex>[.ext]`: the newest per (name, extension) is kept
  incremental/  folders `name-<hash>`: the newest per name is kept
  .fingerprint/ and build/  folders `name-<16 hex>`: the newest per name is kept
"""
import os
import re
import shutil
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_FOLDERS = [a for a in sys.argv[1:] if not a.startswith("--")]
TARGET = os.path.abspath(_FOLDERS[0]) if _FOLDERS else os.path.join(ROOT, "target")
HASHED = re.compile(r"^(?P<name>.+)-(?P<hash>[0-9a-f]{16})(?P<ext>\..+)?$")


def size_of(path):
    if os.path.islink(path) or os.path.isfile(path):
        return os.lstat(path).st_size
    total = 0
    for base, _dirs, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(base, f)).st_size
            except OSError:
                pass
    return total


def newest_of(path):
    """The newest modification time of a file, or of anything in a folder (a folder's own time does not change when a file in it does)."""
    if os.path.isfile(path) or os.path.islink(path):
        return os.lstat(path).st_mtime
    newest = os.lstat(path).st_mtime
    for base, _dirs, files in os.walk(path):
        for f in files:
            try:
                newest = max(newest, os.lstat(os.path.join(base, f)).st_mtime)
            except OSError:
                pass
    return newest


def stale_in(folder, key_of, want_dirs):
    """The entries of `folder` that are not the newest of their group."""
    groups = {}
    for entry in os.listdir(folder):
        path = os.path.join(folder, entry)
        if os.path.isdir(path) != want_dirs:
            continue
        key = key_of(entry)
        if key is not None:
            groups.setdefault(key, []).append(path)
    old = []
    for paths in groups.values():
        if len(paths) > 1:
            paths.sort(key=newest_of, reverse=True)
            old.extend(paths[1:])
    return old


def deps_key(entry):
    m = HASHED.match(entry)
    return (m["name"], m["ext"] or "") if m else None


def dir_key(entry):
    m = HASHED.match(entry)
    return m["name"] if m else None


def incremental_key(entry):
    # `name-<hash>` where the hash is a short base-36 word: the name is what comes before the last dash.
    return entry.rsplit("-", 1)[0] if "-" in entry else None


def profile_folders():
    found = []
    for base, dirs, _files in os.walk(TARGET):
        depth = os.path.relpath(base, TARGET).count(os.sep) if base != TARGET else -1
        if depth > 1:
            dirs[:] = []
            continue
        for name in ("debug", "release"):
            if name in dirs:
                found.append(os.path.join(base, name))
    return found


def main():
    apply = "--apply" in sys.argv[1:]
    if not os.path.isdir(TARGET):
        print("no target folder: nothing to do")
        return
    victims = []
    for profile in profile_folders():
        for sub, key_of, want_dirs in (("deps", deps_key, False), ("incremental", incremental_key, True), (".fingerprint", dir_key, True), ("build", dir_key, True)):
            folder = os.path.join(profile, sub)
            if os.path.isdir(folder):
                victims.extend(stale_in(folder, key_of, want_dirs))
    freed = 0
    for path in victims:
        freed += size_of(path)
        if apply:
            if os.path.isdir(path) and not os.path.islink(path):
                shutil.rmtree(path, ignore_errors=True)
            else:
                try:
                    os.remove(path)
                except OSError:
                    pass
    verb = "removed" if apply else "would remove"
    print(f"{verb} {len(victims)} old builds, {freed / 1e9:.1f} GB" + ("" if apply else " (run again with --apply)"))


if __name__ == "__main__":
    main()
