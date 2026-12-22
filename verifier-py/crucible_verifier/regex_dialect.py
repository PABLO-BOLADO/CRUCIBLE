"""The closed regular-expression dialect of docs/21 0.4 and its translator.

The rulepack's pattern text never reaches a regex engine as it is: the three
implementations parse it with their own parser for the dialect, which
**rejects anything outside the subset**, and generate the native form with a
translator. Here the native engine is Python's `re`.

| Dialect element | Native form |
| --- | --- |
| `\\d`, `\\w`, `\\s` | explicit ASCII class |
| `.` | `[^\\n]` |
| a literal | escaped |
| anchoring | `^(?:...)` + end-of-haystack, against the whole value |
| flags | none: always case-sensitive |

The one difference from the Rust translator is the end anchor: the `regex`
crate spells it `\\z` and Python spells it `\\Z`.
"""

from __future__ import annotations

import re

__all__ = ["Pattern", "DialectError", "Captures"]

DIGIT = "digit"
WORD = "word"
SPACE = "space"

_ASCII_CLASS = {
    DIGIT: "0-9",
    WORD: "A-Za-z0-9_",
    SPACE: "\\t\\n\\x0B\\x0C\\r ",
}


class DialectError(ValueError):
    """Why a pattern is not in the dialect."""

    def __init__(self, position: int, what: str):
        super().__init__("%s at byte %d" % (what, position))
        self.position = position
        self.what = what


class _Parser:
    def __init__(self, chars):
        self.chars = chars
        self.position = 0
        self.groups = 0

    def error(self, what):
        return DialectError(self.position, what)

    def peek(self):
        if self.position < len(self.chars):
            return self.chars[self.position]
        return None

    def next(self):
        ch = self.peek()
        if ch is not None:
            self.position += 1
        return ch

    def alternation(self):
        branches = [self.concat()]
        while self.peek() == "|":
            self.position += 1
            branches.append(self.concat())
        if len(branches) == 1:
            return branches[0]
        return ("alt", branches)

    def concat(self):
        items = []
        while True:
            ch = self.peek()
            if ch is None or ch == "|" or ch == ")":
                break
            items.append(self.repeat())
        if not items:
            raise self.error("an empty branch or group")
        if len(items) == 1:
            return items[0]
        return ("concat", items)

    def repeat(self):
        atom = self.atom()
        ch = self.peek()
        if ch == "?":
            self.position += 1
            low, high = 0, 1
        elif ch == "*":
            self.position += 1
            low, high = 0, None
        elif ch == "+":
            self.position += 1
            low, high = 1, None
        elif ch == "{":
            low, high = self.braced_quantifier()
        else:
            return atom
        # Lazy and possessive quantifiers are forbidden.
        if self.peek() in ("?", "+"):
            raise self.error("a lazy or possessive quantifier")
        return ("repeat", atom, low, high)

    def braced_quantifier(self):
        start = self.position
        self.position += 1  # '{'
        low = self.number()
        if low is None:
            raise DialectError(start, "a quantifier that is not {n} or {n,m}")
        ch = self.next()
        if ch == "}":
            return low, low
        if ch == ",":
            high = self.number()
            if high is None:
                raise DialectError(start, "a quantifier that is not {n} or {n,m}")
            if self.next() != "}":
                raise DialectError(start, "a quantifier that is not {n} or {n,m}")
            if high < low:
                raise DialectError(start, "a quantifier whose maximum is below its minimum")
            return low, high
        raise DialectError(start, "a quantifier that is not {n} or {n,m}")

    def number(self):
        start = self.position
        value = 0
        while True:
            ch = self.peek()
            if ch is None or not ("0" <= ch <= "9"):
                break
            value = value * 10 + (ord(ch) - 48)
            if value > 100_000:
                return None
            self.position += 1
        if self.position == start:
            return None
        return value

    def atom(self):
        position = self.position
        ch = self.next()
        if ch is None:
            raise self.error("the pattern ends where an atom was expected")
        if ch == "(":
            capturing = True
            if self.peek() == "?":
                if self.position + 1 < len(self.chars) and self.chars[self.position + 1] == ":":
                    self.position += 2
                    capturing = False
                else:
                    raise DialectError(
                        position, "lookaround, inline flags or a named group"
                    )
            else:
                self.groups += 1
            inner = self.alternation()
            if self.next() != ")":
                raise DialectError(position, "a group that is not closed")
            return ("group", capturing, inner)
        if ch == "[":
            return self.klass(position)
        if ch == ".":
            return ("any",)
        if ch == "^":
            if position != 0:
                raise DialectError(
                    position, "an anchor that is not at the start of the whole value"
                )
            # Anchoring is implicit; the edge anchor is dropped.
            return self.concat()
        if ch == "$":
            if position != len(self.chars) - 1:
                raise DialectError(
                    position, "an anchor that is not at the end of the whole value"
                )
            # The trailing anchor is consumed and nothing follows it.
            return ("concat", [])
        if ch == "\\":
            item = self.escape(position)
            if item[0] == "char":
                return ("literal", item[1])
            return ("class", False, [("ascii", item[1])])
        if ch in ("*", "+", "?", "{"):
            raise DialectError(position, "a quantifier without an atom")
        if ch in (")", "|"):
            raise self.error("an unbalanced parenthesis or alternation")
        return ("literal", ch)

    def escape(self, position):
        forbidden = DialectError(position, "an escape that is not in the dialect")
        ch = self.next()
        if ch is None:
            raise self.error("a backslash at the end of the pattern")
        if ch == "d":
            return ("class", DIGIT)
        if ch == "w":
            return ("class", WORD)
        if ch == "s":
            return ("class", SPACE)
        if ch == "n":
            return ("char", "\n")
        if ch == "r":
            return ("char", "\r")
        if ch == "t":
            return ("char", "\t")
        if ch == "f":
            return ("char", "\u000c")
        if ch == "v":
            return ("char", "\u000b")
        if ch == "x":
            if self.next() != "{":
                raise forbidden
            value = 0
            digits = 0
            while True:
                c = self.next()
                if c == "}":
                    break
                if c is not None and c in "0123456789abcdefABCDEF" and digits < 6:
                    value = value * 16 + int(c, 16)
                    digits += 1
                else:
                    raise forbidden
            if digits == 0:
                raise forbidden
            return ("char", _from_u32(value, forbidden))
        if ch == "u":
            value = 0
            for _ in range(4):
                c = self.next()
                if c is None or c not in "0123456789abcdefABCDEF":
                    raise forbidden
                value = value * 16 + int(c, 16)
            return ("char", _from_u32(value, forbidden))
        if "0" <= ch <= "9":
            raise DialectError(position, "a backreference")
        if ch.isascii() and ch.isalpha():
            raise forbidden
        return ("char", ch)

    def klass(self, position):
        negated = False
        if self.peek() == "^":
            self.position += 1
            negated = True
        items = []
        while True:
            ch = self.peek()
            if ch is None:
                raise DialectError(position, "a class that is not closed")
            if ch == "]" and items:
                self.position += 1
                break
            item = self.class_item()
            following = self.chars[self.position + 1] if self.position + 1 < len(self.chars) else None
            if self.peek() == "-" and following is not None and following != "]":
                self.position += 1
                end = self.class_item()
                if item[0] != "char" or end[0] != "char":
                    raise DialectError(
                        position, "a class range that is not two literal code points"
                    )
                if item[1] > end[1]:
                    raise DialectError(
                        position, "a class range whose start is above its end"
                    )
                items.append(("range", item[1], end[1]))
            else:
                items.append(item)
        if not items:
            raise DialectError(position, "an empty class")
        return ("class", negated, items)

    def class_item(self):
        position = self.position
        ch = self.next()
        if ch is None:
            raise self.error("a class that is not closed")
        if ch == "\\":
            escaped = self.escape(position)
            if escaped[0] == "char":
                return ("char", escaped[1])
            return ("ascii", escaped[1])
        return ("char", ch)


def _from_u32(value, error):
    if value > 0x10FFFF or 0xD800 <= value <= 0xDFFF:
        raise error
    return chr(value)


def _escape_literal(ch: str) -> str:
    if ch == "\n":
        return "\\n"
    if ch == "\r":
        return "\\r"
    if ch == "\t":
        return "\\t"
    if ch == "\u000b":
        return "\\x0B"
    if ch == "\u000c":
        return "\\x0C"
    if ord(ch) < 0x20:
        return "\\x%02X" % ord(ch)
    if ch in "\\.+*?()|[]{}^$#&-~":
        return "\\" + ch
    return ch


def _escape_class_char(ch: str) -> str:
    if ch in "]^-\\":
        return "\\" + ch
    if ch == "\n":
        return "\\n"
    if ch == "\r":
        return "\\r"
    if ch == "\t":
        return "\\t"
    if ord(ch) < 0x20:
        return "\\x%02X" % ord(ch)
    return ch


def translate(node) -> str:
    kind = node[0]
    if kind == "literal":
        return _escape_literal(node[1])
    if kind == "any":
        return "[^\\n]"
    if kind == "class":
        out = "[" + ("^" if node[1] else "")
        for item in node[2]:
            if item[0] == "char":
                out += _escape_class_char(item[1])
            elif item[0] == "range":
                out += _escape_class_char(item[1]) + "-" + _escape_class_char(item[2])
            else:
                out += _ASCII_CLASS[item[1]]
        return out + "]"
    if kind == "group":
        return "(%s)" % translate(node[2]) if node[1] else "(?:%s)" % translate(node[2])
    if kind == "concat":
        return "".join(translate(item) for item in node[1])
    if kind == "alt":
        return "|".join(translate(branch) for branch in node[1])
    if kind == "repeat":
        inner_node, low, high = node[1], node[2], node[3]
        if inner_node[0] in ("literal", "any", "class") or (
            inner_node[0] == "group" and inner_node[1]
        ):
            inner = translate(inner_node)
        else:
            inner = "(?:%s)" % translate(inner_node)
        if low == 0 and high == 1:
            return inner + "?"
        if low == 0 and high is None:
            return inner + "*"
        if low == 1 and high is None:
            return inner + "+"
        if high is not None and low == high:
            return "%s{%d}" % (inner, low)
        if high is not None:
            return "%s{%d,%d}" % (inner, low, high)
        return "%s{%d,}" % (inner, low)
    raise ValueError("unknown node %r" % (kind,))


class Captures(list):
    """The captures of a match: `None` for a group that did not participate."""


class Pattern:
    """A pattern of the dialect, parsed and translated."""

    __slots__ = ("source", "native", "groups", "whole_value", "_regex")

    def __init__(self, source: str, whole_value: bool):
        node, groups = _parse(source)
        body = translate(node)
        # The end of the haystack: the whole value must match, and a final
        # newline does not make the match succeed (docs/21 0.4.1).
        self.native = "^(?:%s)\\Z" % body if whole_value else body
        self.source = source
        self.groups = groups
        self.whole_value = whole_value
        try:
            self._regex = re.compile(self.native)
        except re.error as err:
            raise DialectError(0, "the translated pattern is not accepted by the native engine") from err

    @classmethod
    def compile(cls, source: str) -> "Pattern":
        """A pattern matched against the **whole** value."""
        return cls(source, True)

    @classmethod
    def compile_detect(cls, source: str) -> "Pattern":
        """A rulepack `detect` pattern: whole value when anchored at both
        edges, containment otherwise."""
        anchored = source.startswith("^") and source.endswith("$")
        return cls(source, anchored)

    def full_match(self, text: str):
        match = self._regex.match(text)
        if match is None:
            return None
        if match.start() != 0 or match.end() != len(text):
            return None
        out = Captures()
        for index in range(1, self.groups + 1):
            out.append(match.group(index))
        return out

    def is_match(self, text: str) -> bool:
        if self.whole_value:
            return self.full_match(text) is not None
        return self._regex.search(text) is not None

    def find(self, text: str):
        match = self._regex.search(text)
        if match is None:
            return None
        return match.start(), match.end()


def _parse(source: str):
    parser = _Parser(list(source))
    node = parser.alternation()
    if parser.position < len(parser.chars):
        raise parser.error("a token that cannot follow the pattern")
    return node, parser.groups
