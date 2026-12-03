#!/usr/bin/env python3
"""Write slint-viewer --load-data fixtures: the `Tr` strings from a
locale's .ftl (only the plain ones the given tr.slint declares), merged
with a JSON of sample state.

  python3 scripts/fixture.py <tr.slint> <locale> <state.json> > fixture.json
"""

import json
import re
import sys
from pathlib import Path


def ftl_messages(path: Path) -> dict:
    messages = {}
    for line in path.read_text().splitlines():
        m = re.match(r"^([a-z][a-z0-9-]*)\s*=\s*(.*)$", line)
        if m:
            messages[m.group(1)] = m.group(2)
    return messages


def main() -> None:
    tr_slint, locale, state_path = sys.argv[1:4]
    names = re.findall(r"in property <string> ([a-z0-9-]+);", Path(tr_slint).read_text())
    ftl = ftl_messages(Path(__file__).parent.parent / "crates/i18n/locales" / f"{locale}.ftl")
    data = json.loads(Path(state_path).read_text())
    data["Tr"] = {name: ftl.get(name, name) for name in names}
    json.dump(data, sys.stdout, ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
