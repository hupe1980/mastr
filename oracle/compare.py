"""Compares two JSON objects of per-kind record counts; exits 1 on any difference."""

import json
import sys

ours, theirs = (json.load(open(p)) for p in sys.argv[1:3])
diff = sorted(k for k in ours.keys() | theirs.keys() if ours.get(k) != theirs.get(k))
for kind in diff:
    print(f"{kind}: mastr {ours.get(kind)} · open-MaStR {theirs.get(kind)}")
print(f"{len(ours.keys() | theirs.keys()) - len(diff)} kinds agree, {len(diff)} differ")
sys.exit(1 if diff else 0)
