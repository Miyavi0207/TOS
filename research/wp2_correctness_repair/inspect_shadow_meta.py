#!/usr/bin/env python3
"""Read-only examination of JammDB meta pages in durable-shadow images."""
import argparse, hashlib, json, pathlib, struct

def inspect(path):
    pages = []
    with path.open("rb") as f:
        for slot in range(2):
            page = f.read(4096)
            if len(page) != 4096:
                raise ValueError(f"short meta page: {path}")
            a = struct.unpack_from("<III", page, 32)
            b = struct.unpack_from("<QQQQQQ", page, 48)
            digest = hashlib.sha3_256(struct.pack(">IIIQQQQQQ", *a, *b)).digest()
            pages.append({"slot": slot, "page_type": page[8], "magic": a[1],
                "version": a[2], "page_size": b[0], "root": b[1],
                "tx_id": b[5], "hash_valid": page[8] == 3 and digest == page[96:128]})
    return pages

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("qualification", type=pathlib.Path)
    p.add_argument("output", type=pathlib.Path)
    a = p.parse_args()
    results = {}
    for image in sorted(a.qualification.glob("C*-r1/shadow.img")):
        fault = json.loads((image.parent / "before-restore.json").read_text())["fault"]
        results[image.parent.name] = {"fault": fault, "pages": inspect(image)}
    if not results:
        raise SystemExit("No qualification images found")
    a.output.write_text(json.dumps(results, indent=2) + "\n")

