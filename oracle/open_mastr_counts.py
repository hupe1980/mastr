# /// script
# requires-python = ">=3.11,<3.13"
# dependencies = ["open-mastr==1.1.0"]
# ///
"""Per-kind record counts of a full export, as open-MaStR reads it.

open-MaStR (AGPL-3.0) is the independent oracle: it runs here, in its own environment, as a
separate process, and hands back JSON. It is never linked into, vendored by or ported to
the crate. Run through `just oracle`, which compares the result with `examples/count.rs`.

    uv run --script oracle/open_mastr_counts.py Gesamtdatenexport_20261205_26.2.zip > open-mastr.json
"""

import json
import re
import sys
from zipfile import ZipFile

from open_mastr.xml_download.utils_write_to_database import read_xml_file

PART = re.compile(r"^([A-Za-z0-9]+?)(?:_([1-9][0-9]*))?\.xml$")


def main(path: str) -> None:
    counts: dict[str, int] = {}
    with ZipFile(path) as archive:
        for name in archive.namelist():
            match = PART.match(name)
            if not match:
                continue
            kind = match.group(1)
            frame = read_xml_file(archive, name)
            counts[kind] = counts.get(kind, 0) + len(frame)
            print(f"{name}: {len(frame)}", file=sys.stderr)
    print(json.dumps(dict(sorted(counts.items())), separators=(",", ":")))


if __name__ == "__main__":
    main(sys.argv[1])
