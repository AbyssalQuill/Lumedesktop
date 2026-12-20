#!/usr/bin/env python3
"""Packs the original's generated lunar tables into lume-calendar's data file.

    python3 tools/lunar-data.py native-rebuild/core/calendar/lunar_data.inc \
        crates/foundation/lume-calendar/data/lunar.bin

The tables (lunar-javascript 1.7.7, MIT, by 6tail; see
native-rebuild/core/calendar/lunar_data.sources.json) are copied value for
value; only the container changes, from C++ source to a little-endian file:

    "LUNR", u32 version 1,
    u32 × 7 counts: string bytes, string offsets, festival items,
        festival lists, holidays, details, days,
    string pool, u32 offsets, u16 items, (u16 offset, u16 count) lists,
    (u16 name, u16 work) holidays, (u16 × 5) details, u16 days.
"""
import re
import struct
import sys


def array(text, name):
    body = re.search(name + r"\[\] = \{(.*?)\};", text, re.S).group(1)
    return [int(n) for n in re.findall(r"-?\d+", body)]


def pool(text):
    body = re.search(r"kStringPool\[\] =(.*?);\n", text, re.S).group(1)
    out = bytearray()
    for literal in re.findall(r'"((?:[^"\\]|\\.)*)"', body):
        i = 0
        while i < len(literal):
            c = literal[i]
            if c == "\\":
                octal = re.match(r"[0-7]{1,3}", literal[i + 1:])
                if octal:
                    out.append(int(octal.group(0), 8))
                    i += 1 + len(octal.group(0))
                    continue
                out.append(ord({"n": "\n", "t": "\t"}.get(literal[i + 1], literal[i + 1])))
                i += 2
                continue
            out.extend(c.encode("utf-8"))
            i += 1
    return bytes(out)


def main(source, target):
    text = open(source, encoding="utf-8").read()
    strings = pool(text)
    offsets = array(text, "kStringOffsets")
    items = array(text, "kFestivalItems")
    lists = array(text, "kFestivalLists")
    holidays = array(text, "kHolidays")
    details = array(text, "kDetails")
    days = array(text, "kDays")
    assert len(days) == 73414 and len(details) % 5 == 0
    out = bytearray(b"LUNR")
    out += struct.pack("<I", 1)
    out += struct.pack("<7I", len(strings), len(offsets), len(items), len(lists) // 2,
                       len(holidays) // 2, len(details) // 5, len(days))
    out += strings
    out += struct.pack(f"<{len(offsets)}I", *offsets)
    for values in (items, lists, holidays, details, days):
        out += struct.pack(f"<{len(values)}H", *values)
    open(target, "wb").write(out)


if __name__ == "__main__":
    main(*sys.argv[1:3])
