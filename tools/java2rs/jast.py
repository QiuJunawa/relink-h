"""Lightweight AST for the Java subset consumed by java2rs.

The parser intentionally keeps *all* tokens needed to reproduce source snippets in
diagnostics.  Every node stores ``line`` (1-based) so the Rust generator can emit
``// MANUAL[file:line]`` comments that point back at the original Java source.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Optional


@dataclass
class Node:
    line: int = 0


@dataclass
class Annotation(Node):
    name: str = ""
    args: list[tuple[Optional[str], Any]] = field(default_factory=list)
    raw: str = ""


@dataclass
class TypeRef(Node):
    """A possibly generic/array Java type.

    ``base`` is the dotted name without generic arguments (for example
    ``net.minecraft.util.Identifier`` or ``Map``).  ``args`` holds nested TypeRefs
    (``None`` for wildcards / raw generic placeholders).  ``dims`` is the number
    of array dimensions.
    """
    base: str = ""
    args: list[Optional["TypeRef"]] = field(default_factory=list)
    dims: int = 0
    wildcard: Optional[str] = None  # "?", "? extends X", "? super X"
    primitive: bool = False

    def simple_name(self) -> str:
        return self.base.rsplit(".", 1)[-1]

    def text(self) -> str:
        if self.wildcard:
            return self.wildcard
        s = self.base
        if self.args:
            s += "<" + ", ".join(a.text() if a else "?" for a in self.args) + ">"
        s += "[]" * self.dims
        return s


@dataclass
class VarDeclarator(Node):
    name: str = ""
    dims: int = 0
    init: Any = None


@dataclass
class Param(Node):
    name: str = ""
    type: Optional[TypeRef] = None
    annotations: list[Annotation] = field(default_factory=list)
    modifiers: list[str] = field(default_factory=list)
    varargs: bool = False
    final: bool = False


@dataclass
class CompilationUnit(Node):
    package: str = ""
    imports: list[tuple[str, bool, bool]] = field(default_factory=list)  # name, static, wildcard
    types: list["TypeDecl"] = field(default_factory=list)
    file: str = ""


@dataclass
class Modifiers:
    values: list[str] = field(default_factory=list)
    annotations: list[Annotation] = field(default_factory=list)


@dataclass
class TypeDecl(Node):
    kind: str = "class"  # class/interface/enum/record/annotation
    name: str = ""
    modifiers: list[str] = field(default_factory=list)
    annotations: list[Annotation] = field(default_factory=list)
    type_params: list[str] = field(default_factory=list)
    extends: list[TypeRef] = field(default_factory=list)
    implements: list[TypeRef] = field(default_factory=list)
    permits: list[TypeRef] = field(default_factory=list)
    members: list[Any] = field(default_factory=list)
    enum_constants: list["EnumConstant"] = field(default_factory=list)
    record_params: list[Param] = field(default_factory=list)
    javadoc: str = ""
    file: str = ""
    parent: Optional[str] = None


@dataclass
class EnumConstant(Node):
    name: str = ""
    annotations: list[Annotation] = field(default_factory=list)
    args: list[Any] = field(default_factory=list)
    body: Optional[list[Any]] = None  # list[Member]


@dataclass
class FieldDecl(Node):
    modifiers: list[str] = field(default_factory=list)
    annotations: list[Annotation] = field(default_factory=list)
    type: TypeRef = field(default_factory=TypeRef)
    declarators: list[VarDeclarator] = field(default_factory=list)


@dataclass
class MethodDecl(Node):
    name: str = ""
    modifiers: list[str] = field(default_factory=list)
    annotations: list[Annotation] = field(default_factory=list)
    type_params: list[str] = field(default_factory=list)
    return_type: Optional[TypeRef] = None
    params: list[Param] = field(default_factory=list)
    throws: list[TypeRef] = field(default_factory=list)
    body: Optional["BlockStmt"] = None
    default_value: Any = None
    is_constructor: bool = False
    compact_constructor: bool = False
    varargs: bool = False


@dataclass
class InitBlock(Node):
    static: bool = False
    body: Optional["BlockStmt"] = None


# ---------------------------------------------------------------------------
# Statements
# ---------------------------------------------------------------------------


@dataclass
class Stmt(Node):
    pass


@dataclass
class BlockStmt(Stmt):
    stmts: list[Stmt] = field(default_factory=list)


@dataclass
class EmptyStmt(Stmt):
    pass


@dataclass
class ExprStmt(Stmt):
    expr: Any = None


@dataclass
class LocalVarDecl(Stmt):
    modifiers: list[str] = field(default_factory=list)
    annotations: list[Annotation] = field(default_factory=list)
    type: TypeRef = field(default_factory=TypeRef)
    declarators: list[VarDeclarator] = field(default_factory=list)


@dataclass
class IfStmt(Stmt):
    cond: Any = None
    then_branch: Any = None
    else_branch: Any = None


@dataclass
class WhileStmt(Stmt):
    cond: Any = None
    body: Any = None


@dataclass
class DoWhileStmt(Stmt):
    body: Any = None
    cond: Any = None


@dataclass
class ForStmt(Stmt):
    init: Any = None  # BlockStmt-ish list or Expr
    cond: Any = None
    update: Any = None
    body: Any = None


@dataclass
class ForEachStmt(Stmt):
    modifiers: list[str] = field(default_factory=list)
    annotations: list[Annotation] = field(default_factory=list)
    type: TypeRef = field(default_factory=TypeRef)
    name: str = ""
    iterable: Any = None
    body: Any = None


@dataclass
class SwitchCase(Node):
    labels: list[Any] = field(default_factory=list)  # None = default
    guard: Any = None
    stmts: list[Stmt] = field(default_factory=list)
    arrow: bool = False


@dataclass
class SwitchStmt(Stmt):
    expr: Any = None
    cases: list[SwitchCase] = field(default_factory=list)


@dataclass
class ReturnStmt(Stmt):
    value: Any = None


@dataclass
class ThrowStmt(Stmt):
    value: Any = None


@dataclass
class BreakStmt(Stmt):
    label: Optional[str] = None


@dataclass
class ContinueStmt(Stmt):
    label: Optional[str] = None


@dataclass
class YieldStmt(Stmt):
    value: Any = None


@dataclass
class TryStmt(Stmt):
    resources: list[Any] = field(default_factory=list)
    body: Optional[BlockStmt] = None
    catches: list[tuple[list[TypeRef], str, BlockStmt]] = field(default_factory=list)
    finally_body: Optional[BlockStmt] = None


@dataclass
class SynchronizedStmt(Stmt):
    expr: Any = None
    body: Optional[BlockStmt] = None


@dataclass
class AssertStmt(Stmt):
    cond: Any = None
    message: Any = None


@dataclass
class LabeledStmt(Stmt):
    label: str = ""
    body: Any = None


@dataclass
class LocalTypeStmt(Stmt):
    decl: Optional[TypeDecl] = None


# ---------------------------------------------------------------------------
# Expressions
# ---------------------------------------------------------------------------


@dataclass
class Expr(Node):
    pass


@dataclass
class Literal(Expr):
    kind: str = "null"  # int/long/float/double/char/string/bool/null
    value: Any = None
    raw: str = ""


@dataclass
class Name(Expr):
    name: str = ""


@dataclass
class ThisExpr(Expr):
    qualifier: Optional[str] = None


@dataclass
class SuperExpr(Expr):
    qualifier: Optional[str] = None


@dataclass
class FieldAccess(Expr):
    target: Any = None
    name: str = ""
    line: int = 0


@dataclass
class ArrayAccess(Expr):
    target: Any = None
    index: Any = None


@dataclass
class CallExpr(Expr):
    target: Optional[Any] = None  # None => unqualified
    name: str = ""
    args: list[Any] = field(default_factory=list)
    type_args: list[TypeRef] = field(default_factory=list)
    qualified: str = ""  # textual receiver if simple qualified name


@dataclass
class NewExpr(Expr):
    type: TypeRef = field(default_factory=TypeRef)
    args: list[Any] = field(default_factory=list)
    anonymous: Optional[TypeDecl] = None


@dataclass
class NewArrayExpr(Expr):
    type: TypeRef = field(default_factory=TypeRef)
    dims: list[Any] = field(default_factory=list)
    dim_exprs: list[Any] = field(default_factory=list)
    init: Optional["ArrayInit"] = None


@dataclass
class ArrayInit(Expr):
    values: list[Any] = field(default_factory=list)


@dataclass
class LambdaExpr(Expr):
    params: list[Param] = field(default_factory=list)
    body: Any = None  # Expr or BlockStmt
    expression_body: bool = False


@dataclass
class MethodRefExpr(Expr):
    target: Any = None
    name: str = ""
    type_args: list[TypeRef] = field(default_factory=list)


@dataclass
class UnaryExpr(Expr):
    op: str = ""
    operand: Any = None
    postfix: bool = False


@dataclass
class BinaryExpr(Expr):
    op: str = ""
    left: Any = None
    right: Any = None


@dataclass
class AssignExpr(Expr):
    op: str = "="
    target: Any = None
    value: Any = None


@dataclass
class TernaryExpr(Expr):
    cond: Any = None
    then_expr: Any = None
    else_expr: Any = None


@dataclass
class CastExpr(Expr):
    type: TypeRef = field(default_factory=TypeRef)
    expr: Any = None


@dataclass
class InstanceOfExpr(Expr):
    expr: Any = None
    type: TypeRef = field(default_factory=TypeRef)
    pattern_var: Optional[str] = None


@dataclass
class ClassLiteralExpr(Expr):
    type: TypeRef = field(default_factory=TypeRef)


@dataclass
class ParenExpr(Expr):
    expr: Any = None


@dataclass
class SwitchExpr(Expr):
    expr: Any = None
    cases: list[SwitchCase] = field(default_factory=list)


@dataclass
class TypeArgsExpr(Expr):
    """Explicit type arguments used as a receiver/method call, e.g. Foo.<Bar>baz()."""
    type_args: list[TypeRef] = field(default_factory=list)
    expr: Any = None