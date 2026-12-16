#!/usr/bin/env python3
"""Keep only some bots' debug output in a .tun recording.

    replay_filter.py match.tun --keep alpha --keep beta > own.tun

The PLANS and SAYS lines of each block lose every entry whose tank is not named
by --keep. A debug line that cannot be parsed is dropped whole.
"""

import argparse
import base64
import sys


def read_varint(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        at += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, at
        shift += 7


def write_varint(value):
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def fields(data):
    """Each field as (number, value, raw bytes); value is bytes for sub-messages."""
    at = 0
    while at < len(data):
        start = at
        key, at = read_varint(data, at)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, at = read_varint(data, at)
        elif wire == 2:
            size, at = read_varint(data, at)
            value = data[at : at + size]
            at += size
        elif wire in (1, 5):
            value = None
            at += 8 if wire == 1 else 4
        else:
            raise ValueError("unsupported wire type")
        if at > len(data):
            raise ValueError("truncated field")
        yield number, value, data[start:at]


def tank_of(message, number):
    """The tank a message names in varint field `number`; absent means tank 0."""
    tank = 0
    for n, value, _ in fields(message):
        if n == number:
            tank = value
    return tank


def message(number, body):
    return write_varint(number << 3 | 2) + write_varint(len(body)) + body


def keep_plans(data, tanks):
    out = b""
    for _, turn, _ in fields(data):
        kept = b"".join(
            raw
            for number, value, raw in fields(turn)
            if number != 2 or tank_of(value, 1) in tanks
        )
        if any(number == 2 for number, _, _ in fields(kept)):
            out += message(1, kept)
    return out


def keep_says(data, tanks):
    return b"".join(
        raw
        for _, value, raw in fields(data)
        if tank_of(value, 2) in tanks
    )


FILTERS = {"PLANS": keep_plans, "SAYS": keep_says}
PLAIN = {
    "OBSERVE", "INPUT_MODE", "DIRECT", "ROUND", "TANKS", "START", "TICKS", "CONFIG",
    "STATE", "SETUP", "NAMES", "NAME", "KILLS", "INPUTS", ".", "",
}  # fmt: skip


def tank_names(lines):
    names = []
    for line in lines:
        tag, _, value = line.partition(" ")
        if tag == "NAMES":
            words = value.split()
            names = words[1 : 1 + int(words[0])] if words else []
        elif tag == "NAME":
            names.append(value)
    return names


def filter_line(keep, value, tanks):
    try:
        data = keep(base64.b64decode(value, validate=True), tanks)
    except (ValueError, IndexError, TypeError):
        return ""
    return base64.b64encode(data).decode() if data else ""


def strip_block(lines, names, expected):
    listed = tank_names(lines)
    if expected is not None and listed != expected:
        names = set()
    tanks = {slot for slot, name in enumerate(listed) if name in names}
    out = []
    for line in lines:
        tag, _, value = line.partition(" ")
        if tag in FILTERS:
            kept = filter_line(FILTERS[tag], value.strip(), tanks)
            if kept:
                out.append(f"{tag} {kept}")
        elif tag in PLAIN:
            out.append(line)
    return out


def strip(text, names, expected=None):
    """Keep the debug output of the tanks named in `names`.

    With `expected`, a block whose tank names differ from it keeps nothing, so a
    renamed duplicate cannot hand over the wrong tank.
    """
    out = []
    block = []
    for line in text.split("\n"):
        block.append(line)
        if line.strip() == ".":
            out += strip_block(block, names, expected)
            block = []
    return "\n".join(out + strip_block(block, names, expected))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("file")
    parser.add_argument("--keep", action="append", default=[], metavar="NAME")
    args = parser.parse_args()
    with open(args.file, encoding="utf-8") as file:
        sys.stdout.write(strip(file.read(), set(args.keep)))


if __name__ == "__main__":
    main()
