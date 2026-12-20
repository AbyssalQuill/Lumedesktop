#!/usr/bin/env python3
"""Packs the original's generated almanac tables into lume-calendar's data file.

    python3 tools/almanac-data.py native-rebuild/core/almanac/almanac_data.inc \
        crates/foundation/lume-calendar/data/almanac.bin

The tables (lunar-javascript 1.7.7, MIT, by 6tail; see
native-rebuild/core/almanac/almanac_data.sources.json) are copied value for
value; only the container changes, from C++ source to a little-endian file:

    "ALMN", u32 version 1,
    u32 × 7 counts: string bytes, string offsets, years, cycles, items,
        lists, days,
    string pool, u32 offsets, u16 years, u16 cycles, u16 items,
    (u32 offset, u32 count) lists, u8 × 3 day cycles (year, month, day),
    u16 × 2 day lists (宜, 忌).
"""
import re
import struct
import sys


def array(text, name):
    body = re.search(name + r"\[\] = \{(.*?)\};", text, re.S).group(1)
    return [int(n) for n in re.findall(r"-?\d+", body)]


def pool(text):
    body = re.search(r"kStrings\[\] =(.*?);\n", text, re.S).group(1)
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
                out.append(ord(literal[i + 1]))
                i += 2
                continue
            out.extend(c.encode("utf-8"))
            i += 1
    return bytes(out)


def main(source, target):
    text = open(source, encoding="utf-8").read()
    strings = pool(text)
    offsets = array(text, "kOffsets")
    years = array(text, "kYears")
    cycles = array(text, "kCycles")
    items = array(text, "kItems")
    lists = array(text, "kLists")
    day_cycles = array(text, "kDayCycles")
    day_lists = array(text, "kDayLists")
    days = len(day_cycles) // 3
    assert days == 73414 and len(day_lists) == 2 * days and len(lists) % 2 == 0
    out = bytearray(b"ALMN")
    out += struct.pack("<I", 1)
    out += struct.pack("<7I", len(strings), len(offsets), len(years), len(cycles),
                       len(items), len(lists) // 2, days)
    out += strings
    out += struct.pack(f"<{len(offsets)}I", *offsets)
    out += struct.pack(f"<{len(years)}H", *years)
    out += struct.pack(f"<{len(cycles)}H", *cycles)
    out += struct.pack(f"<{len(items)}H", *items)
    out += struct.pack(f"<{len(lists)}I", *lists)
    out += bytes(day_cycles)
    out += struct.pack(f"<{len(day_lists)}H", *day_lists)
    open(target, "wb").write(out)
    name = lambda i: strings[offsets[i]:strings.index(b"\0", offsets[i])].decode()
    print(len(out), "bytes;", name(years[0]), name(cycles[0]), name(items[0]))


if __name__ == "__main__":
    main(*sys.argv[1:])
