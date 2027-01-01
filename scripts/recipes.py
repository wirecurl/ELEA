"""Writes the recipes by which the server makes a model of a published file.

A recipe is a list of pieces, each beginning with a number: twice the length of the piece, plus one when its bytes
follow. Other pieces are of the published file, and a second number says where: how far behind the end of the last such
piece, twice that, or before it, twice that less one. Numbers are in LEB128.
"""


def number(value: int) -> bytes:
    encoded = bytearray()
    while value > 0x7F:
        encoded.append(value & 0x7F | 0x80)
        value >>= 7
    return bytes([*encoded, value])


def encoded(joined: list[tuple[int, int] | bytes]) -> bytes:
    """The recipe of these pieces: bytes, or where one of the published file begins and how long it is."""
    recipe, end = b"", 0
    for piece in joined:
        if isinstance(piece, bytes):
            recipe += number(len(piece) * 2 + 1) + piece
            continue
        start, length = piece
        recipe += number(length * 2) + number((start - end) * 2 if start >= end else (end - start) * 2 - 1)
        end = start + length
    return recipe
