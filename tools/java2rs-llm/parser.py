"""Recursive-descent Java parser for java2rs.

It is not a full javac replacement, but it parses the Java 21 constructs that
appear in Fabric mods (annotations, generics, lambdas, switch expressions,
records, enums, try-with-resources, anonymous classes, text blocks, ...).  On
failure it raises ParseError with a line number; the CLI records the failure and
still emits a MANUAL stub for the file.
"""
from __future__ import annotations

from typing import Any, Optional

from jast import (
    Annotation, ArrayAccess, ArrayInit, AssertStmt, AssignExpr, BinaryExpr, BlockStmt,
    BreakStmt, CallExpr, CastExpr, ClassLiteralExpr, CompilationUnit, ContinueStmt,
    DoWhileStmt, EmptyStmt, EnumConstant, ExprStmt, FieldAccess, FieldDecl, ForEachStmt,
    ForStmt, IfStmt, InitBlock, InstanceOfExpr, LabeledStmt, LambdaExpr, Literal,
    LocalTypeStmt, LocalVarDecl, MethodDecl, MethodRefExpr, NewArrayExpr, NewExpr, Name,
    Param, ParenExpr, ReturnStmt, Stmt, SuperExpr, SwitchCase, SwitchExpr, SwitchStmt,
    SynchronizedStmt, TernaryExpr, ThisExpr, ThrowStmt, TryStmt, TypeDecl, TypeRef,
    UnaryExpr, VarDeclarator, WhileStmt, YieldStmt,
)
from lexer import Token, tokenize, PRIMITIVES

MODIFIER_KEYWORDS = {
    "public", "protected", "private", "abstract", "static", "final", "transient",
    "volatile", "synchronized", "native", "strictfp", "default", "sealed", "non-sealed",
}

class ParseError(Exception):
    def __init__(self, message: str, token: Token):
        super().__init__(f"line {token.line}:{token.col}: {message} (near {token.value!r})")
        self.line = token.line
        self.col = token.col
        self.token = token


class Parser:
    def __init__(self, tokens: list[Token], source: str = "", filename: str = ""):
        self.toks = tokens
        self.i = 0
        self.source = source
        self.filename = filename
        self.anon_counter = 0

    # ------------------------------------------------------------------ token helpers
    def peek(self, k: int = 0) -> Token:
        j = self.i + k
        if j >= len(self.toks):
            return self.toks[-1]
        return self.toks[j]

    def at(self, value: str) -> bool:
        t = self.peek()
        return t.value == value and t.kind in ("op", "kw", "ident")

    def at_kw(self, value: str) -> bool:
        t = self.peek()
        return t.kind == "kw" and t.value == value

    def at_kind(self, kind: str, value: Optional[str] = None) -> bool:
        t = self.peek()
        return t.kind == kind and (value is None or t.value == value)

    def accept(self, value: str) -> Optional[Token]:
        if self.at(value):
            t = self.peek()
            self.i += 1
            return t
        return None

    def accept_kw(self, value: str) -> Optional[Token]:
        t = self.peek()
        if t.kind == "kw" and t.value == value:
            self.i += 1
            return t
        return None

    def expect(self, value: str) -> Token:
        if not self.at(value):
            raise ParseError(f"expected {value!r}", self.peek())
        t = self.peek()
        self.i += 1
        return t

    def expect_kw(self, value: str) -> Token:
        t = self.peek()
        if not (t.kind == "kw" and t.value == value):
            raise ParseError(f"expected keyword {value!r}", t)
        self.i += 1
        return t

    def expect_ident(self) -> str:
        t = self.peek()
        if t.kind not in ("ident", "kw"):
            raise ParseError("expected identifier", t)
        # contextual keywords can be identifiers in Java
        self.i += 1
        return t.value

    def eof(self) -> bool:
        return self.peek().kind == "eof"

    def _consume_gt(self) -> None:
        t = self.peek()
        if t.kind != "op" or not t.value.startswith(">"):
            raise ParseError("expected '>'", t)
        if t.value == ">":
            self.i += 1
            return
        # Split >>, >>>, >= etc.  Generic nesting only produces > sequences.
        consumed = ">"
        rest = t.value[1:]
        if rest.startswith("=") or rest in ("", ">"):
            # keep remaining as a new token in place
            newtok = Token("op", rest, t.line, t.col + 1, t.start + 1, t.end, rest)
            self.toks[self.i] = newtok
            return
        newtok = Token("op", rest, t.line, t.col + 1, t.start + 1, t.end, rest)
        self.toks[self.i] = newtok

    def _at_gt(self) -> bool:
        t = self.peek()
        return t.kind == "op" and t.value.startswith(">")

    # ------------------------------------------------------------------ compilation unit
    def parse_compilation_unit(self, filename: str = "") -> CompilationUnit:
        line = self.peek().line
        cu = CompilationUnit(line=line, file=filename or self.filename)
        # package annotations/modifiers before package
        save = self.i
        anns, mods = self.parse_modifiers()
        if self.accept_kw("package"):
            cu.package = self.parse_qualified_name()
            self.expect(";")
        else:
            self.i = save
        while self.accept(";"):
            pass
        while self.at_kw("import"):
            if not self.accept_kw("import"):
                break
            static = bool(self.accept_kw("static"))
            name = self.parse_qualified_name(allow_star=True)
            wildcard = name.endswith(".*")
            if wildcard:
                name = name[:-2]
            self.expect(";")
            cu.imports.append((name, static, wildcard))
            while self.accept(";"):
                pass
        while not self.eof():
            if self.accept(";"):
                continue
            mods, anns = self.parse_modifiers()
            if self.eof():
                break
            td = self.parse_type_decl(mods, anns)
            if td:
                cu.types.append(td)
        return cu

    def parse_qualified_name(self, allow_star: bool = False) -> str:
        parts = [self.expect_ident()]
        while self.accept("."):
            if allow_star and self.at("*"):
                parts.append("*")
                self.i += 1
                break
            parts.append(self.expect_ident())
        return ".".join(parts)

    # ------------------------------------------------------------------ modifiers / annotations
    def parse_modifiers(self) -> tuple[list[str], list[Annotation]]:
        mods: list[str] = []
        anns: list[Annotation] = []
        while True:
            t = self.peek()
            if t.kind == "kw" and t.value in MODIFIER_KEYWORDS:
                mods.append(t.value)
                self.i += 1
            elif t.kind == "ident" and t.value == "non-sealed":
                mods.append("non-sealed")
                self.i += 1
            elif t.kind == "op" and t.value == "@":
                # @interface is a declaration keyword, not an annotation
                if self.peek(1).kind == "kw" and self.peek(1).value == "interface":
                    break
                anns.append(self.parse_annotation())
            else:
                break
        return mods, anns

    def parse_annotation(self) -> Annotation:
        start = self.expect("@")
        name = self.parse_qualified_name()
        args: list[tuple[Optional[str], Any]] = []
        raw_start = start.start
        raw_end = self.toks[self.i - 1].end
        if self.accept("("):
            if not self.at(")"):
                if self._looks_like_named_annotation_arg():
                    while True:
                        key = self.expect_ident()
                        self.expect("=")
                        val = self.parse_annotation_value()
                        args.append((key, val))
                        if not self.accept(","):
                            break
                        if self.at(")"):
                            break
                else:
                    val = self.parse_annotation_value()
                    args.append((None, val))
            self.expect(")")
            raw_end = self.toks[self.i - 1].end
        return Annotation(line=start.line, name=name, args=args,
                          raw=self.source[raw_start:raw_end] if self.source else "")

    def _looks_like_named_annotation_arg(self) -> bool:
        # ident '=' at current level (not == or method call)
        return self.peek(0).kind == "ident" and self.peek(1).kind == "op" and self.peek(1).value == "="

    def parse_annotation_value(self) -> Any:
        if self.at("@"):
            return self.parse_annotation()
        if self.at("{"):
            line = self.expect("{").line
            vals = []
            while not self.at("}"):
                vals.append(self.parse_annotation_value())
                if not self.accept(","):
                    break
            self.expect("}")
            return ArrayInit(line=line, values=vals)
        return self.parse_expr()

    # ------------------------------------------------------------------ types
    def parse_type(self, allow_annotations: bool = True, allow_var: bool = False) -> TypeRef:
        line = self.peek().line
        if allow_annotations:
            while self.at("@"):
                self.parse_annotation()
        if self.at("?"):
            self.i += 1
            wildcard = "?"
            if self.accept_kw("extends") or self.accept_kw("super"):
                kw = self.toks[self.i - 1].value
                bound = self.parse_type()
                wildcard = f"? {kw} {bound.text()}"
            return TypeRef(line=line, base="?", wildcard=wildcard)
        t = self.peek()
        primitive = False
        if t.kind == "kw" and t.value in PRIMITIVES:
            base = t.value
            self.i += 1
            primitive = True
        elif t.kind == "ident" and t.value == "var" and allow_var:
            base = "var"
            self.i += 1
        else:
            if t.kind not in ("ident", "kw"):
                raise ParseError("expected type", t)
            base = t.value
            self.i += 1
            while self.at("."):
                # stop if this is actually a method chain? in type context consume
                self.i += 1
                if self.at("@"):
                    while self.at("@"):
                        self.parse_annotation()
                base += "." + self.expect_ident()
        args: list[Optional[TypeRef]] = []
        if self.at("<"):
            self.i += 1
            if not self.at(">"):
                while True:
                    args.append(self.parse_type())
                    if not self.accept(","):
                        break
            if not self._at_gt():
                raise ParseError("expected '>' closing generic arguments", self.peek())
            self._consume_gt()
        # Parameterized outer type followed by a nested member type:
        #   FabricTagProvider<Block>.FabricTagBuilder
        #   MultiElementListEntry<T>.CategoryLabelWidget
        while self.at("."):
            self.i += 1
            if self.at("@"):
                while self.at("@"):
                    self.parse_annotation()
            base += "." + self.expect_ident()
            if self.at("<"):
                self.i += 1
                args = []
                if not self.at(">"):
                    while True:
                        args.append(self.parse_type())
                        if not self.accept(","):
                            break
                if not self._at_gt():
                    raise ParseError("expected '>' closing generic arguments", self.peek())
                self._consume_gt()
        dims = 0
        while True:
            save = self.i
            if allow_annotations:
                while self.at("@"):
                    self.parse_annotation()
            if self.at("[") and self.peek(1).value == "]":
                self.i += 2
                dims += 1
            else:
                self.i = save
                break
        return TypeRef(line=line, base=base, args=[a for a in args if a is not None],
                       dims=dims, primitive=primitive)

    def parse_type_params(self) -> list[str]:
        if not self.at("<"):
            return []
        self.i += 1
        out = []
        while not self._at_gt():
            while self.at("@"):
                self.parse_annotation()
            name = self.expect_ident()
            out.append(name)
            if self.accept_kw("extends"):
                self.parse_type()
                while self.accept("&"):
                    self.parse_type()
            if not self.accept(","):
                break
        if not self._at_gt():
            raise ParseError("expected '>' in type parameters", self.peek())
        self._consume_gt()
        return out

    def parse_params(self) -> tuple[list[Param], bool]:
        self.expect("(")
        params: list[Param] = []
        varargs_any = False
        if not self.at(")"):
            while True:
                line = self.peek().line
                mods, anns = self.parse_modifiers()
                # receiver parameter `Outer.this` or `this`
                if self.at("this") or (self.peek().kind == "ident" and self.peek(1).value == "." and self._contains_this_receiver()):
                    self._skip_receiver_param()
                    if self.accept(","):
                        continue
                    break
                typ = self.parse_type()
                varargs = False
                if self.accept("..."):
                    varargs = True
                    varargs_any = True
                name = self.expect_ident()
                dims = 0
                while self.at("[") and self.peek(1).value == "]":
                    self.i += 2
                    dims += 1
                if dims:
                    typ = TypeRef(line=typ.line, base=typ.base, args=typ.args, dims=typ.dims + dims, primitive=typ.primitive)
                params.append(Param(line=line, name=name, type=typ, annotations=anns,
                                    modifiers=mods, varargs=varargs, final="final" in mods))
                if not self.accept(","):
                    break
        self.expect(")")
        return params, varargs_any

    def _contains_this_receiver(self) -> bool:
        # Very small lookahead for `Outer.this`
        k = 0
        while self.peek(k).kind == "ident":
            if self.peek(k + 1).value == ".":
                if self.peek(k + 2).value == "this":
                    return True
                k += 2
            else:
                break
        return False

    def _skip_receiver_param(self) -> None:
        while not self.at(",") and not self.at(")"):
            self.i += 1

    # ------------------------------------------------------------------ declarations
    def parse_type_decl(self, mods: list[str], anns: list[Annotation]) -> Optional[TypeDecl]:
        start = self.peek()
        kind = ""
        if self.accept_kw("class"):
            kind = "class"
        elif self.accept_kw("interface"):
            kind = "interface"
        elif self.accept_kw("enum"):
            kind = "enum"
        elif self.accept_kw("record"):
            kind = "record"
        elif self.at("@") and self.peek(1).value == "interface":
            self.i += 2
            kind = "annotation"
        else:
            raise ParseError("expected type declaration", start)
        name = self.expect_ident()
        type_params = self.parse_type_params()
        record_params: list[Param] = []
        if kind == "record":
            record_params, _ = self.parse_params()
        extends: list[TypeRef] = []
        implements: list[TypeRef] = []
        permits: list[TypeRef] = []
        if self.accept_kw("extends"):
            extends.append(self.parse_type())
            while self.accept(","):
                extends.append(self.parse_type())
        if self.accept_kw("implements"):
            implements.append(self.parse_type())
            while self.accept(","):
                implements.append(self.parse_type())
        if self.accept_kw("permits"):
            permits.append(self.parse_type())
            while self.accept(","):
                permits.append(self.parse_type())
        td = TypeDecl(line=start.line, kind=kind, name=name, modifiers=mods,
                      annotations=anns, type_params=type_params, extends=extends,
                      implements=implements, permits=permits, record_params=record_params,
                      file=self.filename)
        self.expect("{")
        if kind == "enum":
            self._parse_enum_constants(td)
        while not self.at("}"):
            if self.eof():
                raise ParseError("unexpected EOF in type body", self.peek())
            if self.accept(";"):
                continue
            member = self.parse_member(td)
            if member is not None:
                td.members.append(member)
        self.expect("}")
        if kind == "record":
            # Synthesize canonical fields for record components (codegen uses them).
            for p in record_params:
                td.members.insert(0, FieldDecl(line=p.line, modifiers=["private", "final"],
                                               type=p.type,
                                               declarators=[VarDeclarator(line=p.line, name=p.name)]))
        return td

    def _parse_enum_constants(self, td: TypeDecl) -> None:
        while not self.at("}") and not self.at(";"):
            line = self.peek().line
            anns: list[Annotation] = []
            while self.at("@"):
                anns.append(self.parse_annotation())
            name = self.expect_ident()
            args: list[Any] = []
            if self.at("("):
                args = self.parse_arguments()
            body = None
            if self.at("{"):
                body_decl = TypeDecl(line=line, kind="class", name=f"{td.name}${name}",
                                     extends=[], file=td.file)
                self.expect("{")
                while not self.at("}"):
                    if self.accept(";"):
                        continue
                    m = self.parse_member(body_decl)
                    if m is not None:
                        body_decl.members.append(m)
                self.expect("}")
                body = body_decl
            td.enum_constants.append(EnumConstant(line=line, name=name, annotations=anns, args=args, body=body))
            if not self.accept(","):
                break
        self.accept(";")

    def parse_member(self, owner: TypeDecl) -> Any:
        line = self.peek().line
        mods, anns = self.parse_modifiers()
        if self.at("{"):
            body = self.parse_block()
            return InitBlock(line=line, static="static" in mods, body=body)
        # nested type
        if self._starts_type_decl():
            return self.parse_type_decl(mods, anns)
        if self.eof() or self.at("}"):
            return None
        type_params = self.parse_type_params() if self.at("<") else []
        # constructor: name == owner.name followed by '(' or compact record ctor name followed '{'
        if self.peek().kind in ("ident", "kw") and self.peek().value == owner.name:
            nxt = self.peek(1)
            if nxt.value == "(":
                self.i += 1
                params, varargs = self.parse_params()
                throws = self.parse_throws()
                body = self.parse_block()
                return MethodDecl(line=line, name=owner.name, modifiers=mods, annotations=anns,
                                  type_params=type_params, return_type=None, params=params,
                                  throws=throws, body=body, is_constructor=True, varargs=varargs)
            if nxt.value == "{" and owner.kind == "record":
                self.i += 1
                self.accept("{")
                # We consumed the opening brace already; parse until matching }
                stmts: list[Stmt] = []
                while not self.at("}") and not self.eof():
                    stmts.append(self.parse_statement())
                self.expect("}")
                body = BlockStmt(line=line, stmts=stmts)
                return MethodDecl(line=line, name=owner.name, modifiers=mods, annotations=anns,
                                  type_params=type_params, return_type=None,
                                  params=list(owner.record_params), throws=[], body=body,
                                  is_constructor=True, compact_constructor=True)
        # method or field: parse type
        typ = self.parse_type()
        # constructor with generic type prefix? unlikely; or method
        name = self.expect_ident()
        if self.at("("):
            params, varargs = self.parse_params()
            # legacy array dims after params
            if self.at("["):
                while self.at("[") and self.peek(1).value == "]":
                    self.i += 2
                    typ = TypeRef(line=typ.line, base=typ.base, args=typ.args, dims=typ.dims + 1, primitive=typ.primitive)
            throws = self.parse_throws()
            default_value = None
            if self.accept_kw("default"):
                default_value = self.parse_annotation_value()
            body = None
            if self.at("{"):
                body = self.parse_block()
            else:
                self.expect(";")
            return MethodDecl(line=line, name=name, modifiers=mods, annotations=anns,
                              type_params=type_params, return_type=typ, params=params,
                              throws=throws, body=body, default_value=default_value,
                              is_constructor=False, varargs=varargs)
        # field declarators
        decl_line = line
        declarators: list[VarDeclarator] = []
        while True:
            dims = 0
            while self.at("[") and self.peek(1).value == "]":
                self.i += 2
                dims += 1
            init = None
            if self.accept("="):
                init = self.parse_variable_initializer()
            declarators.append(VarDeclarator(line=decl_line, name=name, dims=dims, init=init))
            if not self.accept(","):
                break
            name = self.expect_ident()
        self.expect(";")
        return FieldDecl(line=line, modifiers=mods, annotations=anns, type=typ,
                         declarators=declarators)

    def _starts_type_decl(self) -> bool:
        t = self.peek()
        if t.kind == "kw" and t.value == "record":
            return self.peek(1).kind == "ident"
        if t.kind == "kw" and t.value in ("class", "interface", "enum"):
            return True
        if t.kind == "op" and t.value == "@" and self.peek(1).value == "interface":
            return True
        return False

    def parse_throws(self) -> list[TypeRef]:
        out: list[TypeRef] = []
        if self.accept_kw("throws"):
            out.append(self.parse_type())
            while self.accept(","):
                out.append(self.parse_type())
        return out

    def parse_variable_initializer(self) -> Any:
        if self.at("{"):
            return self.parse_array_initializer()
        return self.parse_expr()

    def parse_array_initializer(self) -> ArrayInit:
        line = self.expect("{").line
        vals = []
        while not self.at("}"):
            if self.at("{"):
                vals.append(self.parse_array_initializer())
            else:
                vals.append(self.parse_expr())
            if not self.accept(","):
                break
        self.expect("}")
        return ArrayInit(line=line, values=vals)

    # ------------------------------------------------------------------ statements
    def parse_block(self) -> BlockStmt:
        line = self.expect("{").line
        stmts = []
        while not self.at("}"):
            if self.eof():
                raise ParseError("unexpected EOF in block", self.peek())
            stmts.append(self.parse_statement())
        self.expect("}")
        return BlockStmt(line=line, stmts=stmts)

    def parse_statement(self) -> Stmt:
        t = self.peek()
        line = t.line
        if self.at("{"):
            return self.parse_block()
        if self.accept(";"):
            return EmptyStmt(line=line)
        if t.kind == "kw":
            if t.value == "if":
                return self.parse_if()
            if t.value == "while":
                return self.parse_while()
            if t.value == "do":
                return self.parse_do_while()
            if t.value == "for":
                return self.parse_for()
            if t.value == "switch":
                return self.parse_switch_stmt()
            if t.value == "try":
                return self.parse_try()
            if t.value == "synchronized" and self.peek(1).value == "(":
                self.i += 1
                self.expect("(")
                expr = self.parse_expr()
                self.expect(")")
                body = self.parse_block()
                return SynchronizedStmt(line=line, expr=expr, body=body)
            if t.value == "return":
                self.i += 1
                val = None
                if not self.at(";"):
                    val = self.parse_expr()
                self.expect(";")
                return ReturnStmt(line=line, value=val)
            if t.value == "throw":
                self.i += 1
                val = self.parse_expr()
                self.expect(";")
                return ThrowStmt(line=line, value=val)
            if t.value == "break":
                self.i += 1
                label = None
                if self.peek().kind == "ident":
                    label = self.expect_ident()
                self.expect(";")
                return BreakStmt(line=line, label=label)
            if t.value == "continue":
                self.i += 1
                label = None
                if self.peek().kind == "ident":
                    label = self.expect_ident()
                self.expect(";")
                return ContinueStmt(line=line, label=label)
            if t.value == "yield":
                # yield is contextual in Java; treat as yield statement if followed by expr/; at stmt level
                self.i += 1
                val = None
                if not self.at(";"):
                    val = self.parse_expr()
                self.expect(";")
                return YieldStmt(line=line, value=val)
            if t.value == "assert":
                self.i += 1
                cond = self.parse_expr()
                msg = None
                if self.accept(":"):
                    msg = self.parse_expr()
                self.expect(";")
                return AssertStmt(line=line, cond=cond, message=msg)
        if t.kind == "kw" and t.value == "class" or (t.value == "record" and self.peek(1).kind == "ident"):
            # local type declaration
            mods, anns = [], []
            td = self.parse_type_decl(mods, anns)
            return LocalTypeStmt(line=line, decl=td)
        # labeled statement
        if t.kind == "ident" and self.peek(1).kind == "op" and self.peek(1).value == ":":
            label = self.expect_ident()
            self.expect(":")
            return LabeledStmt(line=line, label=label, body=self.parse_statement())
        # local class with modifiers
        if self._looks_like_local_type_decl():
            mods, anns = self.parse_modifiers()
            td = self.parse_type_decl(mods, anns)
            return LocalTypeStmt(line=line, decl=td)
        # try local variable declaration with backtracking
        var = self._try_parse_local_var()
        if var is not None:
            return var
        expr = self.parse_expr()
        self.expect(";")
        return ExprStmt(line=line, expr=expr)

    def _looks_like_local_type_decl(self) -> bool:
        save = self.i
        try:
            self.parse_modifiers()
            ok = self._starts_type_decl()
            return ok
        except ParseError:
            return False
        finally:
            self.i = save

    def _try_parse_local_var(self) -> Optional[LocalVarDecl]:
        save = self.i
        try:
            mods, anns = self.parse_modifiers()
            # type cannot start with keywords like return/if etc handled earlier
            typ = self.parse_type(allow_var=True)
            if self.peek().kind not in ("ident", "kw"):
                self.i = save
                return None
            name = self.expect_ident()
            nxt = self.peek()
            if nxt.kind == "op" and nxt.value in ("=", ",", ";", "["):
                decls = []
                while True:
                    dims = 0
                    while self.at("[") and self.peek(1).value == "]":
                        self.i += 2
                        dims += 1
                    init = None
                    if self.accept("="):
                        init = self.parse_variable_initializer()
                    decls.append(VarDeclarator(line=self.toks[self.i - 1].line, name=name, dims=dims, init=init))
                    if not self.accept(","):
                        break
                    name = self.expect_ident()
                self.expect(";")
                return LocalVarDecl(line=typ.line, modifiers=mods, annotations=anns, type=typ, declarators=decls)
        except ParseError:
            pass
        self.i = save
        return None

    def parse_if(self) -> IfStmt:
        line = self.expect_kw("if").line
        self.expect("(")
        cond = self.parse_expr()
        self.expect(")")
        then_branch = self.parse_statement()
        else_branch = None
        if self.accept_kw("else"):
            else_branch = self.parse_statement()
        return IfStmt(line=line, cond=cond, then_branch=then_branch, else_branch=else_branch)

    def parse_while(self) -> WhileStmt:
        line = self.expect_kw("while").line
        self.expect("(")
        cond = self.parse_expr()
        self.expect(")")
        body = self.parse_statement()
        return WhileStmt(line=line, cond=cond, body=body)

    def parse_do_while(self) -> DoWhileStmt:
        line = self.expect_kw("do").line
        body = self.parse_statement()
        self.expect_kw("while")
        self.expect("(")
        cond = self.parse_expr()
        self.expect(")")
        self.expect(";")
        return DoWhileStmt(line=line, body=body, cond=cond)

    def parse_for(self) -> Stmt:
        line = self.expect_kw("for").line
        self.expect("(")
        # enhanced for: modifiers type name : expr  (parse only the header in
        # the speculative block so a parse error inside the body does not make
        # the parser fall back to a classic for statement)
        save = self.i
        foreach = None
        try:
            mods, anns = self.parse_modifiers()
            typ = self.parse_type(allow_var=True)
            if self.peek().kind in ("ident", "kw"):
                name = self.expect_ident()
                if self.accept(":"):
                    iterable = self.parse_expr()
                    self.expect(")")
                    foreach = (line, mods, anns, typ, name, iterable)
        except ParseError:
            foreach = None
        if foreach is not None:
            l, mods, anns, typ, name, iterable = foreach
            body = self.parse_statement()
            return ForEachStmt(line=l, modifiers=mods, annotations=anns, type=typ,
                               name=name, iterable=iterable, body=body)
        self.i = save
        init_stmts: list[Stmt] = []
        init_exprs: list[Any] = []
        if not self.at(";"):
            var = self._try_parse_for_var_init()
            if var is not None:
                init_stmts.append(var)
            else:
                init_exprs.append(self.parse_expr())
                while self.accept(","):
                    init_exprs.append(self.parse_expr())
        self.expect(";")
        cond = None
        if not self.at(";"):
            cond = self.parse_expr()
        self.expect(";")
        updates: list[Any] = []
        if not self.at(")"):
            updates.append(self.parse_expr())
            while self.accept(","):
                updates.append(self.parse_expr())
        self.expect(")")
        body = self.parse_statement()
        init_node = init_stmts[0] if init_stmts else (init_exprs[0] if len(init_exprs) == 1 else init_exprs)
        return ForStmt(line=line, init=init_node, cond=cond, update=updates, body=body)

    def _try_parse_for_var_init(self) -> Optional[LocalVarDecl]:
        # Like local var but consumes semicolons externally; parse decls without final ';'
        save = self.i
        try:
            mods, anns = self.parse_modifiers()
            typ = self.parse_type(allow_var=True)
            if self.peek().kind not in ("ident", "kw"):
                self.i = save
                return None
            name = self.expect_ident()
            if not (self.peek().kind == "op" and self.peek().value in ("=", ",", "[")):
                self.i = save
                return None
            decls = []
            while True:
                dims = 0
                while self.at("[") and self.peek(1).value == "]":
                    self.i += 2
                    dims += 1
                init = None
                if self.accept("="):
                    init = self.parse_variable_initializer()
                decls.append(VarDeclarator(line=typ.line, name=name, dims=dims, init=init))
                if not self.accept(","):
                    break
                name = self.expect_ident()
            return LocalVarDecl(line=typ.line, modifiers=mods, annotations=anns, type=typ, declarators=decls)
        except ParseError:
            self.i = save
            return None

    def parse_switch_stmt(self) -> SwitchStmt:
        line = self.expect_kw("switch").line
        self.expect("(")
        expr = self.parse_expr()
        self.expect(")")
        cases = self.parse_switch_body()
        return SwitchStmt(line=line, expr=expr, cases=cases)

    def parse_switch_body(self) -> list[SwitchCase]:
        self.expect("{")
        cases: list[SwitchCase] = []
        while not self.at("}"):
            if self.eof():
                raise ParseError("unexpected EOF in switch", self.peek())
            case_line = self.peek().line
            labels: list[Any] = []
            default_label = False
            if self.accept_kw("case"):
                while True:
                    labels.append(self._parse_switch_label())
                    if not self.accept(","):
                        break
            elif self.accept_kw("default"):
                default_label = True
            else:
                raise ParseError("expected case/default", self.peek())
            guard = None
            if self.peek().kind == "ident" and self.peek().value == "when":
                self.i += 1
                guard = self.parse_expr()
            arrow = False
            if self.accept("->"):
                arrow = True
            else:
                self.expect(":")
            if default_label:
                labels = [None]
            case = SwitchCase(line=case_line, labels=labels, guard=guard, arrow=arrow)
            if arrow:
                if self.at("{"):
                    case.stmts.append(self.parse_block())
                else:
                    # expression statement or throw/yield
                    if self.at("throw"):
                        case.stmts.append(self.parse_statement())
                    else:
                        expr = self.parse_expr()
                        self.expect(";")
                        case.stmts.append(ExprStmt(line=expr.line if hasattr(expr, "line") else case_line, expr=expr))
            else:
                while not self.at("}") and not (self.peek().kind == "kw" and self.peek().value in ("case", "default")):
                    case.stmts.append(self.parse_statement())
            cases.append(case)
        self.expect("}")
        return cases

    def _parse_switch_label(self) -> Any:
        # Try pattern label: Type name (optional guard), else expression
        save = self.i
        try:
            self.parse_modifiers()
            if self.peek().kind in ("ident", "kw") and self.peek().value not in ("true", "false", "null"):
                typ = self.parse_type()
                if self.peek().kind == "ident" or (self.peek().kind == "kw" and self.peek().value in ("when",)):
                    name = self.peek().value
                    if name == "when":
                        name = "_"
                    else:
                        self.i += 1
                    return ("pattern", typ, name)
        except ParseError:
            pass
        self.i = save
        return self.parse_ternary()

    def parse_try(self) -> TryStmt:
        line = self.expect_kw("try").line
        resources: list[Any] = []
        if self.accept("("):
            while not self.at(")"):
                save = self.i
                var = self._try_parse_local_var_no_semi()
                if var is not None:
                    resources.append(var)
                else:
                    self.i = save
                    resources.append(self.parse_expr())
                if not self.accept(";"):
                    break
            self.expect(")")
        body = self.parse_block()
        catches = []
        while self.accept_kw("catch"):
            self.expect("(")
            self.parse_modifiers()
            types = [self.parse_type()]
            while self.accept("|"):
                types.append(self.parse_type())
            name = self.expect_ident()
            self.expect(")")
            cb = self.parse_block()
            catches.append((types, name, cb))
        finally_body = None
        if self.accept_kw("finally"):
            finally_body = self.parse_block()
        return TryStmt(line=line, resources=resources, body=body, catches=catches, finally_body=finally_body)

    def _try_parse_local_var_no_semi(self) -> Optional[LocalVarDecl]:
        save = self.i
        try:
            mods, anns = self.parse_modifiers()
            typ = self.parse_type(allow_var=True)
            if self.peek().kind not in ("ident", "kw"):
                self.i = save
                return None
            name = self.expect_ident()
            if not (self.peek().kind == "op" and self.peek().value in ("=", ",", "[")):
                self.i = save
                return None
            decls = []
            while True:
                dims = 0
                while self.at("[") and self.peek(1).value == "]":
                    self.i += 2
                    dims += 1
                init = None
                if self.accept("="):
                    init = self.parse_variable_initializer()
                decls.append(VarDeclarator(line=typ.line, name=name, dims=dims, init=init))
                if not self.accept(","):
                    break
                name = self.expect_ident()
            return LocalVarDecl(line=typ.line, modifiers=mods, annotations=anns, type=typ, declarators=decls)
        except ParseError:
            self.i = save
            return None

    # ------------------------------------------------------------------ expressions
    def parse_expr(self) -> Any:
        return self.parse_assignment()

    def parse_assignment(self) -> Any:
        # lambda?
        lam = self.try_parse_lambda()
        if lam is not None:
            return lam
        left = self.parse_ternary()
        t = self.peek()
        if t.kind == "op" and t.value in ("=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=", ">>>="):
            self.i += 1
            right = self.parse_assignment()
            return AssignExpr(line=left.line if hasattr(left, "line") else t.line, op=t.value, target=left, value=right)
        return left

    def try_parse_lambda(self) -> Optional[LambdaExpr]:
        t = self.peek()
        # single parameter `x ->`
        if t.kind == "ident" and self.peek(1).kind == "op" and self.peek(1).value == "->":
            self.i += 2
            param = Param(line=t.line, name=t.value, type=None)
            return self._parse_lambda_body([param], t.line)
        if t.kind == "op" and t.value == "(":
            # find matching ')' and check next token is '->'
            depth = 0
            j = self.i
            while j < len(self.toks):
                v = self.toks[j].value
                if self.toks[j].kind == "op":
                    if v in "([{":
                        depth += 1
                    elif v in ")]}":
                        depth -= 1
                        if depth == 0:
                            break
                j += 1
            if depth == 0 and j + 1 < len(self.toks) and self.toks[j + 1].kind == "op" and self.toks[j + 1].value == "->":
                # parse lambda params
                save = self.i
                try:
                    params = self._parse_lambda_params()
                    self.expect("->")
                    return self._parse_lambda_body(params, t.line)
                except ParseError:
                    self.i = save
        return None

    def _parse_lambda_params(self) -> list[Param]:
        self.expect("(")
        params: list[Param] = []
        if not self.at(")"):
            while True:
                line = self.peek().line
                mods, anns = self.parse_modifiers()
                save = self.i
                typ = None
                name = None
                try:
                    typ = self.parse_type()
                    if self.peek().kind in ("ident", "kw") and self.peek(1).kind == "op" and self.peek(1).value in (",", ")"):
                        name = self.expect_ident()
                    else:
                        self.i = save
                        typ = None
                except ParseError:
                    self.i = save
                if name is None:
                    name = self.expect_ident()
                    typ = None
                dims = 0
                while self.at("[") and self.peek(1).value == "]":
                    self.i += 2
                    dims += 1
                params.append(Param(line=line, name=name, type=typ, annotations=anns,
                                    modifiers=mods, final="final" in mods))
                if not self.accept(","):
                    break
        self.expect(")")
        return params

    def _parse_lambda_body(self, params: list[Param], line: int) -> LambdaExpr:
        if self.at("{"):
            body = self.parse_block()
            return LambdaExpr(line=line, params=params, body=body, expression_body=False)
        body = self.parse_expr()
        return LambdaExpr(line=line, params=params, body=body, expression_body=True)

    def parse_ternary(self) -> Any:
        cond = self.parse_binary(0)
        if self.accept("?"):
            then_expr = self.parse_expr()
            self.expect(":")
            else_expr = self.parse_expr()
            return TernaryExpr(line=cond.line if hasattr(cond, "line") else 0,
                               cond=cond, then_expr=then_expr, else_expr=else_expr)
        return cond

    PRECEDENCE = {
        "||": 1, "&&": 2, "|": 3, "^": 4, "&": 5,
        "==": 6, "!=": 6,
        "<": 7, ">": 7, "<=": 7, ">=": 7, "instanceof": 7,
        "<<": 8, ">>": 8, ">>>": 8,
        "+": 9, "-": 9,
        "*": 10, "/": 10, "%": 10,
    }

    def parse_binary(self, min_prec: int) -> Any:
        left = self.parse_unary()
        while True:
            t = self.peek()
            op = t.value
            if t.kind == "kw" and op == "instanceof":
                prec = 7
                if prec < min_prec:
                    break
                self.i += 1
                self.parse_modifiers()
                typ = self.parse_type()
                pattern_var = None
                if self.at("("):
                    # record pattern: instanceof Foo(A a, B b)
                    depth = 0
                    while self.i < len(self.toks):
                        v = self.toks[self.i].value
                        if v == "(":
                            depth += 1
                        elif v == ")":
                            depth -= 1
                            if depth == 0:
                                self.i += 1
                                break
                        self.i += 1
                    pattern_var = "_"
                elif self.peek().kind == "ident":
                    pattern_var = self.expect_ident()
                left = InstanceOfExpr(line=t.line, expr=left, type=typ, pattern_var=pattern_var)
                continue
            if t.kind != "op" or op not in self.PRECEDENCE:
                break
            prec = self.PRECEDENCE[op]
            if prec < min_prec:
                break
            self.i += 1
            right = self.parse_binary(prec + 1)
            left = BinaryExpr(line=t.line, op=op, left=left, right=right)
        return left

    def parse_unary(self) -> Any:
        t = self.peek()
        if t.kind == "op" and t.value in ("+", "-", "!", "~", "++", "--"):
            self.i += 1
            operand = self.parse_unary()
            return UnaryExpr(line=t.line, op=t.value, operand=operand, postfix=False)
        # lambda expression beginning with '(' (must be checked before cast)
        if t.kind == "op" and t.value == "(":
            lam = self.try_parse_lambda()
            if lam is not None:
                return lam
            cast = self._try_parse_cast()
            if cast is not None:
                return cast
        return self.parse_postfix(self.parse_primary())

    def _try_parse_cast(self) -> Optional[CastExpr]:
        save = self.i
        try:
            self.expect("(")
            typ = self.parse_type()
            self.expect(")")
            # heuristic to avoid mis-parsing `(expr) + y`: casts need a type-looking name
            simple = typ.base.rsplit(".", 1)[-1]
            typeish = typ.primitive or typ.dims > 0 or bool(typ.args) or "." in typ.base or (simple[:1].isupper())
            nxt = self.peek()
            # A cast is unambiguous when the following token can only begin a
            # primary expression (identifier, literal, new, this, switch, ...).
            unambiguous = (
                nxt.kind in ("ident", "number", "string", "char", "textblock")
                or (nxt.kind == "kw" and nxt.value in ("new", "this", "super", "switch", "true", "false", "null"))
            )
            if not (unambiguous or typeish):
                self.i = save
                return None
            # Cannot be a cast before closing punctuation or a binary operator,
            # except unary +/-/! for a type-looking cast like (int) -x.
            if nxt.kind == "eof" or (nxt.kind == "op" and nxt.value in (")", ";", ",", "]", "}", "?", ":", "=", "+=", "-=", "&&", "||", "==", "!=", "<", ">", "<=", ">=", "/", "%", "&", "|", "^", "*", ".")):
                if not (typeish and nxt.kind == "op" and nxt.value in ("-", "+", "!", "~", "++", "--")):
                    self.i = save
                    return None
            lam = self.try_parse_lambda()
            expr = lam if lam is not None else self.parse_unary()
            return CastExpr(line=self.toks[save].line, type=typ, expr=expr)
        except ParseError:
            self.i = save
            return None

    def parse_postfix(self, expr: Any) -> Any:
        while True:
            t = self.peek()
            if t.kind == "op" and t.value == ".":
                self.i += 1
                # .class, .this, .super, .new, .<T>method
                if self.at_kw("class"):
                    self.i += 1
                    typ = self._expr_to_type(expr)
                    expr = ClassLiteralExpr(line=t.line, type=typ)
                    continue
                if self.at_kw("this") or self.at_kw("super"):
                    qual = self._expr_to_name(expr)
                    kw = self.peek().value
                    self.i += 1
                    expr = ThisExpr(line=t.line, qualifier=qual) if kw == "this" else SuperExpr(line=t.line, qualifier=qual)
                    continue
                if self.at_kw("new"):
                    self.i += 1
                    typ = self.parse_type()
                    args = self.parse_arguments()
                    expr = CallExpr(line=t.line, target=expr, name="new", args=args, qualified="")
                    continue
                type_args: list[TypeRef] = []
                if self.at("<"):
                    type_args = self._parse_expr_type_args()
                name_tok = self.peek()
                name = self.expect_ident()
                if self.at("("):
                    args = self.parse_arguments()
                    expr = CallExpr(line=t.line, target=expr, name=name, args=args,
                                    type_args=type_args, qualified=self._expr_to_name(expr))
                else:
                    expr = FieldAccess(line=t.line, target=expr, name=name)
                continue
            if t.kind == "op" and t.value == "<":
                # Parameterized type method reference: `SoundDefinition<T>::getKeys`,
                # `DefaultStoveRenderer<StoveBlockEntity>::new`, `Foo<Bar>::new`.
                # Consume `<...>` only when it is followed by `::`; otherwise
                # leave `<` to the binary expression parser (less-than).
                save = self.i
                try:
                    type_args = self._parse_expr_type_args()
                    if self.at("::"):
                        # Generic args on the *type* receiver do not change the
                        # runtime target name; keep the raw base expression.
                        expr = MethodRefExpr(line=t.line, target=expr, name="", type_args=type_args)
                        continue
                except ParseError:
                    pass
                self.i = save
            if t.kind == "op" and t.value == "::":
                self.i += 1
                type_args = []
                if self.at("<"):
                    type_args = self._parse_expr_type_args()
                if self.at_kw("new"):
                    name = "new"
                    self.i += 1
                else:
                    name = self.expect_ident()
                if isinstance(expr, MethodRefExpr) and expr.name == "":
                    expr.name = name
                    if type_args:
                        expr.type_args = type_args
                    continue
                expr = MethodRefExpr(line=t.line, target=expr, name=name, type_args=type_args)
                continue
            if t.kind == "op" and t.value == "(":
                # call on arbitrary expression? mostly Name already handled; e.g. lambda invoke
                args = self.parse_arguments()
                expr = CallExpr(line=t.line, target=expr, name="call", args=args)
                continue
            if t.kind == "op" and t.value == "[":
                # Array type token in `Foo[]::new` / `Foo[].class`
                if self.peek(1).kind == "op" and self.peek(1).value == "]":
                    self.i += 2
                    base = self._expr_to_name(expr) or "Object"
                    expr = Name(line=t.line, name=base + "[]")
                    continue
                self.i += 1
                idx = self.parse_expr()
                self.expect("]")
                expr = ArrayAccess(line=t.line, target=expr, index=idx)
                continue
            if t.kind == "op" and t.value in ("++", "--"):
                self.i += 1
                expr = UnaryExpr(line=t.line, op=t.value, operand=expr, postfix=True)
                continue
            break
        return expr

    def _expr_to_type(self, expr: Any) -> TypeRef:
        text = self._expr_to_name(expr)
        return TypeRef(line=expr.line if hasattr(expr, "line") else 0, base=text or "Object")

    def _expr_to_name(self, expr: Any) -> str:
        if isinstance(expr, Name):
            return expr.name
        if isinstance(expr, FieldAccess):
            base = self._expr_to_name(expr.target)
            return f"{base}.{expr.name}" if base else expr.name
        return ""

    def _parse_expr_type_args(self) -> list[TypeRef]:
        self.expect("<")
        args: list[TypeRef] = []
        if not self._at_gt():
            while True:
                args.append(self.parse_type())
                if not self.accept(","):
                    break
        if self._at_gt():
            self._consume_gt()
        else:
            raise ParseError("expected '>' in type arguments", self.peek())
        return args

    def parse_arguments(self) -> list[Any]:
        self.expect("(")
        args = []
        if not self.at(")"):
            while True:
                args.append(self.parse_expr())
                if not self.accept(","):
                    break
        self.expect(")")
        return args

    def parse_primary(self) -> Any:
        t = self.peek()
        line = t.line
        if t.kind == "number":
            self.i += 1
            return self._number_literal(t)
        if t.kind in ("string", "textblock"):
            self.i += 1
            return Literal(line=line, kind="string", value=t.value, raw=t.raw)
        if t.kind == "char":
            self.i += 1
            return Literal(line=line, kind="char", value=t.value, raw=t.raw)
        if t.kind == "kw" and t.value in ("true", "false"):
            self.i += 1
            return Literal(line=line, kind="bool", value=(t.value == "true"), raw=t.value)
        if t.kind == "kw" and t.value == "null":
            self.i += 1
            return Literal(line=line, kind="null", value=None, raw="null")
        if t.kind == "kw" and t.value == "this":
            self.i += 1
            return ThisExpr(line=line)
        if t.kind == "kw" and t.value == "super":
            self.i += 1
            return SuperExpr(line=line)
        if t.kind == "kw" and t.value == "new":
            return self.parse_new()
        if t.kind == "kw" and t.value == "switch":
            sw = self.parse_switch_stmt()
            return SwitchExpr(line=sw.line, expr=sw.expr, cases=sw.cases)
        if t.kind == "kw" and t.value in PRIMITIVES:
            # primitive class literal like int.class or int[].class handled in postfix
            typ = self.parse_type()
            return Name(line=line, name=typ.text())
        if t.kind == "op" and t.value == "(":
            return self.parse_paren_or_cast_like()
        if t.kind == "op" and t.value == "{":
            return self.parse_array_initializer()
        if t.kind == "op" and t.value == "@":
            # annotated type in expression? skip annotations
            self.parse_annotation()
            return self.parse_primary()
        if t.kind in ("ident", "kw"):
            name = self.expect_ident()
            return Name(line=line, name=name)
        raise ParseError("unexpected token in expression", t)

    def parse_paren_or_cast_like(self) -> Any:
        # Note casts are handled earlier in parse_unary; parse_unary calls parse_primary
        # only after cast check, so this is a parenthesized expression.
        line = self.expect("(").line
        expr = self.parse_expr()
        self.expect(")")
        return ParenExpr(line=line, expr=expr)

    def _number_literal(self, t: Token) -> Literal:
        raw = t.value
        clean = raw.replace("_", "")
        lower = clean.lower()
        if lower.endswith("l"):
            kind = "long"
        elif lower.endswith("f"):
            kind = "float"
        elif lower.endswith("d") or "." in clean or "e" in lower and not lower.startswith(("0x", "0b")):
            kind = "double"
        else:
            kind = "int"
        return Literal(line=t.line, kind=kind, value=clean, raw=raw)

    def parse_new(self) -> Any:
        line = self.expect_kw("new").line
        # new Foo<...>(...) or new Foo[...]{...}
        # parse type but stop before '(' or '[' dimension expressions
        # parse_type consumes [] only when empty; here `new int[4]` has expr inside.
        type_tok_start = self.i
        typ = self._parse_new_type()
        if typ.dims > 0 and self.at("{"):
            init = self.parse_array_initializer()
            return NewArrayExpr(line=line, type=typ, dims=[None] * typ.dims, init=init)
        if self.at("["):
            dims: list[Any] = []
            while self.accept("["):
                if self.at("]"):
                    self.i += 1
                    dims.append(None)
                else:
                    dims.append(self.parse_expr())
                    self.expect("]")
            init = None
            if self.at("{"):
                init = self.parse_array_initializer()
            return NewArrayExpr(line=line, type=typ, dims=dims, init=init)
        args = self.parse_arguments()
        anon = None
        if self.at("{"):
            self.anon_counter += 1
            anon_line = self.peek().line
            anon = TypeDecl(line=anon_line, kind="class", name=f"__Anonymous{self.anon_counter}",
                            extends=[typ], file=self.filename)
            self.expect("{")
            while not self.at("}"):
                if self.accept(";"):
                    continue
                m = self.parse_member(anon)
                if m is not None:
                    anon.members.append(m)
            self.expect("}")
        return NewExpr(line=line, type=typ, args=args, anonymous=anon)

    def _parse_new_type(self) -> TypeRef:
        line = self.peek().line
        t = self.peek()
        primitive = t.kind == "kw" and t.value in PRIMITIVES
        base = self.expect_ident() if not primitive else t.value
        if primitive:
            self.i += 1
        else:
            while self.at("."):
                # don't consume . before class? in new context qualified type
                self.i += 1
                base += "." + self.expect_ident()
        args: list[TypeRef] = []
        if self.at("<"):
            self.i += 1
            if not self.at(">"):
                while True:
                    if self.at("?"):
                        args.append(self.parse_type())
                    else:
                        args.append(self.parse_type())
                    if not self.accept(","):
                        break
            if self._at_gt():
                self._consume_gt()
        # Parameterized outer type in a constructor: new Outer<T>.Inner()
        while self.at("."):
            self.i += 1
            base += "." + self.expect_ident()
            if self.at("<"):
                self.i += 1
                args = []
                if not self.at(">"):
                    while True:
                        args.append(self.parse_type())
                        if not self.accept(","):
                            break
                if self._at_gt():
                    self._consume_gt()
        dims = 0
        while self.at("[") and self.peek(1).value == "]":
            self.i += 2
            dims += 1
        return TypeRef(line=line, base=base, args=args, dims=dims, primitive=primitive)


def parse_java(source: str, filename: str = "") -> CompilationUnit:
    tokens = tokenize(source)
    p = Parser(tokens, source, filename)
    return p.parse_compilation_unit(filename)