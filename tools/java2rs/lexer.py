"""Java lexer used by java2rs.

Focus: exact source locations for diagnostics and complete Java 21 token coverage
(numbers, text blocks, operators, unicode escapes).  Comments are skipped.
"""
from __future__ import annotations

from dataclasses import dataclass

KEYWORDS = {
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char",
    "class", "const", "continue", "default", "do", "double", "else", "enum",
    "extends", "final", "finally", "float", "for", "goto", "if", "implements",
    "import", "instanceof", "int", "interface", "long", "native", "new",
    "package", "private", "protected", "public", "return", "short", "static",
    "strictfp", "super", "switch", "synchronized", "this", "throw", "throws",
    "transient", "try", "void", "volatile", "while", "true", "false", "null",
    "var", "yield", "record", "sealed", "permits", "non",
}

PRIMITIVES = {"boolean", "byte", "short", "int", "long", "char", "float", "double", "void"}

OPS = sorted(
    [
        ">>>=", ">>=", "<<=", ">>>", ">>", "<<", ">>>", "...", "->", "::",
        "++", "--", "&&", "||", "==", "!=", "<=", ">=", "+=", "-=", "*=",
        "/=", "%=", "&=", "|=", "^=", "?.", "..",
        "(", ")", "{", "}", "[", "]", ".", ",", ";", ":", "?", "@", "=",
        "<", ">", "!", "~", "+", "-", "*", "/", "%", "&", "|", "^",
    ],
    key=len,
    reverse=True,
)


@dataclass(slots=True)
class Token:
    kind: str  # ident/kw/number/string/char/textblock/op/eof
    value: str
    line: int
    col: int
    start: int
    end: int
    raw: str = ""

    def is_op(self, value: str) -> bool:
        return self.kind == "op" and self.value == value

    def is_kw(self, value: str) -> bool:
        return self.kind == "kw" and self.value == value


class LexError(Exception):
    def __init__(self, message: str, line: int, col: int):
        super().__init__(f"line {line}:{col}: {message}")
        self.line = line
        self.col = col


class Lexer:
    def __init__(self, source: str):
        self.src = source
        self.n = len(source)
        self.i = 0
        self.line = 1
        self.col = 1

    def _advance(self, count: int = 1) -> None:
        for _ in range(count):
            if self.i < self.n:
                if self.src[self.i] == "\n":
                    self.line += 1
                    self.col = 1
                else:
                    self.col += 1
                self.i += 1

    def _peek(self, off: int = 0) -> str:
        j = self.i + off
        return self.src[j] if j < self.n else ""

    def _skip_ws_comments(self) -> None:
        while self.i < self.n:
            c = self.src[self.i]
            if c in " \t\r\n\f":
                self._advance()
            elif c == "/" and self._peek(1) == "/":
                while self.i < self.n and self.src[self.i] != "\n":
                    self._advance()
            elif c == "/" and self._peek(1) == "*":
                start_line, start_col = self.line, self.col
                self._advance(2)
                while self.i < self.n and not (self.src[self.i] == "*" and self._peek(1) == "/"):
                    self._advance()
                if self.i >= self.n:
                    raise LexError("unterminated block comment", start_line, start_col)
                self._advance(2)
            else:
                break

    def tokenize(self) -> list[Token]:
        tokens: list[Token] = []
        while True:
            self._skip_ws_comments()
            if self.i >= self.n:
                tokens.append(Token("eof", "", self.line, self.col, self.i, self.i, ""))
                break
            start_i, line, col = self.i, self.line, self.col
            c = self.src[self.i]
            if c.isalpha() or c in "_$" or ord(c) > 127:
                self._advance()
                while self.i < self.n:
                    ch = self.src[self.i]
                    if ch.isalnum() or ch in "_$" or ord(ch) > 127:
                        self._advance()
                    else:
                        break
                raw = self.src[start_i:self.i]
                kind = "kw" if raw in KEYWORDS and raw not in {"non"} else "ident"
                if raw == "non" and self._peek() == "-" and self.src.startswith("sealed", self.i + 1):
                    self._advance(len("-sealed"))
                    raw = "non-sealed"
                tokens.append(Token(kind, raw, line, col, start_i, self.i, raw))
                continue
            if c.isdigit() or (c == "." and self._peek(1).isdigit()):
                self._read_number()
                raw = self.src[start_i:self.i]
                tokens.append(Token("number", raw, line, col, start_i, self.i, raw))
                continue
            if c == '"':
                if self.src.startswith('"""', self.i):
                    self._read_text_block()
                    raw = self.src[start_i:self.i]
                    tokens.append(Token("textblock", self._decode_text_block(raw[3:-3]), line, col, start_i, self.i, raw))
                else:
                    val = self._read_string()
                    tokens.append(Token("string", val, line, col, start_i, self.i, self.src[start_i:self.i]))
                continue
            if c == "'":
                val = self._read_char()
                tokens.append(Token("char", val, line, col, start_i, self.i, self.src[start_i:self.i]))
                continue
            # operators
            matched = None
            for op in OPS:
                if self.src.startswith(op, self.i):
                    # Avoid treating `...` in weird contexts; longest match handles it.
                    matched = op
                    break
            if matched is None:
                raise LexError(f"unexpected character {c!r}", line, col)
            self._advance(len(matched))
            tokens.append(Token("op", matched, line, col, start_i, self.i, matched))
        return tokens

    def _read_number(self) -> None:
        # hexadecimal floating / integer
        if self.src.startswith(("0x", "0X"), self.i):
            self._advance(2)
            while self.i < self.n and (self.src[self.i].isalnum() or self.src[self.i] in "._"):
                # stop at 'L' suffix handled naturally
                self._advance()
            self._suffix()
            return
        if self.src.startswith(("0b", "0B"), self.i):
            self._advance(2)
            while self.i < self.n and (self.src[self.i] in "01_"):
                self._advance()
            self._suffix()
            return
        while self.i < self.n and (self.src[self.i].isdigit() or self.src[self.i] == "_"):
            self._advance()
        if self._peek() == "." and self._peek(1).isdigit():
            self._advance()
            while self.i < self.n and (self.src[self.i].isdigit() or self.src[self.i] == "_"):
                self._advance()
        elif self._peek() == "." and self._peek(1) != ".":
            # Java allows `0.` / `1.f` with no fractional digits.
            self._advance()
        if self._peek() in "eE":
            self._advance()
            if self._peek() in "+-":
                self._advance()
            while self.i < self.n and (self.src[self.i].isdigit() or self.src[self.i] == "_"):
                self._advance()
        self._suffix()

    def _suffix(self) -> None:
        if self.i < self.n and self.src[self.i] in "lLfFdD":
            self._advance()

    def _read_escape(self) -> str:
        # assumes backslash consumed? called at backslash
        self._advance()  # backslash
        if self.i >= self.n:
            return ""
        c = self.src[self.i]
        self._advance()
        simple = {"n": "\n", "r": "\r", "t": "\t", "b": "\b", "f": "\f",
                  "\\": "\\", "'": "'", '"': '"', "s": " ", "0": "\0"}
        if c in simple:
            return simple[c]
        if c == "u":
            while self._peek() == "u":
                self._advance()
            hexs = self.src[self.i:self.i + 4]
            self._advance(min(4, len(hexs)))
            try:
                return chr(int(hexs, 16))
            except ValueError:
                return "\\u" + hexs
        if c in "01234567":
            octal = c
            for _ in range(2):
                if self._peek() in "01234567":
                    octal += self._peek()
                    self._advance()
                else:
                    break
            try:
                return chr(int(octal, 8))
            except ValueError:
                return octal
        return c

    def _read_string(self) -> str:
        start_line, start_col = self.line, self.col
        self._advance()  # opening quote
        out: list[str] = []
        while self.i < self.n:
            c = self.src[self.i]
            if c == '"':
                self._advance()
                return "".join(out)
            if c == "\n":
                raise LexError("unterminated string literal", start_line, start_col)
            if c == "\\":
                out.append(self._read_escape())
            else:
                out.append(c)
                self._advance()
        raise LexError("unterminated string literal", start_line, start_col)

    def _read_text_block(self) -> None:
        start_line, start_col = self.line, self.col
        self._advance(3)
        while self.i < self.n:
            if self.src.startswith('"""', self.i):
                # count preceding backslashes: escaped triple quote isn't terminator
                bs = 0
                j = self.i - 1
                while j >= 0 and self.src[j] == "\\":
                    bs += 1
                    j -= 1
                if bs % 2 == 0:
                    self._advance(3)
                    return
            self._advance()
        raise LexError("unterminated text block", start_line, start_col)

    def _read_char(self) -> str:
        start_line, start_col = self.line, self.col
        self._advance()  # opening '
        if self.i >= self.n:
            raise LexError("unterminated char literal", start_line, start_col)
        if self.src[self.i] == "\\":
            val = self._read_escape()
        else:
            val = self.src[self.i]
            self._advance()
        if self._peek() != "'":
            raise LexError("unterminated char literal", start_line, start_col)
        self._advance()
        return val

    @staticmethod
    def _decode_text_block(body: str) -> str:
        # Basic escape handling; line indentation stripping isn't essential for codegen.
        out = []
        i = 0
        n = len(body)
        while i < n:
            if body[i] == "\\" and i + 1 < n:
                e = body[i + 1]
                simple = {"n": "\n", "r": "\r", "t": "\t", "b": "\b", "f": "\f",
                          "\\": "\\", '"': '"', "'": "'", "s": " "}
                if e in simple:
                    out.append(simple[e])
                    i += 2
                    continue
                if e == "\n":
                    i += 2
                    continue
            out.append(body[i])
            i += 1
        text = "".join(out)
        lines = text.split("\n")
        if lines and not lines[0].strip():
            lines = lines[1:]
        elif lines:
            lines[0] = lines[0].strip()
        non_empty = [ln for ln in lines if ln.strip()]
        indent = 0
        if non_empty:
            import re
            indent = len(re.match(r"[ \t]*", non_empty[-1]).group(0))
        lines = [ln[indent:] if len(ln) >= indent and not ln.strip() == "" or (ln.strip() and len(ln) >= indent) else ln for ln in lines]
        return "\n".join(lines)


def tokenize(source: str) -> list[Token]:
    return Lexer(source).tokenize()