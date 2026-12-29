#!/usr/bin/env python3
"""Interoperability check of the .kbak v1 format against the Python reference implementation (ksocle appbackup.py).

Used by the Rust integration test `kbak_interop`; can also be run by hand:
  kbak_interop.py read  <reference appbackup.py> <file.kbak> <passphrase> <output dir>
      -> opens the file with the reference (GCM tag, archive sha256, manifest first, sha256 and size of every item),
         extracts data/ into <output dir>, prints {"header": ..., "files": [...]} as JSON
  kbak_interop.py write <reference appbackup.py> <out.kbak> <app> <version> <host> <passphrase> <source dir>
      -> writes a .kbak of <source dir> (stored under data/) with the reference, prints its header as JSON
  kbak_interop.py probe <reference appbackup.py>
      -> exit code 0 if the reference can be imported, 3 (and the reason on stderr) otherwise
The passphrase is read from the KBAK_PASSPHRASE environment variable when the argument is "-".

The reference is imported as a module of its package (`ksocle/ksocle/appbackup.py` -> `ksocle.appbackup`, its
folder's parent put first on sys.path), so that its relative imports work; `kbmc/kbmc/appbackup.py` only re-exports
`ksocle.appbackup`: the `ksocle` folder next to the `kbmc` folder is then added to sys.path too.
"""
import importlib.util
import json
import os
import sys


def load(path):
    path = os.path.abspath(path)
    pkg_dir = os.path.dirname(path)
    if os.path.isfile(os.path.join(pkg_dir, '__init__.py')):
        root = os.path.dirname(pkg_dir)
        for extra in (root, os.path.join(os.path.dirname(root), 'ksocle')):
            if os.path.isdir(extra) and extra not in sys.path:
                sys.path.insert(0, extra)
        name = os.path.basename(pkg_dir) + '.' + os.path.splitext(os.path.basename(path))[0]
        return importlib.import_module(name)
    spec = importlib.util.spec_from_file_location('kbak_reference', path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def main(argv):
    if len(argv) < 3 or argv[1] not in ('read', 'write', 'probe'):
        print(__doc__, file=sys.stderr)
        return 2
    if argv[1] == 'probe':
        try:
            load(argv[2])
        except ImportError as e:
            print(f'{type(e).__name__}: {e}', file=sys.stderr)
            return 3
        return 0
    ref = load(argv[2])
    if argv[1] == 'read':
        _, _, _, kbak, phrase, out = argv
        phrase = os.environ['KBAK_PASSPHRASE'] if phrase == '-' else phrase
        header, manifest = ref.ouvrir(kbak, phrase, out)
        print(json.dumps({'header': header, 'files': manifest['files']}, ensure_ascii=False))
    else:
        _, _, _, out, app, version, host, phrase, src = argv
        phrase = os.environ['KBAK_PASSPHRASE'] if phrase == '-' else phrase
        header = ref.creer(out, appli=app, version=version, hote=host, phrase=phrase, dossier=src)
        print(json.dumps(header, ensure_ascii=False))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
