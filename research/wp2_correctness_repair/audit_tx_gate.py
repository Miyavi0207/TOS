#!/usr/bin/env python3
"""Static inventory of DBFS2 writable transactions and nearby gate checks.

This is intentionally conservative. A transaction is marked UNKNOWN unless a
write_gate::enter call appears in the same function before tx(true). The output
is an audit input, not a correctness proof.
"""
from __future__ import annotations

import argparse
import re
from pathlib import Path


FUNCTION_RE = re.compile(r"(?:pub\s+)?(?:async\s+)?fn\s+([A-Za-z0-9_]+)\s*\(")
TX_RE = re.compile(r"\btx\s*\(\s*true\s*\)")


def function_name(text: str, offset: int) -> str:
    prefix = text[:offset]
    matches = list(FUNCTION_RE.finditer(prefix))
    return matches[-1].group(1) if matches else "<module>"


def classify(path: Path, function: str) -> str:
    lowered = str(path).lower()
    if "test" in lowered or function.startswith("test_"):
        return "test"
    if function in {"init", "init_filesystem", "register_all_fs", "open_db"}:
        return "initialization"
    if "example" in lowered or "bench" in lowered or "selftest" in function:
        return "diagnostic"
    return "production"


def audit(root: Path) -> list[str]:
    rows = ["path\tline\tfunction\tkind\tgate_location\thow_verified\tstatus"]
    source = root / "source" / "Alien-main" / "_dbfs2_alien" / "dbfs2" / "src"
    for path in sorted(source.glob("*.rs")):
        text = path.read_text(encoding="utf-8")
        for match in TX_RE.finditer(text):
            line_start = text.rfind("\n", 0, match.start()) + 1
            line_prefix = text[line_start:match.start()]
            if line_prefix.lstrip().startswith("//"):
                continue
            line = text.count("\n", 0, match.start()) + 1
            function = function_name(text, match.start())
            body_start = text.rfind("{", 0, match.start())
            window = text[max(0, body_start - 1600) : match.start()]
            gated = "write_gate::enter" in window
            gate = "same-function-before-tx" if gated else "none-found"
            status = "UNKNOWN" if gated else "FAIL"
            test_scope = text.rfind("#[cfg(test)]", 0, match.start())
            next_module = text.rfind("#[cfg(not(test))]", 0, match.start())
            kind = classify(path, function)
            if test_scope >= 0 and test_scope > next_module:
                kind = "test"
            rows.append(
                "\t".join(
                    [
                        str(path.relative_to(root)).replace("\\", "/"),
                        str(line),
                        function,
                        kind,
                        gate,
                        "static-nearby-callsite",
                        status,
                    ]
                )
            )
    return rows


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    rows = audit(args.root)
    output = args.output or args.root / "research" / "wp2_correctness_repair" / "tx_gate_audit.tsv"
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(rows) + "\n", encoding="utf-8")
    print(f"wrote {len(rows) - 1} transaction rows to {output}")


if __name__ == "__main__":
    main()
