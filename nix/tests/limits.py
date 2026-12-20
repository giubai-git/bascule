# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Compares the bounds of the module (option types) with those of the daemon (settings.rs)."""

import json
import re
import sys
from pathlib import Path

DAY = 86_400

module = json.loads(Path(sys.argv[1]).read_text())
source = Path(sys.argv[2]).read_text()
# Line of the settings list: field: i64 = default, "key" => |v| int(v, low, high);
daemon = {
    key: (eval(low, {"DAY": DAY}), eval(high, {"DAY": DAY}))  # noqa: S307 (constant expressions of the source)
    for key, low, high in re.findall(r'"([a-z-]+)" => \|v\| int\(v, ([^,]+), ([^)]+)\)', source)
}
errors = []
if set(daemon) != set(module):
    errors.append(f"keys: daemon {sorted(daemon)}, module {sorted(module)}")
for key, description in sorted(module.items()):
    found = re.search(r"integer between (-?\d+) and (-?\d+)", description)
    if found is None or key not in daemon:
        errors.append(f"{key}: {description!r}")
        continue
    low, high = int(found.group(1)), int(found.group(2))
    dlow, dhigh = daemon[key]
    nullable = description.startswith("null or")
    if high != dhigh or low < dlow or (nullable and dlow > 0):
        errors.append(f"{key}: module {low}..{high}{' or null' if nullable else ''}, daemon {dlow}..{dhigh}")
    else:
        print(f"{key}: module {low}..{high}{' or null' if nullable else ''}, daemon {dlow}..{dhigh}")
if errors:
    sys.exit("Bounds of the module and of the daemon differ:\n" + "\n".join(errors))
