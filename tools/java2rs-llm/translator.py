"""Java AST -> Graft Rust (`no_std`) translator.

Design goals
------------
* Parse real Fabric mods (Java 21) and lower every supported construct to Rust
  without asking an LLM: control flow stays structured Rust; Java values are
  uniform `graft::java::JVal` values with a deterministic runtime.
* Java exception syntax (`throw`, `try`/`catch`/`finally`, try-with-resources)
  lowers to the `graft::java` pending-exception slot; anonymous classes capture
  outer locals/`this` into `__cap_*` fields; `@Mixin` annotations are extracted
  into structured `graft.mixin.yaml` entries.  Only constructs that truly need a
  host implementation (`native`), explicit route-B opt-in (`@Overwrite`) or
  unparseable input are emitted as ``MANUAL[file:line]`` comments and recorded in
  `report.json` / `report.md`.
* Calls into known Fabric APIs are mapped to Graft facade helpers
  (`jOnClientTick`, `jRegisterKeyBinding`, `jOnClientTick`, `jSendChat`,
  `jOverlayLine`, `jIdentVal`, ...) and unbound Minecraft calls are collected in
  the report as bridge gaps instead of silently disappearing.
"""
from __future__ import annotations

import json
import os
import re
from collections import Counter
from dataclasses import dataclass, field, fields as dc_fields, is_dataclass
from pathlib import Path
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

RUST_KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
    "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
    "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn",
    "abstract", "become", "box", "do", "final", "macro", "override", "priv", "typeof",
    "unsized", "virtual", "yield", "try", "gen",
}

MANUAL_MIXIN_ANNOTATIONS = {
    "Inject", "Redirect", "ModifyArg", "ModifyArgs", "ModifyVariable", "ModifyConstants",
    "ModifyConstant", "WrapOperation", "WrapWithCondition", "Overwrite", "Shadow",
    "Accessor", "Invoker", "Unique", "Final", "Mutable", "Coerce", "Share",
}

# Runtime implementation coverage mirrored from runtime/java_compat.rs.  The
# report uses these sets to separate actually-implemented APIs from silent null
# stubs so missing Graft host capabilities are visible instead of pretending to work.
JAVA_RUNTIME_IMPLS = {
    "String", "StringBuilder", "StringBuffer", "Objects", "Arrays", "Collections",
    "List", "ImmutableList", "Lists", "Set", "Sets", "ImmutableSet", "Collection",
    "Map", "HashMap", "LinkedHashMap", "TreeMap", "ImmutableMap", "Maps",
    "Optional", "Pair", "Stream", "IntStream", "LongStream", "DoubleStream",
    "Collectors", "System", "Thread", "Runtime", "Math", "Integer", "Long",
    "Double", "Float", "Boolean", "Character", "Random", "Iterator", "StringJoiner",
    "StringUtils", "MathHelper", "Mth", "Util",
}
FABRIC_RUNTIME_IMPLS = {
    "ClientTickEvents", "ServerTickEvents", "ClientLifecycleEvents",
    "ClientReceiveMessageEvents", "KeyBindingHelper", "FabricLoader",
    "Component", "Text", "Identifier", "ResourceLocation", "HudElementRegistry",
    "HudRenderCallback", "ClientModInitializer", "ModInitializer",
}
MC_FACADE_IMPLS = {
    "Minecraft", "MinecraftClient", "Player", "ClientPlayerEntity", "World", "Level",
    "ClientLevel", "Direction", "BlockPos", "Vec3i", "Vec3", "Vec3d", "Vector3f",
    "Block", "BlockState", "Item", "ItemStack", "Items", "Blocks", "BuiltInRegistries",
    "Registry", "KeyMapping", "KeyBinding", "Options", "InputConstants$Key",
    "MouseButtonEvent", "DeltaTracker", "Profiler", "Window",
}
HOST_BLOCKED_OWNERS = {
    "Screen", "GuiScreen", "GuiBase", "DrawContext", "GuiGraphics", "RenderSystem",
    "BufferBuilder", "Tessellator", "VertexConsumer", "MatrixStack", "PoseStack",
    "Font", "TextRenderer", "RenderType", "ShaderProgram", "GameRenderer",
    "LevelRenderer", "FluidRenderer", "ItemRenderer", "EntityRenderer",
    "BlockEntityRenderer", "MouseHandler", "KeyboardHandler", "Files", "Paths",
    "File", "Path", "NativeImage", "TextureManager", "SoundManager",
    "RenderPipeline", "IrisApi", "ShaderInstance", "MultiBufferSource", "VertexFormat",
}


def classify_external_symbol(sym: str, internal_prefixes: list[str]) -> str:
    """Return implemented / internal / dynamic_dispatch / partial / host_blocked / unimplemented."""
    if not sym:
        return "dynamic_dispatch"
    if "." not in sym:
        return "dynamic_dispatch"
    owner_path, _, _method = sym.rpartition(".")
    for prefix in internal_prefixes:
        if sym.startswith(prefix + ".") or owner_path == prefix or owner_path.startswith(prefix + "."):
            return "internal"
    simple_owner = owner_path.split(".")[-1]
    root = owner_path.split(".")[0]
    segments = owner_path.split(".")
    if simple_owner[0].islower() and "." not in owner_path:
        # local variable / field call: resolved by jCall dispatch at runtime
        return "dynamic_dispatch"
    if simple_owner.isupper() or simple_owner in ("LOGGER", "logger"):
        # static field receiver such as Litematica.LOGGER.error(...)
        return "dynamic_dispatch"
    if simple_owner in JAVA_RUNTIME_IMPLS or root in JAVA_RUNTIME_IMPLS:
        return "implemented"
    if simple_owner in FABRIC_RUNTIME_IMPLS or owner_path in FABRIC_RUNTIME_IMPLS:
        return "implemented"
    if any(seg in MC_FACADE_IMPLS for seg in segments):
        return "partial"
    if any(seg in HOST_BLOCKED_OWNERS for seg in segments):
        return "host_blocked"
    return "unimplemented"


@dataclass
class ManualIssue:
    file: str
    line: int
    kind: str
    message: str
    source: str = ""
    context: str = ""


@dataclass
class GeneratedClass:
    fqcn: str
    module: str
    decl: TypeDecl
    unit: CompilationUnit
    rel_file: str
    source_lines: list[str]


@dataclass
class ClassInfo:
    fqcn: str
    module: str
    decl: TypeDecl
    fields: dict[str, FieldDecl] = field(default_factory=dict)  # field name -> decl
    field_types: dict[str, TypeRef] = field(default_factory=dict)
    static_fields: set[str] = field(default_factory=set)
    enum_constants: set[str] = field(default_factory=set)
    methods: list[tuple[MethodDecl, str]] = field(default_factory=list)  # decl, rust fn name
    static_methods: set[str] = field(default_factory=set)
    instance_methods: set[str] = field(default_factory=set)
    method_arities: dict[str, list[int]] = field(default_factory=dict)
    superclass: Optional[str] = None
    is_interface: bool = False
    is_enum: bool = False


def rust_ident(name: str) -> str:
    if not name:
        return "__unused"
    if name == "_":
        return "__unused"
    out = []
    for i, ch in enumerate(name):
        if ch == "$":
            out.append("__dollar__")
        elif ch.isalnum() or ch == "_":
            if ord(ch) > 127:
                out.append(f"u{ord(ch):04x}")
            else:
                out.append(ch)
        else:
            out.append("_")
    s = "".join(out)
    if s[0].isdigit():
        s = "_" + s
    if s in RUST_KEYWORDS:
        s = s + "_"
    return s


def rust_str(s: str) -> str:
    out = ['"']
    for ch in s:
        o = ord(ch)
        if ch == "\\":
            out.append("\\\\")
        elif ch == '"':
            out.append('\\"')
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif ch == "\t":
            out.append("\\t")
        elif o < 32 or o == 127:
            out.append(f"\\u{{{o:x}}}")
        else:
            out.append(ch)
    out.append('"')
    return "".join(out)


def annotation_name(ann: Annotation) -> str:
    return ann.name.rsplit(".", 1)[-1]


def annotation_arg(ann: Annotation, key: str) -> Any:
    for k, v in ann.args:
        if k == key:
            return v
    if key == "value":
        for k, v in ann.args:
            if k is None:
                return v
    return None


def literal_string(expr: Any) -> Optional[str]:
    if isinstance(expr, Literal) and expr.kind == "string":
        return expr.value if isinstance(expr.value, str) else None
    if isinstance(expr, ParenExpr):
        return literal_string(expr.expr)
    if isinstance(expr, BinaryExpr) and expr.op == "+":
        a = literal_string(expr.left)
        b = literal_string(expr.right)
        if a is not None and b is not None:
            return a + b
    return None


def expr_path(expr: Any) -> Optional[str]:
    if isinstance(expr, Name):
        return expr.name
    if isinstance(expr, FieldAccess):
        base = expr_path(expr.target)
        if base:
            return base + "." + expr.name
    return None


MIXIN_KIND_MAP = {
    "Inject": "Inject",
    "Redirect": "WrapCall",
    "WrapOperation": "WrapCall",
    "WrapWithCondition": "WrapCall",
    "ModifyArg": "ModifyArg",
    "ModifyArgs": "ModifyArgs",
    "ModifyVariable": "ModifyLocal",
    "ModifyConstant": "ModifyConstant",
    "ModifyConstants": "ModifyConstant",
    "Accessor": "Accessor",
    "Invoker": "Invoker",
    "Overwrite": "Overwrite",
    "Shadow": "Shadow",
    "Unique": "Unique",
    "Final": "Metadata",
    "Mutable": "Metadata",
    "Coerce": "Metadata",
    "Share": "Metadata",
}


def java_desc_type(t: Optional[TypeRef]) -> str:
    if t is None:
        return "V"
    base = t.base
    dims = t.dims
    prim = {"void": "V", "boolean": "Z", "byte": "B", "char": "C", "short": "S",
            "int": "I", "long": "J", "float": "F", "double": "D"}.get(base)
    if prim:
        return prim + ("[" * dims)
    return "[" * dims + "L" + base.replace(".", "/") + ";"


def java_method_desc(m: MethodDecl) -> str:
    return "(" + "".join(java_desc_type(p.type) for p in m.params) + ")" + java_desc_type(m.return_type)


def yaml_scalar(v: Any) -> str:
    if v is None:
        return "null"
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return str(v)
    return json.dumps(str(v), ensure_ascii=False)


def yaml_dump(data: Any, indent: int = 0) -> list[str]:
    """Small YAML emitter (no PyYAML dependency) sufficient for mixin manifests."""
    ind = " " * indent
    lines: list[str] = []
    if isinstance(data, dict):
        for k, v in data.items():
            if isinstance(v, dict):
                if not v:
                    lines.append(f"{ind}{k}: {{}}")
                else:
                    lines.append(f"{ind}{k}:")
                    lines.extend(yaml_dump(v, indent + 2))
            elif isinstance(v, list):
                if not v:
                    lines.append(f"{ind}{k}: []")
                else:
                    lines.append(f"{ind}{k}:")
                    lines.extend(yaml_dump(v, indent + 2))
            else:
                lines.append(f"{ind}{k}: {yaml_scalar(v)}")
    elif isinstance(data, list):
        for item in data:
            if isinstance(item, dict) and item:
                first = True
                for k, v in item.items():
                    prefix = f"{ind}- " if first else f"{ind}  "
                    first = False
                    if isinstance(v, dict):
                        if not v:
                            lines.append(f"{prefix}{k}: {{}}")
                        else:
                            lines.append(f"{prefix}{k}:")
                            lines.extend(yaml_dump(v, indent + 4))
                    elif isinstance(v, list):
                        if not v:
                            lines.append(f"{prefix}{k}: []")
                        else:
                            lines.append(f"{prefix}{k}:")
                            lines.extend(yaml_dump(v, indent + 4))
                    else:
                        lines.append(f"{prefix}{k}: {yaml_scalar(v)}")
            elif isinstance(item, dict):
                lines.append(f"{ind}- {{}}")
            else:
                lines.append(f"{ind}- {yaml_scalar(item)}")
    else:
        lines.append(f"{ind}{yaml_scalar(data)}")
    return lines


class Translator:
    def __init__(self, source_root: Path, out_dir: Path, parse_errors: Optional[dict[str, str]] = None):
        self.source_root = source_root
        self.out_dir = out_dir
        self.units: list[CompilationUnit] = []
        self.parse_errors: dict[str, str] = parse_errors or {}
        self.classes: dict[str, GeneratedClass] = {}
        self.simple_to_fqcn: dict[str, list[str]] = {}
        self.class_infos: dict[str, ClassInfo] = {}
        self.manual: list[ManualIssue] = []
        self.stats = Counter()
        self.external_calls: Counter[str] = Counter()
        self.external_sites: dict[str, list[dict[str, Any]]] = {}
        self.mapped_calls: Counter[str] = Counter()
        self.bridge_gaps: Counter[str] = Counter()
        self.lambdas: list[tuple[str, str, str, str]] = []  # lambda id, module, fn name, class fqcn
        self.lambda_counter = 0
        self.anon_counter = 0
        self.current_file = ""
        self.source_lines_cache: dict[str, list[str]] = {}
        self.fabric_meta: dict[str, Any] = {}
        self.mixin_entries: list[dict[str, Any]] = []
        self.mixin_class_meta: dict[str, dict[str, Any]] = {}
        self.mixin_seq = 0
        self.anon_captures: dict[str, list[str]] = {}
        self.anon_outer_this: set[str] = set()
        self.source_files_total = 0
        self._lambda_bodies: list[tuple[str, str]] = []
        self._lambda_dispatch: list[tuple[str, str, str]] = []
        self.dispatch_map: dict[str, dict[str, list[tuple[Optional[int], str, str, bool]]]] = {}

    # ------------------------------------------------------------------ indexing
    def add_unit(self, unit: CompilationUnit, rel_file: str, source_lines: list[str]) -> None:
        self.units.append(unit)
        self.source_files_total += 1
        self.source_lines_cache[rel_file] = source_lines
        unit._rel_file = rel_file
        package = unit.package
        # collect anonymous NewExpr types lazily in a second pass after named classes
        def walk_type(td: TypeDecl, nesting: list[str], top_rel: str):
            if td.name.startswith("__Anonymous"):
                # name will be fixed later by caller context; keep temporary unique
                self.anon_counter += 1
                td._anon_seq = self.anon_counter
            path = ".".join(nesting + [td.name]) if nesting else td.name
            fqcn = f"{package}.{path}" if package else path
            # anonymous placeholder will be renamed in _index_anon
            mod = rust_ident(fqcn.replace(".", "__").replace("$", "__"))
            gc = GeneratedClass(fqcn=fqcn, module=mod, decl=td, unit=unit,
                                rel_file=top_rel, source_lines=source_lines)
            td._fqcn = fqcn
            td._module = mod
            td._rel_file = top_rel
            # avoid collision for temporary anon names
            key = fqcn
            suffix = 1
            while key in self.classes:
                suffix += 1
                key = f"{fqcn}__{suffix}"
            if key != fqcn:
                td._fqcn = key
                gc.fqcn = key
                gc.module = rust_ident(key.replace(".", "__").replace("$", "__"))
            self.classes[key] = gc
            for member in td.members:
                if isinstance(member, TypeDecl):
                    walk_type(member, nesting + [td.name], top_rel)
                elif isinstance(member, MethodDecl) and member.body:
                    self._index_anon_in_node(member.body, key, top_rel)
                elif isinstance(member, FieldDecl):
                    for d in member.declarators:
                        if d.init:
                            self._index_anon_in_node(d.init, key, top_rel)
            for ec in td.enum_constants:
                if ec.body:
                    ec_members = ec.body.members if hasattr(ec.body, "members") else (ec.body if isinstance(ec.body, list) else [])
                    for m in ec_members:
                        if isinstance(m, MethodDecl) and m.body:
                            self._index_anon_in_node(m.body, key, top_rel)
        for td in unit.types:
            walk_type(td, [], rel_file)
        # nested anonymous types discovered by _index_anon_in_node are queued
        if hasattr(self, "_pending_anon"):
            pass

    def _index_anon_in_node(self, node: Any, owner_fqcn: str, rel_file: str,
                            checked: Optional[set[int]] = None) -> None:
        """Rename anonymous class declarations and register them as GeneratedClass."""
        if node is None or isinstance(node, (str, int, float, bool, bytes)):
            return
        if checked is None:
            checked = set()
        if id(node) in checked:
            return
        checked.add(id(node))
        if isinstance(node, NewExpr):
            for a in node.args:
                self._index_anon_in_node(a, owner_fqcn, rel_file, checked)
            if node.anonymous is not None:
                self.anon_counter += 1
                td = node.anonymous
                anon_simple = f"{owner_fqcn.split('.')[-1]}$__Anonymous{self.anon_counter}"
                td.name = anon_simple
                td._anon_owner = owner_fqcn
                td._anon_line = node.line
                fqcn = f"{owner_fqcn}${anon_simple.split('$')[-1]}"
                td._fqcn = fqcn
                mod = rust_ident(fqcn.replace(".", "__").replace("$", "__"))
                td._module = mod
                td._rel_file = rel_file
                gc = GeneratedClass(fqcn=fqcn, module=mod, decl=td,
                                    unit=self._unit_for_file(rel_file),
                                    rel_file=rel_file,
                                    source_lines=self.source_lines_cache.get(rel_file, []))
                self.classes[fqcn] = gc
                node._anon_fqcn = fqcn
                for m in td.members:
                    if isinstance(m, MethodDecl) and m.body:
                        self._index_anon_in_node(m.body, fqcn, rel_file, checked)
                    elif isinstance(m, FieldDecl):
                        for d in m.declarators:
                            if d.init:
                                self._index_anon_in_node(d.init, fqcn, rel_file, checked)
            return
        if isinstance(node, (list, tuple)):
            for x in node:
                self._index_anon_in_node(x, owner_fqcn, rel_file, checked)
            return
        if isinstance(node, LambdaExpr):
            self._index_anon_in_node(node.body, owner_fqcn, rel_file, checked)
            return
        for attr in ("expr", "target", "left", "right", "cond", "then_expr", "else_expr",
                     "value", "index", "operand", "init", "update", "body", "then_branch",
                     "else_branch", "iterable", "iterable", "declarators", "resources", "finally_body"):
            if hasattr(node, attr):
                self._index_anon_in_node(getattr(node, attr), owner_fqcn, rel_file, checked)
        if isinstance(node, Stmt) or type(node).__name__.endswith("Stmt"):
            for attr in ("stmts",):
                if hasattr(node, attr):
                    self._index_anon_in_node(getattr(node, attr), owner_fqcn, rel_file, checked)
        if isinstance(node, CallExpr):
            for a in node.args:
                self._index_anon_in_node(a, owner_fqcn, rel_file, checked)
        if isinstance(node, NewArrayExpr):
            self._index_anon_in_node(node.init, owner_fqcn, rel_file, checked)
            for d in node.dims:
                self._index_anon_in_node(d, owner_fqcn, rel_file, checked)
        if isinstance(node, ArrayInit):
            for v in node.values:
                self._index_anon_in_node(v, owner_fqcn, rel_file, checked)
        if isinstance(node, SwitchStmt) or isinstance(node, SwitchExpr):
            for c in node.cases:
                for lab in c.labels:
                    self._index_anon_in_node(lab, owner_fqcn, rel_file, checked)
                for st in c.stmts:
                    self._index_anon_in_node(st, owner_fqcn, rel_file, checked)
        if isinstance(node, TryStmt):
            self._index_anon_in_node(node.body, owner_fqcn, rel_file, checked)
            for res in node.resources:
                self._index_anon_in_node(res, owner_fqcn, rel_file, checked)
            for _, _, cb in node.catches:
                self._index_anon_in_node(cb, owner_fqcn, rel_file, checked)
            self._index_anon_in_node(node.finally_body, owner_fqcn, rel_file, checked)

    def _unit_for_file(self, rel_file: str) -> CompilationUnit:
        for u in self.units:
            if getattr(u, "_rel_file", None) == rel_file:
                return u
        return CompilationUnit()

    def finalize_index(self) -> None:
        # assign unit backrefs and build simple name index
        for rel, lines in self.source_lines_cache.items():
            for u in self.units:
                if u.file == rel or u.file.endswith(rel):
                    u._rel_file = rel
                    break
        for fqcn, gc in self.classes.items():
            simple = gc.decl.name.split("$")[-1]
            self.simple_to_fqcn.setdefault(simple, []).append(fqcn)
            self._build_class_info(gc)

    def _build_class_info(self, gc: GeneratedClass) -> None:
        td = gc.decl
        info = ClassInfo(fqcn=gc.fqcn, module=gc.module, decl=td,
                         is_interface=td.kind == "interface",
                         is_enum=td.kind == "enum")
        for ec in td.enum_constants:
            info.enum_constants.add(ec.name)
            info.fields[ec.name] = None  # type: ignore[assignment]
            info.static_fields.add(ec.name)
        for m in td.members:
            if isinstance(m, FieldDecl):
                for d in m.declarators:
                    info.fields[d.name] = m
                    info.field_types[d.name] = m.type
                    if "static" in m.modifiers or td.kind == "interface":
                        info.static_fields.add(d.name)
            elif isinstance(m, MethodDecl):
                if m.is_constructor:
                    continue
                name = m.name
                if "static" in m.modifiers or td.kind == "interface":
                    info.static_methods.add(name)
                else:
                    info.instance_methods.add(name)
                info.method_arities.setdefault(name, []).append(len(m.params))
        if td.kind == "interface":
            info.static_methods -= info.instance_methods
        if td.extends:
            info.superclass = td.extends[0].text()
        self.class_infos[gc.fqcn] = info

    # ------------------------------------------------------------------ import resolution
    def unit_imports(self, unit: CompilationUnit) -> tuple[dict[str, str], list[str], dict[str, str]]:
        """Return simple->fqcn single imports, wildcard package prefixes, static member map."""
        single: dict[str, str] = {}
        wildcard: list[str] = []
        static_members: dict[str, str] = {}
        for name, is_static, is_wild in unit.imports:
            if is_static:
                if is_wild:
                    continue
                if "." in name:
                    owner, member = name.rsplit(".", 1)
                    static_members[member] = owner
            elif is_wild:
                wildcard.append(name)
            else:
                single[name.rsplit(".", 1)[-1]] = name
        return single, wildcard, static_members

    def resolve_class_name(self, name: str, unit: CompilationUnit, owner_fqcn: Optional[str] = None) -> str:
        if not name:
            return name
        name = name.strip()
        if name.endswith("[]"):
            return name
        # already fqcn with package prefix
        if name in self.classes:
            return name
        if "." in name and name.split(".", 1)[0] in ("net", "java", "javax", "com", "org", "io", "fi", "mod", "carpet", "baritone", "snownee", "journeymap", "viaversion", "cc", "me"):
            if name in self.classes or name.startswith(("net.minecraft", "java.", "net.fabricmc", "net.mojang")):
                return name
        single, wildcard, _ = self.unit_imports(unit)
        head, dot, rest = name.partition(".")
        if head in single:
            cand = single[head] + (("." + rest) if dot else "")
            if cand in self.classes or rest:
                return cand
        if owner_fqcn:
            # nested type of current class or its ancestors
            base = owner_fqcn.rsplit(".", 1)[0] if "." in owner_fqcn else ""
            for cand in ([f"{owner_fqcn}.{name}"] if not dot else []):
                if cand in self.classes:
                    return cand
            # sibling in same package
            if base:
                cand = f"{base}.{name}"
                if cand in self.classes:
                    return cand
        package = unit.package
        if package:
            if package + "." + name in self.classes:
                return package + "." + name
        for prefix in wildcard:
            cand = prefix + "." + name
            if cand in self.classes:
                return cand
        return name

    def is_class_like(self, expr: Any, ctx: "MethodCtx") -> bool:
        path = expr_path(expr)
        if not path:
            return False
        first = path.split(".", 1)[0]
        if first in ctx.lookup_names():
            return False
        if first in ("this", "super"):
            return False
        resolved = self.resolve_class_name(first, ctx.unit, ctx.info.fqcn if ctx.info else None)
        if resolved in self.classes:
            return True
        if first in ctx.single_imports:
            return True
        if first[:1].isupper():
            return True
        if path.startswith(("net.", "java.", "javax.", "com.", "org.", "io.", "fi.", "mod.", "carpet.", "baritone.", "snownee.", "journeymap.", "viaversion.", "cc.", "me.")):
            return True
        # static imported fields / classes
        if first in ctx.static_imports:
            return True
        return False

    # ------------------------------------------------------------------ diagnostics
    def rel_source_line(self, rel_file: str, line: int) -> str:
        lines = self.source_lines_cache.get(rel_file)
        if lines and 1 <= line <= len(lines):
            return lines[line - 1].strip()
        return ""

    def add_manual(self, ctx: Optional["MethodCtx"], line: int, kind: str, message: str,
                   rel_file: Optional[str] = None, context: str = "") -> None:
        rf = rel_file or (ctx.rel_file if ctx else self.current_file)
        src = self.rel_source_line(rf, line)
        self.manual.append(ManualIssue(file=rf, line=line, kind=kind, message=message,
                                       source=src, context=context))

    def manual_comment(self, ctx: "MethodCtx", line: int, kind: str, message: str,
                       indent: str, context: str = "") -> list[str]:
        self.add_manual(ctx, line, kind, message, context=context)
        src = self.rel_source_line(ctx.rel_file, line)
        out = [f"{indent}// MANUAL[{ctx.rel_file}:{line}] {message}"]
        if src:
            out.append(f"{indent}//   JAVA: {src}")
        return out

    # ------------------------------------------------------------------ main entry
    def translate(self) -> dict[str, Any]:
        self.finalize_index()
        self._scan_fabric_meta()
        self._scan_mixin_metadata()
        (self.out_dir / "src" / "classes").mkdir(parents=True, exist_ok=True)
        dispatch_entries: list[str] = []
        clinit_calls: list[str] = []
        for fqcn, gc in sorted(self.classes.items()):
            mod_code, mod_dispatch = self._emit_class(gc)
            (self.out_dir / "src" / "classes" / f"{gc.module}.rs").write_text(mod_code, encoding="utf-8")
            dispatch_entries.extend(mod_dispatch)
            clinit_calls.append(f"    let _ = classes::{gc.module}::__clinit__();")
        # parse failures become explicit manual stubs
        for rel, err in self.parse_errors.items():
            self.add_manual(None, self._line_from_parse_error(err), "parse-error",
                            f"Java parser failed: {err}", rel_file=rel)
        self._write_manual_stubs()
        self._write_java_runtime()
        lib = self._emit_lib(dispatch_entries, clinit_calls)
        (self.out_dir / "src" / "lib.rs").write_text(lib, encoding="utf-8")
        self._write_manifest_and_mixins()
        report = self._build_report()
        (self.out_dir / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        (self.out_dir / "report.md").write_text(self._render_report_md(report), encoding="utf-8")
        return report

    @staticmethod
    def _line_from_parse_error(err: str) -> int:
        m = re.search(r"line (\d+)", err)
        return int(m.group(1)) if m else 1

    def _emit_lib(self, dispatch_entries: list[str], clinit_calls: list[str]) -> str:
        lines = [
            "//! Generated by tools/java2rs. Do not edit by hand; edit the Java source and re-run java2rs.",
            "#![no_std]",
            "#![allow(non_snake_case, non_camel_case_types, unused_variables, unused_mut, dead_code, unused_imports, unused_assignments, non_upper_case_globals, unreachable_code)]",
            "",
            "mod java_compat;",
            "use crate::java_compat::*;",
            "",
            "pub mod classes {",
        ]
        # declare each module via #[path] since file name is already module name
        for fqcn, gc in sorted(self.classes.items()):
            lines.append(f"    #[path = \"{gc.module}.rs\"]")
            lines.append(f"    pub mod {gc.module};")
        lines.append("}")
        lines.append("")
        lines.append("pub mod manual_stubs;")
        lines.append("")
        lines.append("pub fn __graft_dispatch(class: &str, method: &str, this: JVal, __jargs: &[JVal]) -> Option<JVal> {")
        lines.append("    match (class, method) {")
        for fqcn in sorted(self.dispatch_map):
            for jname in sorted(self.dispatch_map[fqcn]):
                arms = self.dispatch_map[fqcn][jname]
                key = f"        ({rust_str(fqcn)}, {rust_str(jname)}) => "
                # single wildcard/arity group
                if len(arms) == 1 and arms[0][0] is None:
                    _, module, fname, _ = arms[0]
                    lines.append(f"{key}Some(classes::{module}::{fname}(this, __jargs)),")
                    continue
                lines.append(key + "match __jargs.len() {")
                fallback = None
                seen_arities = set()
                for arity, module, fname, varargs in arms:
                    if arity is None:
                        if fallback is None:
                            fallback = (module, fname)
                    elif varargs:
                        lines.append(f"            n if n >= {arity} => Some(classes::{module}::{fname}(this, __jargs)),")
                    else:
                        if arity in seen_arities:
                            self.stats["overload_same_arity_skipped"] += 1
                            continue
                        seen_arities.add(arity)
                        lines.append(f"            {arity} => Some(classes::{module}::{fname}(this, __jargs)),")
                if fallback:
                    lines.append(f"            _ => Some(classes::{fallback[0]}::{fallback[1]}(this, __jargs)),")
                else:
                    lines.append("            _ => None,")
                lines.append("        },")
        for lid, module, fname in self._lambda_dispatch:
            lines.append(f"        ({rust_str(lid)}, \"call\") => Some(classes::{module}::{fname}(this, __jargs)),")
        lines.append("        _ => None,")
        lines.append("    }")
        lines.append("}")
        lines.append("")
        lines.append("#[unsafe(no_mangle)]")
        lines.append("pub extern \"C\" fn graft_mod_init() -> u32 {")
        lines.append("    jSetDispatch(__graft_dispatch);")
        lines.extend(clinit_calls)
        # Fabric entrypoints
        entry_lines = self._entrypoint_init_lines()
        lines.extend(entry_lines)
        init_handlers, tick_handlers = self._lifecycle_mixin_handlers()
        lines.append("    0")
        lines.append("}")
        lines.append("")
        lines.append("#[unsafe(no_mangle)]")
        lines.append("pub extern \"C\" fn graft_mod_register() {")
        lines.append("    let _ = graft_mod_init();")
        if init_handlers:
            lines.append("    let __mc_init = jClient();")
            for path in init_handlers:
                lines.append(
                    f"    let _ = {path}(__mc_init, "
                    "&[jNull(), jNull(), jNull(), jNull(), jNull(), jNull(), jNull(), jNull()]);"
                )
        lines.append("}")
        lines.append("")
        if tick_handlers:
            lines.append("#[unsafe(no_mangle)]")
            lines.append("pub extern \"C\" fn graft_hook_tick_post() {")
            lines.append("    let __mc_tick = jClient();")
            for path in tick_handlers:
                lines.append(
                    f"    let _ = {path}(__mc_tick, "
                    "&[jNull(), jNull(), jNull(), jNull(), jNull(), jNull(), jNull(), jNull()]);"
                )
            lines.append("}")
            lines.append("")
        lines.append("#[unsafe(no_mangle)]")
        lines.append("pub extern \"C\" fn graft_mod_shutdown() -> u32 { 0 }")
        lines.append("")
        return "\n".join(lines)

    @staticmethod
    def _at_has_return(at_val: Any) -> bool:
        def one(v: Any) -> bool:
            return isinstance(v, dict) and str(v.get("value", "")).upper() == "RETURN"

        if isinstance(at_val, dict):
            return one(at_val)
        if isinstance(at_val, list):
            return any(one(v) for v in at_val)
        return False

    def _lifecycle_mixin_handlers(self) -> tuple[list[str], list[str]]:
        """Wire common Minecraft lifecycle Mixins onto existing Graft hook sites.

        Fabric mods rarely call game code from onInitialize*; they register state
        there and rely on @Inject(Minecraft.<init>, RETURN) / @Inject(Minecraft.tick,
        RETURN).  Graft v0 exposes client.register and client.tick.post directly,
        so route those handlers without introducing a separate bridge mod.
        """
        init_paths: list[str] = []
        tick_paths: list[str] = []
        for e in self.mixin_entries:
            if e.get("kind") != "Inject":
                continue
            target_classes = e.get("target_classes") or []
            simple_targets = {str(x).rsplit(".", 1)[-1] for x in target_classes}
            if "Minecraft" not in simple_targets:
                continue
            if not self._at_has_return(e.get("at")):
                continue
            handler = str(e.get("handler") or "")
            if not handler.startswith("graft_mod::classes::"):
                continue
            path = handler[len("graft_mod::"):]
            method = str(e.get("method") or "")
            if method == "<init>" and path not in init_paths:
                init_paths.append(path)
            elif method == "tick" and path not in tick_paths:
                tick_paths.append(path)
        return init_paths, tick_paths

    def _entrypoint_init_lines(self) -> list[str]:
        out: list[str] = []
        eps = self.fabric_meta.get("entrypoints", {})
        if not isinstance(eps, dict):
            return out
        for kind in ("main", "client", "server"):
            vals = eps.get(kind, [])
            if not isinstance(vals, list):
                continue
            for entry in vals:
                fqcn = entry
                if isinstance(entry, dict):
                    fqcn = entry.get("value") or entry.get("adapter") or ""
                if not isinstance(fqcn, str) or not fqcn:
                    continue
                fqcn = fqcn.split("::", 1)[0]
                if fqcn not in self.classes:
                    continue
                info = self.class_infos.get(fqcn)
                preferred = (
                    "onInitializeClient" if kind == "client"
                    else ("onInitialize" if kind == "main" else "onInitializeServer")
                )
                candidates = [preferred, "onInitializeClient", "onInitialize", "init"]
                method = preferred
                if info:
                    methods = set(info.instance_methods)
                    method = next((m for m in candidates if m in methods), "")
                    if not method:
                        continue
                out.append(f"    let __entry_{len(out)} = jNew({rust_str(fqcn)}, &[]);")
                out.append(f"    let _ = jCall(__entry_{len(out)-1}, {rust_str(method)}, &[]);")
        return out

    def _emit_class(self, gc: GeneratedClass) -> tuple[str, list[str]]:
        self.current_file = gc.rel_file
        info = self.class_infos[gc.fqcn]
        rel_lines = gc.source_lines
        out: list[str] = []
        out.append(f"//! Translated from {gc.rel_file} :: {gc.decl.kind} {gc.fqcn}")
        out.append("#![allow(non_snake_case, unused_variables, unused_mut, dead_code, unused_imports, unused_assignments)]")
        out.append("use crate::java_compat::*;")
        out.append("")
        self.stats["types"] += 1
        if info.is_interface:
            self.stats["interfaces"] += 1
        if info.is_enum:
            self.stats["enums"] += 1

        # class-level annotations
        self._emit_annotations_manual(out, gc, gc.decl.annotations, None)
        for member in gc.decl.members:
            if isinstance(member, FieldDecl):
                self._emit_field_mixin_entries(gc, member)

        # field declarations are represented dynamically; emit metadata comments
        out.append(f"// original: {gc.decl.kind} {gc.decl.name}")
        if gc.decl.extends:
            out.append(f"// extends: {gc.decl.extends[0].text()}")
        for impl in gc.decl.implements:
            out.append(f"// implements: {impl.text()}")
        out.append("")

        dispatch: list[str] = []
        class_key = rust_str(gc.fqcn)

        # static initializer
        out.append("pub fn __clinit__() -> JVal {")
        clinit_ctx = MethodCtx(self, gc, info, unit=gc.unit, rel_file=gc.rel_file,
                               is_static=True, method_name="__clinit__", scopes=[{}])
        for member in gc.decl.members:
            if isinstance(member, FieldDecl) and ("static" in member.modifiers or gc.decl.kind == "interface"):
                for d in member.declarators:
                    if d.init is not None:
                        self.stats["field_inits"] += 1
                        code = self.gen_expr(d.init, clinit_ctx)
                        out.append(f"    jStaticSet({class_key}, {rust_str(d.name)}, {code});")
                        out.extend(self.exception_guard(clinit_ctx, "    "))
        for member in gc.decl.members:
            if isinstance(member, InitBlock) and member.static and member.body:
                body_lines = self.gen_block(member.body, clinit_ctx, "    ")
                out.extend(body_lines)
        out.append("    jNull()")
        out.append("}")
        out.append("")

        # enum constants (public static fields holding tagged objects)
        # __init__ functions: one default plus one per declared constructor
        constructors = [m for m in gc.decl.members if isinstance(m, MethodDecl) and m.is_constructor]
        if not constructors:
            # synthesize default constructor handled below
            pass
        init_defs: list[tuple[Optional[MethodDecl], str]] = []
        if constructors:
            for i, c in enumerate(constructors):
                fname = "__init__" if i == 0 else f"__init____{i}"
                init_defs.append((c, fname))
                self._register_dispatch(gc.fqcn, "<init>", len(c.params), gc.module, fname, any(p.varargs for p in c.params))
        else:
            init_defs.append((None, "__init__"))
            self._register_dispatch(gc.fqcn, "<init>", None, gc.module, "__init__", False)

        for ctor, fname in init_defs:
            out.append(f"pub fn {fname}(this: JVal, __jargs: &[JVal]) -> JVal {{")
            cctx = MethodCtx(self, gc, info, unit=gc.unit, rel_file=gc.rel_file,
                             is_static=False, method_name=fname, scopes=[{}],
                             is_constructor=True)
            if ctor is not None:
                self._bind_params(out, ctor.params, cctx)
            # instance fields init (interface fields are implicitly static final)
            for member in gc.decl.members:
                if isinstance(member, FieldDecl) and "static" not in member.modifiers and gc.decl.kind != "interface":
                    for d in member.declarators:
                        if d.init is not None:
                            self.stats["field_inits"] += 1
                            code = self.gen_expr(d.init, cctx)
                            out.append(f"    jSet(this, {rust_str(d.name)}, {code});")
                            out.extend(self.exception_guard(cctx, "    "))
            for member in gc.decl.members:
                if isinstance(member, InitBlock) and not member.static and member.body:
                    out.extend(self.gen_block(member.body, cctx, "    "))
            if ctor is not None and ctor.body:
                self._predeclare_pattern_vars(out, ctor.body, cctx, "    ")
                out.extend(self.gen_block(ctor.body, cctx, "    "))
            out.append("    this")
            out.append("}")
            out.append("")

        # methods
        method_counts: Counter[str] = Counter()
        for member in gc.decl.members:
            if not isinstance(member, MethodDecl) or member.is_constructor:
                continue
            base = rust_ident(member.name)
            idx = method_counts[base]
            method_counts[base] += 1
            fname = base if idx == 0 else f"{base}__{idx}"
            info.methods.append((member, fname))
            # annotations (Mixin annotations are auto-extracted into graft.mixin.yaml)
            has_mixin_auto = self._emit_method_annotations_manual(out, gc, member, fname)
            if member.body is None:
                # abstract / interface / native / mixin shadow member
                is_native = "native" in member.modifiers
                if is_native:
                    self.add_manual(None, member.line, "native-method",
                                    f"native 方法 {member.name} 需要宿主实现", rel_file=gc.rel_file)
                out.append(f"pub fn {fname}(this: JVal, __jargs: &[JVal]) -> JVal {{")
                if is_native:
                    out.append(f"    // MANUAL[{gc.rel_file}:{member.line}] native 方法需要宿主/JNI 桥接实现")
                    src = self.rel_source_line(gc.rel_file, member.line)
                    if src:
                        out.append(f"//   JAVA: {src}")
                elif has_mixin_auto:
                    out.append(f"    // AUTO mixin member stub: target/at/kind extracted to graft.mixin.yaml")
                else:
                    out.append(f"    // AUTO abstract/interface method stub (no body in Java)")
                out.append("    jNull()")
                out.append("}")
                out.append("")
            else:
                out.append(f"pub fn {fname}(this: JVal, __jargs: &[JVal]) -> JVal {{")
                is_static = "static" in member.modifiers or info.is_interface
                ctx = MethodCtx(self, gc, info, unit=gc.unit, rel_file=gc.rel_file,
                                is_static=is_static, method_name=member.name, scopes=[{}])
                self._bind_params(out, member.params, ctx)
                self._predeclare_pattern_vars(out, member.body, ctx, "    ")
                body_lines = self.gen_block(member.body, ctx, "    ")
                out.extend(body_lines)
                # ensure fallthrough return of JVal
                out.append("    jNull()")
                out.append("}")
                out.append("")
            self._register_dispatch(gc.fqcn, member.name, len(member.params), gc.module, fname,
                                    any(p.varargs for p in member.params))
            self.stats["methods"] += 1

        # lambdas generated while translating this class
        remaining: list[tuple[str, str]] = []
        for (mod_name, body_text) in self._lambda_bodies:
            if mod_name == gc.module:
                out.append(body_text)
            else:
                remaining.append((mod_name, body_text))
        self._lambda_bodies = remaining

        return "\n".join(out) + "\n", dispatch

    def _bind_params(self, out: list[str], params: list[Param], ctx: "MethodCtx") -> None:
        for i, p in enumerate(params):
            rn = rust_ident(p.name)
            ctx.scopes[0][p.name] = "var"
            if p.varargs:
                out.append(f"    let mut {rn} = jArrayFrom(__jargs.get({i}..).unwrap_or(&[]));")
            else:
                out.append(f"    let mut {rn} = __jargs.get({i}).copied().unwrap_or(jNull());")

    def _predeclare_pattern_vars(self, out: list[str], body: Any, ctx: "MethodCtx", indent: str) -> None:
        names: list[str] = []

        def walk(node: Any) -> None:
            if node is None or isinstance(node, (str, int, float, bool, bytes)):
                return
            if isinstance(node, (list, tuple)):
                for x in node:
                    walk(x)
                return
            if isinstance(node, (TypeDecl, MethodDecl, LambdaExpr, Annotation, TypeRef)):
                return
            if isinstance(node, InstanceOfExpr) and node.pattern_var and node.pattern_var != "_":
                if node.pattern_var not in names:
                    names.append(node.pattern_var)
            if isinstance(node, SwitchCase):
                for lab in node.labels:
                    if isinstance(lab, tuple) and len(lab) >= 3 and lab[0] == "pattern":
                        pn = lab[2]
                        if pn and pn != "_" and pn not in names:
                            names.append(pn)
            if is_dataclass(node):
                for f in dc_fields(node):
                    if f.name in ("line", "file", "modifiers", "annotations", "type_params", "type"):
                        continue
                    v = getattr(node, f.name, None)
                    if isinstance(v, (list, tuple)) or is_dataclass(v):
                        walk(v)
        walk(body)
        for n in names:
            existing = ctx.scopes[0].get(n)
            if existing == "capture":
                # A pattern variable inside a lambda shadows an outer local that
                # was captured into __env; give it a real local slot so that
                # `option = __iv` assignments compile instead of writing to an
                # undeclared identifier.
                out.append(f"{indent}let mut {rust_ident(n)} = jGet(__env, {rust_str(n)});")
                ctx.scopes[0][n] = "var"
            elif n not in ctx.scopes[0]:
                out.append(f"{indent}let mut {rust_ident(n)} = jNull();")
                ctx.scopes[0][n] = "var"

    def _register_dispatch(self, fqcn: str, jname: str, arity: Optional[int], module: str,
                           fname: str, varargs: bool) -> None:
        self.dispatch_map.setdefault(fqcn, {}).setdefault(jname, []).append(
            (arity, module, fname, varargs))

    def _mod_id(self) -> str:
        mid = str(self.fabric_meta.get("id", self.source_root.name)).replace("-", "_")
        return re.sub(r"[^a-zA-Z0-9_]", "_", mid) or "translated_mod"

    def _ann_value(self, expr: Any, unit: CompilationUnit, owner_fqcn: Optional[str]) -> Any:
        if expr is None:
            return None
        if isinstance(expr, Annotation):
            d: dict[str, Any] = {"annotation": annotation_name(expr)}
            for k, v in expr.args:
                d[k if k is not None else "value"] = self._ann_value(v, unit, owner_fqcn)
            return d
        if isinstance(expr, ClassLiteralExpr):
            return self.resolve_class_name(expr.type.text(), unit, owner_fqcn)
        if isinstance(expr, ArrayInit):
            return [self._ann_value(v, unit, owner_fqcn) for v in expr.values]
        if isinstance(expr, Literal):
            if expr.kind == "string":
                return expr.value if isinstance(expr.value, str) else str(expr.value)
            if expr.kind == "bool":
                return bool(expr.value)
            if expr.kind == "char":
                return str(expr.value)
            if expr.kind in ("int", "long"):
                raw = (expr.raw or str(expr.value or "0")).replace("_", "").rstrip("lL")
                try:
                    return int(raw, 16) if raw.lower().startswith("0x") else int(raw, 10)
                except Exception:
                    return expr.value
            if expr.kind in ("float", "double"):
                raw = (expr.raw or str(expr.value or "0")).replace("_", "").rstrip("fFdD")
                try:
                    return float(raw)
                except Exception:
                    return expr.value
            return expr.value
        if isinstance(expr, ParenExpr):
            return self._ann_value(expr.expr, unit, owner_fqcn)
        if isinstance(expr, UnaryExpr):
            val = self._ann_value(expr.operand, unit, owner_fqcn)
            if expr.op == "-" and isinstance(val, (int, float)):
                return -val
            return val
        if isinstance(expr, BinaryExpr) and expr.op == "+":
            lit = literal_string(expr)
            if lit is not None:
                return lit
        if isinstance(expr, (Name, FieldAccess)):
            path = expr_path(expr) or ""
            if path.endswith(".class"):
                return self.resolve_class_name(path[:-6], unit, owner_fqcn)
            return path
        return expr_path(expr) or type(expr).__name__

    def _ann_args(self, ann: Annotation, unit: CompilationUnit, owner_fqcn: Optional[str]) -> dict[str, Any]:
        d: dict[str, Any] = {}
        for k, v in ann.args:
            d[k if k is not None else "value"] = self._ann_value(v, unit, owner_fqcn)
        return d

    def _scan_mixin_metadata(self) -> None:
        for fqcn, gc in self.classes.items():
            for ann in gc.decl.annotations:
                if annotation_name(ann) != "Mixin":
                    continue
                targets: list[str] = []
                for key in ("value", "targets"):
                    val = self._ann_value(annotation_arg(ann, key), gc.unit, fqcn)
                    if isinstance(val, list):
                        vals = val
                    elif val is not None:
                        vals = [val]
                    else:
                        vals = []
                    for v in vals:
                        if isinstance(v, str) and v and v not in targets:
                            targets.append(v)
                priority = self._ann_value(annotation_arg(ann, "priority"), gc.unit, fqcn)
                selectors: list[str] = []
                for t in targets:
                    selectors.append(t)
                    simple = t.rsplit(".", 1)[-1].split("$")[-1]
                    if simple and simple not in selectors:
                        selectors.append(simple)
                self.mixin_class_meta[fqcn] = {
                    "target_classes": targets,
                    "selectors": selectors,
                    "priority": priority,
                }

    def _mixin_owner_meta(self, gc: GeneratedClass) -> dict[str, Any]:
        meta = self.mixin_class_meta.get(gc.fqcn)
        if meta is None:
            # Anonymous classes / nested targets may inherit their outer class mimix target.
            cur = gc.fqcn
            while "$" in cur:
                cur = cur.rsplit("$", 1)[0]
                if cur in self.mixin_class_meta:
                    meta = self.mixin_class_meta[cur]
                    break
        return meta or {"target_classes": [], "selectors": [], "priority": None}

    def _next_mixin_id(self, prefix: str) -> str:
        self.mixin_seq += 1
        safe = re.sub(r"[^a-zA-Z0-9_.]", "_", prefix)
        return f"{self._mod_id()}.mixin.{safe}.{self.mixin_seq}"

    def _add_mixin_entry(self, entry: dict[str, Any]) -> None:
        self.mixin_entries.append(entry)
        self.stats["mixin_annotations_auto"] += 1

    @staticmethod
    def _parse_method_spec(spec: str) -> tuple[str, Optional[str]]:
        spec = spec.strip()
        if "(" in spec:
            name, rest = spec.split("(", 1)
            return name.strip(), "(" + rest.strip()
        return spec, None

    def _mixin_entry_common(self, gc: GeneratedClass, ann: Annotation, short: str) -> dict[str, Any]:
        meta = self._mixin_owner_meta(gc)
        return {
            "class": gc.fqcn,
            "target_classes": list(meta.get("target_classes", [])),
            "target_selectors": list(meta.get("selectors", [])),
            "priority": meta.get("priority"),
            "annotation": short,
            "source": f"{gc.rel_file}:{ann.line}",
            "status": "auto-extracted",
        }

    def _emit_annotations_manual(self, out: list[str], gc: GeneratedClass, anns: list[Annotation],
                                 method: Optional[MethodDecl]) -> None:
        for ann in anns:
            if annotation_name(ann) != "Mixin":
                continue
            meta = self.mixin_class_meta.get(gc.fqcn, self._mixin_owner_meta(gc))
            entry = {
                "id": self._next_mixin_id(f"{gc.fqcn.split('.')[-1]}.class"),
                "kind": "Mixin",
                "class": gc.fqcn,
                "target_classes": list(meta.get("target_classes", [])),
                "target_selectors": list(meta.get("selectors", [])),
                "priority": meta.get("priority"),
                "source": f"{gc.rel_file}:{ann.line}",
                "annotation": ann.raw,
                "status": "auto-extracted",
            }
            self._add_mixin_entry(entry)

    def _emit_field_mixin_entries(self, gc: GeneratedClass, field: FieldDecl) -> None:
        for ann in field.annotations:
            short = annotation_name(ann)
            if short not in MANUAL_MIXIN_ANNOTATIONS:
                continue
            args = self._ann_args(ann, gc.unit, gc.fqcn)
            kind = MIXIN_KIND_MAP.get(short, short)
            field_names = [d.name for d in field.declarators]
            for fname in field_names:
                entry = {"id": self._next_mixin_id(f"{gc.decl.name.split('$')[0]}.{fname}"), "kind": kind}
                entry.update(self._mixin_entry_common(gc, ann, short))
                entry.update({
                    "field": fname,
                    "descriptor": java_desc_type(field.type),
                    "target_field": args.get("value") or args.get("field") or fname,
                    "handler": None,
                    "options": args,
                })
                self._add_mixin_entry(entry)

    def _emit_method_annotations_manual(self, out: list[str], gc: GeneratedClass, m: MethodDecl,
                                        fname: Optional[str] = None) -> bool:
        auto = False
        owner_meta = self._mixin_owner_meta(gc)
        for ann in m.annotations:
            short = annotation_name(ann)
            if short not in MANUAL_MIXIN_ANNOTATIONS:
                continue
            auto = True
            args = self._ann_args(ann, gc.unit, gc.fqcn)
            kind = MIXIN_KIND_MAP.get(short, short)
            method_val = args.get("method")
            if isinstance(method_val, list):
                specs = [str(x) for x in method_val]
            elif isinstance(method_val, str) and method_val:
                specs = [method_val]
            else:
                specs = []
            if not specs:
                if short in ("Shadow", "Accessor", "Invoker", "Unique"):
                    specs = [m.name]
                else:
                    specs = [m.name + java_method_desc(m)]
            at_expr = annotation_arg(ann, "at")
            at_val = self._ann_value(at_expr, gc.unit, gc.fqcn) if at_expr is not None else None
            if isinstance(at_val, dict):
                at_val = {k: v for k, v in at_val.items() if k != "annotation"}
            for spec in specs:
                mname, desc = self._parse_method_spec(spec)
                if desc is None and (not spec.startswith(m.name) or "(" not in spec):
                    # Shadow/Accessor/Invoker omit descriptors; synthesize from the Java method.
                    desc = java_method_desc(m)
                entry = {"id": self._next_mixin_id(f"{gc.decl.name.split('$')[0]}.{m.name}.{mname}"), "kind": kind}
                entry.update(self._mixin_entry_common(gc, ann, short))
                entry.update({
                    "method": mname,
                    "descriptor": desc,
                    "target_selectors": [f"{s}::{mname}" for s in owner_meta.get("selectors", [])] or [mname],
                    "at": at_val,
                    "handler": f"graft_mod::classes::{gc.module}::{fname}" if fname else f"graft_mod::classes::{gc.module}::{rust_ident(m.name)}",
                    "options": {k: v for k, v in args.items() if k not in ("method", "at")},
                })
                if short in ("Shadow", "Accessor", "Invoker", "Unique"):
                    if short == "Accessor":
                        entry["target_field"] = args.get("value") or entry["options"].get("value") or m.name
                    if short == "Invoker":
                        entry["target_method"] = args.get("value") or m.name
                self._add_mixin_entry(entry)
            if short == "Overwrite":
                reason = "@Overwrite 默认拒绝，需在 graft.mixin.yaml 中显式确认替换函数体"
                out.append(f"// MANUAL[{gc.rel_file}:{ann.line}] {reason}")
                src = self.rel_source_line(gc.rel_file, ann.line)
                if src:
                    out.append(f"//   JAVA: {src}")
                self.add_manual(None, ann.line, "mixin-Overwrite", f"@{short} on {m.name}: {ann.raw[:160]}",
                                rel_file=gc.rel_file)
        return auto

    # ------------------------------------------------------------------ statements
    def gen_block(self, block: Optional[BlockStmt], ctx: "MethodCtx", indent: str) -> list[str]:
        if block is None:
            return []
        out: list[str] = []
        ctx.push_scope({})
        for stmt in block.stmts:
            out.extend(self.gen_stmt(stmt, ctx, indent))
        ctx.pop_scope()
        return out

    def exception_guard(self, ctx: "MethodCtx", indent: str) -> list[str]:
        if ctx.try_labels:
            return [f"{indent}if jExceptionPending() {{ break {ctx.try_labels[-1]}; }}"]
        return [f"{indent}if jExceptionPending() {{ return jNull(); }}"]

    def gen_stmt(self, stmt: Stmt, ctx: "MethodCtx", indent: str) -> list[str]:
        self.stats["statements"] += 1
        if isinstance(stmt, EmptyStmt):
            return []
        out = self._gen_stmt_inner(stmt, ctx, indent)
        if isinstance(stmt, (ReturnStmt, BreakStmt, ContinueStmt, ThrowStmt)):
            return out
        out.extend(self.exception_guard(ctx, indent))
        return out

    def _gen_stmt_inner(self, stmt: Stmt, ctx: "MethodCtx", indent: str) -> list[str]:
        if isinstance(stmt, EmptyStmt):
            return []
        if isinstance(stmt, BlockStmt):
            out = [f"{indent}{{"]
            out.extend(self.gen_block(stmt, ctx, indent + "    "))
            out.append(f"{indent}}}")
            return out
        if isinstance(stmt, LocalVarDecl):
            out: list[str] = []
            # local class/record declarations are not handled here
            for d in stmt.declarators:
                self.stats["local_vars"] += 1
                rn = rust_ident(d.name)
                if d.init is not None:
                    code = self.gen_expr(d.init, ctx)
                elif stmt.type.dims > 0 or d.dims > 0:
                    code = "jArrayNew(jInt(0))"
                else:
                    code = "jNull()"
                out.append(f"{indent}let mut {rn} = {code};")
                ctx.declare_local(d.name)
            return out
        if isinstance(stmt, ExprStmt):
            return [f"{indent}{self.gen_expr(stmt.expr, ctx)};"]
        if isinstance(stmt, IfStmt):
            condv = ctx.new_temp("cond")
            out = [f"{indent}let {condv} = {self.gen_expr(stmt.cond, ctx)};"]
            out.extend(self.exception_guard(ctx, indent))
            out.append(f"{indent}if jTruthy({condv}) {{")
            out.extend(self._stmt_branch(stmt.then_branch, ctx, indent + "    "))
            if stmt.else_branch is not None:
                out.append(f"{indent}}} else {{")
                out.extend(self._stmt_branch(stmt.else_branch, ctx, indent + "    "))
                out.append(f"{indent}}}")
            else:
                out.append(f"{indent}}}")
            return out
        if isinstance(stmt, WhileStmt):
            lbl = ctx.new_label("while")
            jlbl = ctx.consume_pending_label()
            condv = ctx.new_temp("cond")
            out = [f"{indent}{lbl}: loop {{"]
            ctx.push_breakable("loop", lbl, jlbl)
            out.append(f"{indent}    let {condv} = {self.gen_expr(stmt.cond, ctx)};")
            out.extend(self.exception_guard(ctx, indent + "    "))
            out.append(f"{indent}    if !jTruthy({condv}) {{ break {lbl}; }}")
            out.extend(self._stmt_branch(stmt.body, ctx, indent + "    "))
            ctx.pop_breakable()
            out.append(f"{indent}}}")
            return out
        if isinstance(stmt, DoWhileStmt):
            lbl = ctx.new_label("do")
            jlbl = ctx.consume_pending_label()
            condv = ctx.new_temp("cond")
            out = [f"{indent}{lbl}: loop {{"]
            ctx.push_breakable("loop", lbl, jlbl)
            out.extend(self._stmt_branch(stmt.body, ctx, indent + "    "))
            ctx.pop_breakable()
            out.append(f"{indent}    let {condv} = {self.gen_expr(stmt.cond, ctx)};")
            out.extend(self.exception_guard(ctx, indent + "    "))
            out.append(f"{indent}    if !jTruthy({condv}) {{ break {lbl}; }}")
            out.append(f"{indent}}}")
            return out
        if isinstance(stmt, ForStmt):
            return self.gen_for(stmt, ctx, indent)
        if isinstance(stmt, ForEachStmt):
            return self.gen_foreach(stmt, ctx, indent)
        if isinstance(stmt, SwitchStmt):
            return self.gen_switch(stmt, ctx, indent, is_expr=False)
        if isinstance(stmt, ReturnStmt):
            val = "jNull()" if stmt.value is None else self.gen_expr(stmt.value, ctx)
            if ctx.finalizers:
                tmp = ctx.new_temp("ret")
                out = [f"{indent}let {tmp} = {val};"]
                saved_try = list(ctx.try_labels)
                saved_fin = list(ctx.finalizers)
                for try_lbl, fin_block in reversed(saved_fin):
                    if try_lbl in ctx.try_labels:
                        idx = len(ctx.try_labels) - 1 - ctx.try_labels[::-1].index(try_lbl)
                        ctx.try_labels = ctx.try_labels[:idx]
                    if ctx.finalizers and ctx.finalizers[-1][0] == try_lbl:
                        ctx.finalizers.pop()
                    out.extend(self.gen_block(fin_block, ctx, indent))
                ctx.try_labels[:] = saved_try
                ctx.finalizers[:] = saved_fin
                out.append(f"{indent}return {tmp};")
                return out
            return [f"{indent}return {val};"]
        if isinstance(stmt, ThrowStmt):
            self.stats["throws_auto"] += 1
            val = self.gen_expr(stmt.value, ctx)
            out = [f"{indent}jThrow({val});"]
            out.extend(self.exception_guard(ctx, indent))
            return out
        if isinstance(stmt, BreakStmt):
            entry = ctx.find_breakable(stmt.label, for_continue=False)
            if entry:
                return [f"{indent}break {entry};"]
            out = self.manual_comment(ctx, stmt.line, "break-label",
                                      f"无法解析 break {stmt.label or ''} 目标", indent)
            out.append(f"{indent}return jNull();")
            return out
        if isinstance(stmt, ContinueStmt):
            entry = ctx.find_breakable(stmt.label, for_continue=True)
            if entry:
                return [f"{indent}continue {entry};"]
            out = self.manual_comment(ctx, stmt.line, "continue-label",
                                      f"无法解析 continue {stmt.label or ''} 目标", indent)
            out.append(f"{indent}return jNull();")
            return out
        if isinstance(stmt, YieldStmt):
            if ctx.active_yield_var is not None:
                val = "jNull()" if stmt.value is None else self.gen_expr(stmt.value, ctx)
                return [f"{indent}{ctx.active_yield_var} = {val};", f"{indent}break {ctx.active_switch_label};"]
            out = self.manual_comment(ctx, stmt.line, "yield", "yield 出现在 switch 表达式之外", indent)
            return out
        if isinstance(stmt, TryStmt):
            return self.gen_try(stmt, ctx, indent)
        if isinstance(stmt, SynchronizedStmt):
            out = [f"{indent}{{ // synchronized: single-threaded Graft host; lock object evaluated below"]
            out.append(f"{indent}    let _ = {self.gen_expr(stmt.expr, ctx)};")
            if stmt.body:
                out.extend(self.gen_block(stmt.body, ctx, indent + "    "))
            out.append(f"{indent}}}")
            return out
        if isinstance(stmt, AssertStmt):
            # Keep side effects of condition/message, no runtime assertion abort.
            out = [f"{indent}let _ = {self.gen_expr(stmt.cond, ctx)};"]
            if stmt.message is not None:
                out.append(f"{indent}let _ = {self.gen_expr(stmt.message, ctx)};")
            return out
        if isinstance(stmt, LabeledStmt):
            if isinstance(stmt.body, (ForStmt, WhileStmt, DoWhileStmt, ForEachStmt)):
                ctx.pending_java_label = stmt.label
                res = self.gen_stmt(stmt.body, ctx, indent)
                ctx.pending_java_label = None
                return res
            lbl = ctx.new_label("block")
            out = [f"{indent}{lbl}: {{"]
            ctx.push_breakable("block", lbl, stmt.label)
            out.extend(self._stmt_branch(stmt.body, ctx, indent + "    "))
            ctx.pop_breakable()
            out.append(f"{indent}}}")
            return out
        if isinstance(stmt, LocalTypeStmt):
            if stmt.decl and hasattr(stmt.decl, "_fqcn") and stmt.decl._fqcn in self.classes:
                return [f"{indent}// local type {stmt.decl._fqcn} emitted as module"]
            out = self.manual_comment(ctx, stmt.line, "local-type",
                                      "局部类/记录声明需人工提升为模块级类型", indent)
            return out
        out = self.manual_comment(ctx, stmt.line, "unsupported-stmt",
                                  f"未支持的语句节点 {type(stmt).__name__}", indent)
        return out

    def gen_try(self, stmt: TryStmt, ctx: "MethodCtx", indent: str) -> list[str]:
        """Lower Java try/catch/finally/try-with-resources onto the runtime exception slot.

        A labeled block models the protected body: every generated statement checks
        `jExceptionPending()` and breaks to `catch`; catch clauses consume and match
        the exception; finally temporarily moves the pending exception out so its
        body always runs, then restores or overrides it.
        """
        self.stats["try_auto"] += 1
        out: list[str] = []
        lbl = ctx.new_label("try")
        close_vars: list[str] = []
        ctx.push_scope({})
        # Resources are evaluated before entering the protected block and closed in finally.
        for res in stmt.resources:
            if isinstance(res, LocalVarDecl):
                out.extend(self.gen_stmt(res, ctx, indent))
                for d in res.declarators:
                    close_vars.append(rust_ident(d.name))
            else:
                tmp = ctx.new_temp("res")
                out.append(f"{indent}let {tmp} = {self.gen_expr(res, ctx)};")
                out.extend(self.exception_guard(ctx, indent))
        out.append(f"{indent}jClearException();")
        out.append(f"{indent}{lbl}: {{")
        ctx.try_labels.append(lbl)
        if stmt.finally_body is not None:
            ctx.finalizers.append((lbl, stmt.finally_body))
        if stmt.body:
            out.extend(self.gen_block(stmt.body, ctx, indent + "    "))
        if stmt.finally_body is not None:
            ctx.finalizers.pop()
        ctx.try_labels.pop()
        out.append(f"{indent}}}")

        # Catch chain.
        if stmt.catches:
            out.append(f"{indent}if jExceptionPending() {{")
            out.append(f"{indent}    let __exc = jTakeException();")
            for ci, (types, cname, cb) in enumerate(stmt.catches):
                cond = " || ".join(f"jTruthy(jExceptionMatches(__exc, {rust_str(t.text())}))" for t in types)
                kw = "if" if ci == 0 else "else if"
                out.append(f"{indent}    {kw} {cond} {{")
                clbl = ctx.new_label("catch")
                out.append(f"{indent}        {clbl}: {{")
                ctx.push_scope({cname: "var"})
                out.append(f"{indent}            let mut {rust_ident(cname)} = __exc;")
                ctx.try_labels.append(clbl)
                if stmt.finally_body is not None:
                    ctx.finalizers.append((clbl, stmt.finally_body))
                out.extend(self.gen_block(cb, ctx, indent + "            "))
                if stmt.finally_body is not None:
                    ctx.finalizers.pop()
                ctx.try_labels.pop()
                ctx.pop_scope()
                out.append(f"{indent}        }}")
                out.append(f"{indent}    }}")
            out.append(f"{indent}    else {{ jSetException(__exc); }}")
            out.append(f"{indent}}}")

        # Explicit finally and/or try-with-resources implicit close.
        if stmt.finally_body is not None or close_vars:
            out.append(f"{indent}let __pending_before_finally = jTakeException();")
            for rv in reversed(close_vars):
                out.append(f"{indent}if !jTruthy(jIsNull({rv})) {{ let _ = jCall({rv}, \"close\", &[]); }}")
            if close_vars:
                out.append(f"{indent}let __pending_close = jTakeException();")
            else:
                out.append(f"{indent}let __pending_close = jNull();")
            if stmt.finally_body is not None:
                out.extend(self.gen_block(stmt.finally_body, ctx, indent))
            out.append(f"{indent}let __fin_exc = jTakeException();")
            out.append(f"{indent}if !jTruthy(jIsNull(__fin_exc)) {{ jSetException(__fin_exc); }}")
            out.append(f"{indent}else if !jTruthy(jIsNull(__pending_close)) {{ jSetException(__pending_close); }}")
            out.append(f"{indent}else {{ jSetException(__pending_before_finally); }}")
        ctx.pop_scope()
        return out

    def _stmt_branch(self, stmt: Any, ctx: "MethodCtx", indent: str) -> list[str]:
        if isinstance(stmt, BlockStmt):
            return self.gen_block(stmt, ctx, indent)
        ctx.push_scope({})
        out = self.gen_stmt(stmt, ctx, indent)
        ctx.pop_scope()
        return out

    def gen_for(self, stmt: ForStmt, ctx: "MethodCtx", indent: str) -> list[str]:
        out: list[str] = []
        ctx.push_scope({})
        if stmt.init is not None:
            if isinstance(stmt.init, LocalVarDecl):
                out.extend(self.gen_stmt(stmt.init, ctx, indent))
            elif isinstance(stmt.init, list):
                for e in stmt.init:
                    out.append(f"{indent}let _ = {self.gen_expr(e, ctx)};")
            else:
                out.append(f"{indent}let _ = {self.gen_expr(stmt.init, ctx)};")
        lbl = ctx.new_label("for")
        jlbl = ctx.consume_pending_label()
        out.append(f"{indent}let mut __first_{lbl[1:]} = true;")
        out.append(f"{indent}{lbl}: loop {{")
        if stmt.update:
            upd = " ".join(f"let _ = {self.gen_expr(u, ctx)};" for u in stmt.update)
            out.append(f"{indent}    if !__first_{lbl[1:]} {{ {upd} }}")
            # exception guard after update expressions (only meaningful when updates ran)
            if ctx.try_labels:
                out.append(f"{indent}    if !__first_{lbl[1:]} && jExceptionPending() {{ break {ctx.try_labels[-1]}; }}")
            else:
                out.append(f"{indent}    if !__first_{lbl[1:]} && jExceptionPending() {{ return jNull(); }}")
            out.append(f"{indent}    __first_{lbl[1:]} = false;")
        else:
            out.append(f"{indent}    __first_{lbl[1:]} = false;")
        if stmt.cond is not None:
            condv = ctx.new_temp("cond")
            out.append(f"{indent}    let {condv} = {self.gen_expr(stmt.cond, ctx)};")
            out.extend(self.exception_guard(ctx, indent + "    "))
            out.append(f"{indent}    if !jTruthy({condv}) {{ break {lbl}; }}")
        ctx.push_breakable("loop", lbl, jlbl)
        out.extend(self._stmt_branch(stmt.body, ctx, indent + "    "))
        ctx.pop_breakable()
        out.append(f"{indent}}}")
        ctx.pop_scope()
        return out

    def gen_foreach(self, stmt: ForEachStmt, ctx: "MethodCtx", indent: str) -> list[str]:
        out: list[str] = []
        ctx.push_scope({})
        it = self.gen_expr(stmt.iterable, ctx)
        lbl = ctx.new_label("for_each")
        jlbl = ctx.consume_pending_label()
        itv = f"__iter_{lbl[1:]}"
        idx = f"__idx_{lbl[1:]}"
        rn = rust_ident(stmt.name)
        out.append(f"{indent}let {itv} = {it};")
        out.extend(self.exception_guard(ctx, indent))
        out.append(f"{indent}let mut {idx} = 0i32;")
        out.append(f"{indent}{lbl}: loop {{")
        out.append(f"{indent}    if ({idx} as i64) >= jIntValue(jIterLen({itv})) {{ break {lbl}; }}")
        out.append(f"{indent}    let mut {rn} = jIterGet({itv}, jInt({idx}));")
        out.append(f"{indent}    {idx} += 1;")
        ctx.declare_local(stmt.name, target_scope=ctx.current_scope)
        ctx.push_breakable("loop", lbl, jlbl)
        out.extend(self._stmt_branch(stmt.body, ctx, indent + "    "))
        ctx.pop_breakable()
        out.append(f"{indent}}}")
        ctx.pop_scope()
        return out

    def gen_switch(self, stmt: Any, ctx: "MethodCtx", indent: str, is_expr: bool) -> list[str]:
        s_expr = self.gen_expr(stmt.expr, ctx)
        lbl = ctx.new_label("sw")
        swv = f"__sw_{lbl[1:]}"
        out = [f"{indent}let {swv} = {s_expr};"]
        out.extend(self.exception_guard(ctx, indent))
        if is_expr:
            out.append(f"{indent}let mut __yield_{lbl[1:]} = jNull();")
        out.append(f"{indent}{lbl}: {{")
        out.append(f"{indent}    let mut __matched = false;")
        old_yield = ctx.active_yield_var
        old_sw = ctx.active_switch_label
        if is_expr:
            ctx.active_yield_var = f"__yield_{lbl[1:]}"
            ctx.active_switch_label = lbl
        ctx.push_breakable("switch", lbl, None)
        for case in stmt.cases:
            cond_str = self._case_condition(case, swv, ctx)
            out.append(f"{indent}    if __matched || {cond_str} {{")
            out.append(f"{indent}        __matched = true;")
            # Java 21 pattern switch: bind pattern variable before entering case body.
            for lab in case.labels:
                if isinstance(lab, tuple) and len(lab) >= 3 and lab[0] == "pattern":
                    pname = lab[2]
                    if pname and pname != "_":
                        out.append(f"{indent}        {rust_ident(pname)} = {swv};")
            if case.guard is not None:
                gcond = ctx.new_temp("guard")
                out.append(f"{indent}        let {gcond} = {self.gen_expr(case.guard, ctx)};")
                out.extend(self.exception_guard(ctx, indent + "        "))
                out.append(f"{indent}        if jTruthy({gcond}) {{")
            ctx.push_scope({})
            stmts = case.stmts
            # arrow expression case in switch expression auto-yields
            if is_expr and case.arrow and len(stmts) == 1 and isinstance(stmts[0], ExprStmt):
                out.append(f"{indent}        __yield_{lbl[1:]} = {self.gen_expr(stmts[0].expr, ctx)};")
                out.append(f"{indent}        break {lbl};")
            else:
                for s in stmts:
                    out.extend(self.gen_stmt(s, ctx, indent + "        "))
                if case.arrow:
                    if not (stmts and isinstance(stmts[-1], (ReturnStmt, BreakStmt, ThrowStmt))):
                        out.append(f"{indent}        break {lbl};")
            ctx.pop_scope()
            if case.guard is not None:
                out.append(f"{indent}        }} else {{ __matched = false; }}")
            out.append(f"{indent}    }}")
        ctx.pop_breakable()
        ctx.active_yield_var = old_yield
        ctx.active_switch_label = old_sw
        out.append(f"{indent}}}")
        if is_expr:
            out.append(f"{indent}__yield_{lbl[1:]}")
        return out

    def _case_condition(self, case: SwitchCase, swv: str, ctx: "MethodCtx") -> str:
        if any(l is None for l in case.labels):
            return "true"
        conds = []
        for lab in case.labels:
            if isinstance(lab, tuple) and lab and lab[0] == "pattern":
                _, typ, _name = lab
                conds.append(f"jTruthy(jInstanceOf({swv}, {rust_str(typ.text())}))")
            else:
                conds.append(f"jCaseEq({swv}, {self.gen_expr(lab, ctx)})")
        return " || ".join(conds) if conds else "true"

    # ------------------------------------------------------------------ expressions
    def gen_expr(self, expr: Any, ctx: "MethodCtx") -> str:
        self.stats["expressions"] += 1
        if expr is None:
            return "jNull()"
        if isinstance(expr, ParenExpr):
            return f"({self.gen_expr(expr.expr, ctx)})"
        if isinstance(expr, Literal):
            return self._gen_literal(expr)
        if isinstance(expr, Name):
            return self._gen_name(expr, ctx)
        if isinstance(expr, ThisExpr):
            return ctx.qualified_this_expr(expr.qualifier)
        if isinstance(expr, SuperExpr):
            return ctx.qualified_this_expr(expr.qualifier)
        if isinstance(expr, FieldAccess):
            return self._gen_field_access(expr, ctx)
        if isinstance(expr, ArrayAccess):
            return f"jArrayGet({self.gen_expr(expr.target, ctx)}, {self.gen_expr(expr.index, ctx)})"
        if isinstance(expr, CallExpr):
            return self._gen_call(expr, ctx)
        if isinstance(expr, NewExpr):
            return self._gen_new(expr, ctx)
        if isinstance(expr, NewArrayExpr):
            if expr.init is not None:
                return f"jArrayFrom(&[{', '.join(self.gen_expr(v, ctx) for v in expr.init.values)}])"
            dim = "jInt(0)"
            if expr.dims and expr.dims[0] is not None:
                dim = self.gen_expr(expr.dims[0], ctx)
            return f"jArrayNew({dim})"
        if isinstance(expr, ArrayInit):
            return f"jArrayFrom(&[{', '.join(self.gen_expr(v, ctx) for v in expr.values)}])"
        if isinstance(expr, LambdaExpr):
            return self._gen_lambda(expr, ctx)
        if isinstance(expr, MethodRefExpr):
            tgt = expr_path(expr.target)
            if tgt is None:
                if isinstance(expr.target, ThisExpr):
                    tgt = "__this__"
                elif isinstance(expr.target, SuperExpr):
                    tgt = ctx.info.fqcn if ctx.info else ""
                else:
                    tgt = "__expr__"
            else:
                tgt = self.resolve_class_name(tgt, ctx.unit, ctx.info.fqcn)
                # if tgt is a local variable receiver, keep path
            if tgt.endswith("[]"):
                tgt = tgt[:-2]
            return f"jMethodRef({rust_str(tgt)}, {rust_str(expr.name)})"
        if isinstance(expr, UnaryExpr):
            return self._gen_unary(expr, ctx)
        if isinstance(expr, BinaryExpr):
            return self._gen_binary(expr, ctx)
        if isinstance(expr, AssignExpr):
            return self._gen_assign(expr, ctx)
        if isinstance(expr, TernaryExpr):
            c = self.gen_expr(expr.cond, ctx)
            a = self.gen_expr(expr.then_expr, ctx)
            b = self.gen_expr(expr.else_expr, ctx)
            return f"(if jTruthy({c}) {{ {a} }} else {{ {b} }})"
        if isinstance(expr, CastExpr):
            return f"jCast({self.gen_expr(expr.expr, ctx)}, {rust_str(expr.type.text())})"
        if isinstance(expr, InstanceOfExpr):
            val = self.gen_expr(expr.expr, ctx)
            ty = rust_str(expr.type.text())
            pv = expr.pattern_var
            if pv and pv != "_":
                rn = rust_ident(pv)
                return (f"{{ let __iv = {val}; let __ok = jTruthy(jInstanceOf(__iv, {ty})); "
                        f"if __ok {{ {rn} = __iv; }} jBool(__ok) }}")
            return f"jInstanceOf({val}, {ty})"
        if isinstance(expr, ClassLiteralExpr):
            return f"jClass({rust_str(self.resolve_class_name(expr.type.text(), ctx.unit, ctx.info.fqcn))})"
        if isinstance(expr, SwitchExpr):
            lines = self.gen_switch(expr, ctx, "", is_expr=True)
            # preserve newlines so // MANUAL comments cannot swallow the closing brace
            return "{\n" + "\n".join(lines) + "\n}"
        if hasattr(expr, "expr") and type(expr).__name__ == "TypeArgsExpr":
            return self.gen_expr(expr.expr, ctx)
        self.add_manual(ctx, getattr(expr, "line", 0), "unsupported-expr",
                        f"未支持的表达式节点 {type(expr).__name__}")
        return "jNull()"

    def _gen_literal(self, lit: Literal) -> str:
        if lit.kind == "null":
            return "jNull()"
        if lit.kind == "bool":
            return f"jBool({'true' if lit.value else 'false'})"
        if lit.kind == "string":
            return f"jStr({rust_str(lit.value if isinstance(lit.value, str) else str(lit.value))})"
        if lit.kind == "char":
            ch = lit.value if isinstance(lit.value, str) else "?"
            code = ord(ch) if ch else 0
            return f"jChar({code})"
        raw = lit.raw or str(lit.value or "0")
        clean = raw.replace("_", "")
        lower = clean.lower()
        try:
            if lower.startswith("0x"):
                val = int(clean.rstrip("lLfFdD"), 16)
            elif lower.startswith("0b"):
                val = int(clean.rstrip("lLfFdD"), 2)
            elif any(c in clean for c in ".eE") or lower.endswith(("f", "d")):
                num = float(clean.rstrip("fFdD"))
                if lower.endswith("f") or lit.kind == "float":
                    return f"jFloat({num!r}f32)"
                return f"jDouble({num!r}f64)"
            else:
                val = int(clean.rstrip("lL"), 10)
        except Exception:
            val = 0
        if lit.kind == "long" or lower.endswith("l") or abs(val) > 0x7FFFFFFF:
            if val >= 0x8000000000000000:
                val -= 0x10000000000000000
            return f"jLong({val}i64)"
        return f"jInt({val}i32)"

    def _lookup_field_owner(self, fqcn: str, unit: CompilationUnit, name: str) -> Optional[tuple[str, Any]]:
        """Resolve a field on the class, its superclass chain, or enclosing classes."""
        visited: set[str] = set()

        def chain(start: str) -> Optional[tuple[str, Any]]:
            cur = start
            while cur and cur not in visited:
                visited.add(cur)
                info = self.class_infos.get(cur)
                if not info:
                    return None
                if name in info.fields:
                    return cur, info.fields[name]
                if info.superclass:
                    sup = self.resolve_class_name(info.superclass, unit, cur)
                    if sup in self.class_infos:
                        cur = sup
                        continue
                return None

        hit = chain(fqcn)
        if hit:
            return hit
        # anonymous / nested classes use `$` segments before dot package segments
        cur = fqcn
        while "$" in cur:
            cur = cur.rsplit("$", 1)[0]
            visited.discard(cur)
            hit = chain(cur)
            if hit:
                return hit
        parts = fqcn.split(".")
        for i in range(len(parts) - 1, 0, -1):
            parent = ".".join(parts[:i])
            hit = chain(parent)
            if hit:
                return hit
        return None

    def _gen_name(self, expr: Name, ctx: "MethodCtx") -> str:
        name = expr.name
        if name == "this":
            return ctx.this_expr()
        if name == "super":
            return ctx.this_expr()
        bound = ctx.lookup(name)
        if bound:
            kind, data = bound
            if kind == "capture":
                return f"jGet(__env, {rust_str(data)})"
            if kind == "this_capture":
                return "jGet(__env, \"__this__\")"
            if kind == "var":
                return rust_ident(name)
        # current class enum constants / fields (shadow outer captures)
        if ctx.info:
            if name in ctx.info.enum_constants:
                return f"jStaticGet({rust_str(ctx.info.fqcn)}, {rust_str(name)})"
            if name in ctx.info.fields:
                if name in ctx.info.static_fields or ctx.is_static:
                    return f"jStaticGet({rust_str(ctx.info.fqcn)}, {rust_str(name)})"
                return f"jGet({ctx.this_expr()}, {rust_str(name)})"
        if bound and bound[0] == "anon_capture":
            return f"jGet({ctx.this_expr()}, {rust_str('__cap_' + name)})"
        if ctx.info:
            enc = self._lookup_field_owner(ctx.info.fqcn, ctx.unit, name)
            if enc:
                owner, fdecl = enc
                owner_info = self.class_infos.get(owner)
                if (owner_info and name in owner_info.static_fields) or ctx.is_static:
                    return f"jStaticGet({rust_str(owner)}, {rust_str(name)})"
                obj = ctx.this_expr()
                if owner != ctx.info.fqcn:
                    obj = ctx.outer_this_expr()
                return f"jGet({obj}, {rust_str(name)})"
        if name in ctx.static_imports and "." in ctx.static_imports[name]:
            owner, member = ctx.static_imports[name].rsplit(".", 1)
            resolved_owner = self.resolve_class_name(owner, ctx.unit, ctx.info.fqcn if ctx.info else None)
            return f"jStaticGet({rust_str(resolved_owner)}, {rust_str(member)})"
        resolved = self.resolve_class_name(name, ctx.unit, ctx.info.fqcn if ctx.info else None)
        if resolved in self.classes or name[:1].isupper():
            return f"jClass({rust_str(resolved)})"
        if ctx.has_this():
            obj = ctx.outer_this_expr() if ctx.anon_owner_fqcn and ctx.anon_outer_this else ctx.this_expr()
            return f"jGet({obj}, {rust_str(name)})"
        return f"jName({rust_str(name)})"

    def _gen_field_access(self, expr: FieldAccess, ctx: "MethodCtx") -> str:
        if expr.name == "length":
            return f"jLength({self.gen_expr(expr.target, ctx)})"
        if self.is_class_like(expr.target, ctx):
            path = expr_path(expr.target) or ""
            qual = self.resolve_class_name(path, ctx.unit, ctx.info.fqcn if ctx.info else None)
            # static field on nested class path: if qual isn't a known class but prefix is
            if qual not in self.classes:
                # try splitting last segment as field of nested class
                pass
            return f"jStaticGet({rust_str(qual)}, {rust_str(expr.name)})"
        return f"jGet({self.gen_expr(expr.target, ctx)}, {rust_str(expr.name)})"

    def _gen_binary(self, expr: BinaryExpr, ctx: "MethodCtx") -> str:
        op = expr.op
        if op == "&&":
            return f"jBool(jTruthy({self.gen_expr(expr.left, ctx)}) && jTruthy({self.gen_expr(expr.right, ctx)}))"
        if op == "||":
            return f"jBool(jTruthy({self.gen_expr(expr.left, ctx)}) || jTruthy({self.gen_expr(expr.right, ctx)}))"
        l = self.gen_expr(expr.left, ctx)
        r = self.gen_expr(expr.right, ctx)
        fn = {
            "+": "jAdd", "-": "jSub", "*": "jMul", "/": "jDiv", "%": "jRem",
            "==": "jEq", "!=": "jNe", "<": "jLt", "<=": "jLe", ">": "jGt", ">=": "jGe",
            "&": "jBitAnd", "|": "jBitOr", "^": "jBitXor",
            "<<": "jShl", ">>": "jShr", ">>>": "jUshr",
        }.get(op)
        if fn is None:
            self.add_manual(ctx, expr.line, "binary-op", f"未支持的二元运算符 {op}")
            return "jNull()"
        return f"{fn}({l}, {r})"

    def _gen_unary(self, expr: UnaryExpr, ctx: "MethodCtx") -> str:
        if expr.op in ("++", "--"):
            delta = "jInt(1)" if expr.op == "++" else "jInt(-1)"
            old = self._lvalue_get(expr.operand, ctx)
            new = f"jAdd({old}, {delta})"
            setexpr = self._lvalue_set(expr.operand, new, ctx, assign_value_old=None)
            if expr.postfix:
                return f"{{ let __old = {old}; let __new = jAdd(__old, {delta}); {setexpr}; __old }}"
            return f"{{ let __new = jAdd({old}, {delta}); {setexpr}; __new }}"
        val = self.gen_expr(expr.operand, ctx)
        if expr.op == "!":
            return f"jNot({val})"
        if expr.op == "-":
            return f"jNeg({val})"
        if expr.op == "+":
            return f"({val})"
        if expr.op == "~":
            return f"jBitNot({val})"
        return val

    def _gen_assign(self, expr: AssignExpr, ctx: "MethodCtx") -> str:
        val = self.gen_expr(expr.value, ctx)
        if expr.op == "=":
            return self._lvalue_set(expr.target, val, ctx, assign_value_old=f"__v", wrap=True)
        fn = {
            "+=": "jAdd", "-=": "jSub", "*=": "jMul", "/=": "jDiv", "%=": "jRem",
            "&=": "jBitAnd", "|=": "jBitOr", "^=": "jBitXor",
            "<<=": "jShl", ">>=": "jShr", ">>>=": "jUshr",
        }.get(expr.op)
        if fn is None:
            return val
        old = self._lvalue_get(expr.target, ctx)
        new = f"{fn}({old}, {val})"
        return self._lvalue_set(expr.target, new, ctx, wrap=True)

    def _lvalue_get(self, target: Any, ctx: "MethodCtx") -> str:
        if isinstance(target, Name):
            bound = ctx.lookup(target.name)
            if bound and bound[0] == "var":
                return rust_ident(target.name)
            if bound and bound[0] == "capture":
                return f"jGet(__env, {rust_str(target.name)})"
            if bound and bound[0] == "this_capture":
                return "jGet(__env, \"__this__\")"
            if ctx.info and target.name in ctx.info.fields:
                if target.name in ctx.info.static_fields or ctx.is_static:
                    return f"jStaticGet({rust_str(ctx.info.fqcn)}, {rust_str(target.name)})"
                return f"jGet({ctx.this_expr()}, {rust_str(target.name)})"
            if bound and bound[0] == "anon_capture":
                return f"jGet({ctx.this_expr()}, {rust_str('__cap_' + target.name)})"
            if ctx.info:
                enc = self._lookup_field_owner(ctx.info.fqcn, ctx.unit, target.name)
                if enc:
                    owner_info = self.class_infos.get(enc[0])
                    if (owner_info and target.name in owner_info.static_fields) or ctx.is_static:
                        return f"jStaticGet({rust_str(enc[0])}, {rust_str(target.name)})"
                    obj = ctx.this_expr()
                    if enc[0] != ctx.info.fqcn:
                        obj = ctx.outer_this_expr()
                    return f"jGet({obj}, {rust_str(target.name)})"
            if target.name in ctx.static_imports:
                owner, member = ctx.static_imports[target.name].rsplit(".", 1)
                return f"jStaticGet({rust_str(self.resolve_class_name(owner, ctx.unit, ctx.info.fqcn if ctx.info else None))}, {rust_str(member)})"
            if ctx.has_this():
                return f"jGet({ctx.this_expr()}, {rust_str(target.name)})"
            return f"jName({rust_str(target.name)})"
        if isinstance(target, FieldAccess):
            if self.is_class_like(target.target, ctx):
                path = expr_path(target.target) or ""
                qual = self.resolve_class_name(path, ctx.unit, ctx.info.fqcn if ctx.info else None)
                return f"jStaticGet({rust_str(qual)}, {rust_str(target.name)})"
            return f"jGet({self.gen_expr(target.target, ctx)}, {rust_str(target.name)})"
        if isinstance(target, ArrayAccess):
            return f"jArrayGet({self.gen_expr(target.target, ctx)}, {self.gen_expr(target.index, ctx)})"
        return "jNull()"

    def _lvalue_set(self, target: Any, value: str, ctx: "MethodCtx", assign_value_old: Optional[str] = None,
                    wrap: bool = False) -> str:
        """Return a Rust expression that stores value and evaluates to the new value."""
        if isinstance(target, Name):
            bound = ctx.lookup(target.name)
            if bound and bound[0] == "capture":
                # captured locals are immutable snapshot in lambda env; write via jSet
                return f"jSet(__env, {rust_str(target.name)}, {value})"
            if bound and bound[0] == "this_capture":
                return f"jSet(__env, \"__this__\", {value})"
            if ctx.info and target.name in ctx.info.fields and not (bound and bound[0] == "var"):
                if target.name in ctx.info.static_fields or ctx.is_static:
                    return f"jStaticSet({rust_str(ctx.info.fqcn)}, {rust_str(target.name)}, {value})"
                return f"jSet({ctx.this_expr()}, {rust_str(target.name)}, {value})"
            if bound and bound[0] == "anon_capture":
                return f"jSet({ctx.this_expr()}, {rust_str('__cap_' + target.name)}, {value})"
            if ctx.info and not (bound and bound[0] == "var"):
                enc = self._lookup_field_owner(ctx.info.fqcn, ctx.unit, target.name)
                if enc:
                    owner_info = self.class_infos.get(enc[0])
                    if (owner_info and target.name in owner_info.static_fields) or ctx.is_static:
                        return f"jStaticSet({rust_str(enc[0])}, {rust_str(target.name)}, {value})"
                    obj = ctx.this_expr()
                    if enc[0] != ctx.info.fqcn:
                        obj = ctx.outer_this_expr()
                    return f"jSet({obj}, {rust_str(target.name)}, {value})"
            if not (bound and bound[0] == "var"):
                if ctx.has_this():
                    return f"jSet({ctx.this_expr()}, {rust_str(target.name)}, {value})"
                if ctx.info:
                    return f"jStaticSet({rust_str(ctx.info.fqcn)}, {rust_str(target.name)}, {value})"
            rn = rust_ident(target.name)
            return f"{{ let __v = {value}; {rn} = __v; __v }}"
        if isinstance(target, FieldAccess):
            if self.is_class_like(target.target, ctx):
                path = expr_path(target.target) or ""
                qual = self.resolve_class_name(path, ctx.unit, ctx.info.fqcn if ctx.info else None)
                return f"jStaticSet({rust_str(qual)}, {rust_str(target.name)}, {value})"
            obj = self.gen_expr(target.target, ctx)
            return f"jSet({obj}, {rust_str(target.name)}, {value})"
        if isinstance(target, ArrayAccess):
            arr = self.gen_expr(target.target, ctx)
            idx = self.gen_expr(target.index, ctx)
            return f"jArraySet({arr}, {idx}, {value})"
        return value

    # ------------------------------------------------------------------ calls
    def _gen_call(self, call: CallExpr, ctx: "MethodCtx") -> str:
        args = [self.gen_expr(a, ctx) for a in call.args]
        args_rs = "&[" + ", ".join(args) + "]"
        # constructor delegation this(...) / super(...)
        if call.target is None and call.name in ("this", "super"):
            return "jNull()"
        if call.target is None:
            bound = ctx.lookup(call.name)
            if ctx.info and (call.name in ctx.info.static_methods or ctx.is_static):
                self.stats["calls"] += 1
                return f"jStaticCall({rust_str(ctx.info.fqcn)}, {rust_str(call.name)}, {args_rs})"
            if ctx.anon_owner_fqcn:
                owner_info = self.class_infos.get(ctx.anon_owner_fqcn)
                own_instance = bool(ctx.info and call.name in ctx.info.instance_methods)
                own_static = bool(ctx.info and call.name in ctx.info.static_methods)
                if owner_info and not own_instance and call.name in owner_info.instance_methods:
                    self.stats["calls"] += 1
                    self.stats["anon_outer_calls_auto"] += 1
                    return f"jCall({ctx.outer_this_expr()}, {rust_str(call.name)}, {args_rs})"
                if owner_info and not own_static and call.name in owner_info.static_methods:
                    self.stats["calls"] += 1
                    return f"jStaticCall({rust_str(ctx.anon_owner_fqcn)}, {rust_str(call.name)}, {args_rs})"
            self.stats["calls"] += 1
            return f"jCall({ctx.this_expr()}, {rust_str(call.name)}, {args_rs})"
        if isinstance(call.target, ThisExpr):
            self.stats["calls"] += 1
            return f"jCall({ctx.qualified_this_expr(call.target.qualifier)}, {rust_str(call.name)}, {args_rs})"
        if isinstance(call.target, SuperExpr):
            self.stats["calls"] += 1
            return f"jCall({ctx.this_expr()}, {rust_str(call.name)}, {args_rs})"
        path = expr_path(call.target)
        if path is not None and self.is_class_like(call.target, ctx):
            qual = self.resolve_class_name(path, ctx.unit, ctx.info.fqcn if ctx.info else None)
            mapped = self._special_static_call(qual, path, call.name, args, args_rs, ctx, call)
            if mapped is not None:
                return mapped
            self.stats["calls"] += 1
            sym = f"{qual}.{call.name}"
            self.external_calls[sym] += 1
            sites = self.external_sites.setdefault(sym, [])
            if len(sites) < 4:
                sites.append({"file": ctx.rel_file or (ctx.unit.file if ctx.unit else ""), "line": getattr(call, "line", 0)})
            return f"jStaticCall({rust_str(qual)}, {rust_str(call.name)}, {args_rs})"
        # chained call receiver
        # FabricLoader.getInstance().isModLoaded("x")
        if call.name == "isModLoaded":
            recv = self.gen_expr(call.target, ctx)
            if call.args:
                lit = literal_string(call.args[0])
                if lit is not None:
                    self.mapped_calls["FabricLoader.isModLoaded"] += 1
                    return f"jModLoaded({rust_str(lit)})"
            self.mapped_calls["FabricLoader.isModLoaded"] += 1
            return f"jStaticCall(\"FabricLoader\", \"isModLoaded\", {args_rs})"
        if call.name in ("displayClientMessage", "sendSystemMessage", "sendMessage"):
            self.mapped_calls[f"player.{call.name}"] += 1
            if call.name == "sendSystemMessage":
                return f"jSendChat({args[0] if args else 'jNull()'})"
            text = args[0] if args else "jStr(\"\")"
            overlay = f"jTruthy({args[1]})" if len(args) >= 2 else "false"
            return f"jEmitComponent({text}, {overlay})"
        recv = self.gen_expr(call.target, ctx)
        self.stats["calls"] += 1
        tgt_path = path or expr_path(call.target) or ""
        sym = f"{tgt_path}.{call.name}" if tgt_path else call.name
        self.external_calls[sym] += 1
        sites = self.external_sites.setdefault(sym, [])
        if len(sites) < 4:
            sites.append({"file": ctx.rel_file or (ctx.unit.file if ctx.unit else ""), "line": getattr(call, "line", 0)})
        return f"jCall({recv}, {rust_str(call.name)}, {args_rs})"

    def _special_static_call(self, qual: str, raw_path: str, name: str, args: list[str],
                             args_rs: str, ctx: "MethodCtx", call: CallExpr) -> Optional[str]:
        simple_qual = raw_path.split(".")[-1] if raw_path else qual.rsplit(".", 1)[-1]
        # Fabric lifecycle tick events
        if raw_path.endswith("ClientTickEvents.END_CLIENT_TICK") and name == "register":
            self.mapped_calls["ClientTickEvents.END_CLIENT_TICK.register"] += 1
            return f"jOnClientTick({args[0] if args else 'jNull()'})"
        if raw_path.endswith("ClientTickEvents.START_CLIENT_TICK") and name == "register":
            self.mapped_calls["ClientTickEvents.START_CLIENT_TICK.register"] += 1
            return f"jOnClientTick({args[0] if args else 'jNull()'})"
        if raw_path.endswith("ServerTickEvents.END_SERVER_TICK") and name == "register":
            self.mapped_calls["ServerTickEvents.END_SERVER_TICK.register"] += 1
            return f"jOnServerTick({args[0] if args else 'jNull()'})"
        if raw_path.endswith("ServerTickEvents.START_SERVER_TICK") and name == "register":
            self.mapped_calls["ServerTickEvents.START_SERVER_TICK.register"] += 1
            return f"jOnServerTick({args[0] if args else 'jNull()'})"
        # Fabric lifecycle / chat events
        if raw_path.endswith("ClientLifecycleEvents.CLIENT_STARTED") and name == "register":
            self.mapped_calls["ClientLifecycleEvents.CLIENT_STARTED.register"] += 1
            return f"jOnClientStarted({args[0] if args else 'jNull()'})"
        if raw_path.endswith("ClientLifecycleEvents.CLIENT_STOPPING") and name == "register":
            self.mapped_calls["ClientLifecycleEvents.CLIENT_STOPPING.register"] += 1
            return f"jOnClientStopping({args[0] if args else 'jNull()'})"
        if raw_path.endswith("ClientReceiveMessageEvents.GAME") and name == "register":
            self.mapped_calls["ClientReceiveMessageEvents.GAME.register"] += 1
            return f"jOnChatReceived({args[0] if args else 'jNull()'})"
        if raw_path.endswith("ClientReceiveMessageEvents.CHAT") and name == "register":
            self.mapped_calls["ClientReceiveMessageEvents.CHAT.register"] += 1
            return f"jOnChatReceived({args[0] if args else 'jNull()'})"
        # Key binding helper
        if simple_qual == "KeyBindingHelper" and name == "registerKeyBinding":
            self.mapped_calls["KeyBindingHelper.registerKeyBinding"] += 1
            return f"jRegisterKeyBinding({args[0] if args else 'jNull()'})"
        # Minecraft singleton
        if simple_qual == "Minecraft" and name == "getInstance":
            self.mapped_calls["Minecraft.getInstance"] += 1
            return "jClient()"
        # Identifier constructors / factories
        if simple_qual in ("Identifier", "ResourceLocation") and name in ("of", "tryParse", "fromNamespaceAndPath", "new"):
            self.mapped_calls[f"{simple_qual}.{name}"] += 1
            return f"jStaticCall(\"Identifier\", \"of\", {args_rs})"
        # FabricLoader
        if simple_qual == "FabricLoader" and name == "isModLoaded":
            self.mapped_calls["FabricLoader.isModLoaded"] += 1
            if call.args:
                lit = literal_string(call.args[0])
                if lit is not None:
                    return f"jModLoaded({rust_str(lit)})"
            return f"jModLoaded(jText({args[0] if args else 'jNull()'}))"
        if simple_qual == "FabricLoader" and name == "getInstance":
            return 'jObj("FabricLoader")'
        # Chat / HUD / sound convenience
        if simple_qual == "Component" or simple_qual == "Text":
            self.mapped_calls[f"{simple_qual}.{name}"] += 1
        if simple_qual == "HudElementRegistry" or simple_qual == "HudRenderCallback":
            self.mapped_calls[f"{simple_qual}.{name}"] += 1
        if simple_qual == "KeyBinding":
            # static helper patterns
            pass
        return None

    def _gen_new(self, expr: NewExpr, ctx: "MethodCtx") -> str:
        args = [self.gen_expr(a, ctx) for a in expr.args]
        args_rs = "&[" + ", ".join(args) + "]"
        simple = expr.type.simple_name()
        if expr.anonymous is not None:
            anon_fqcn = getattr(expr, "_anon_fqcn", None)
            if anon_fqcn is None:
                anon_fqcn = getattr(expr.anonymous, "_fqcn", None)
            if anon_fqcn:
                td = expr.anonymous
                declared_fields: set[str] = set()
                for member in td.members:
                    if isinstance(member, FieldDecl):
                        for d in member.declarators:
                            declared_fields.add(d.name)
                used: list[str] = []
                for member in td.members:
                    if isinstance(member, MethodDecl) and member.body:
                        init_bound = set(declared_fields) | {p.name for p in member.params}
                        for n in self._collect_used_names(member.body, initial_bound=init_bound):
                            if n not in used:
                                used.append(n)
                    elif isinstance(member, FieldDecl):
                        for d in member.declarators:
                            if d.init is not None:
                                for n in self._collect_used_names(d.init, initial_bound=set(declared_fields)):
                                    if n not in used:
                                        used.append(n)
                outer_names = ctx.lookup_names()
                captures = sorted(n for n in used
                                  if n != "_" and n in outer_names and n not in declared_fields)
                self.anon_captures[anon_fqcn] = captures
                has_outer_this = ctx.has_this()
                if has_outer_this:
                    self.anon_outer_this.add(anon_fqcn)
                else:
                    self.anon_outer_this.discard(anon_fqcn)
                self.stats["anonymous_captures_auto"] += 1
                lines = [
                    "{",
                    f"    let __anon_obj = jRawObj({rust_str(anon_fqcn)});",
                ]
                for cap in captures:
                    lines.append(f"    jSet(__anon_obj, {rust_str('__cap_' + cap)}, {ctx.gen_capture_value(cap)});")
                if has_outer_this:
                    lines.append(f"    jSet(__anon_obj, \"__cap___this__\", {ctx.this_expr()});")
                lines.append(f"    let __anon_args: &[JVal] = {args_rs};")
                lines.append("    if jExceptionPending() { __anon_obj } else { jInit(__anon_obj, __anon_args) }")
                lines.append("}")
                return "\n".join(lines)
        if simple in ("KeyBinding", "KeyMapping", "InputConstants$Key"):
            if simple in ("KeyBinding", "KeyMapping"):
                self.mapped_calls["new KeyBinding"] += 1
                if len(args) >= 4:
                    return f"jNewKeyBinding({args[0]}, {args[3]}, {args[2]})"
                if len(args) == 3:
                    return f"jNewKeyBinding({args[0]}, {args[1]}, {args[2]})"
        if simple in ("Identifier", "ResourceLocation"):
            self.mapped_calls["new Identifier"] += 1
            return f"jStaticCall(\"Identifier\", \"of\", {args_rs})"
        if simple in ("String", "StringBuilder", "ArrayList", "HashMap", "HashSet", "LinkedList", "LinkedHashMap", "ArrayDeque"):
            self.mapped_calls[f"new {simple}"] += 1
            return f"jNew({rust_str(simple if simple in ('String', 'StringBuilder') else 'java.util.' + simple)}, {args_rs})"
        resolved = self.resolve_class_name(expr.type.base, ctx.unit, ctx.info.fqcn if ctx.info else None)
        self.stats["news"] += 1
        return f"jNew({rust_str(resolved)}, {args_rs})"

    # ------------------------------------------------------------------ lambdas
    def _gen_lambda(self, expr: LambdaExpr, ctx: "MethodCtx") -> str:
        self.lambda_counter += 1
        lid = f"__lambda_{self.lambda_counter}"
        fname = lid
        module = ctx.info.module if ctx.info else "root"
        # capture analysis: any outer local / param names referenced
        used = self._collect_used_names(expr.body, initial_bound={p.name for p in expr.params})
        captures: list[str] = []
        for name in used:
            bound = ctx.lookup(name)
            if bound and bound[0] in ("var",):
                if name not in captures:
                    captures.append(name)
        captures_this = self._uses_this(expr.body)
        # Build lambda body function
        lam_ctx = MethodCtx(self, ctx.gc, ctx.info, unit=ctx.unit, rel_file=ctx.rel_file,
                            is_static=ctx.is_static, method_name=ctx.method_name,
                            scopes=[], is_lambda=True)
        lam_ctx.push_scope({})
        lam_ctx.scopes[0]["__args"] = "var"
        if ctx.has_this() and (captures_this or not ctx.is_static):
            lam_ctx.scopes[0]["__this_captured"] = "this_capture"
        for n in captures:
            lam_ctx.declare_capture(n)
        lines: list[str] = [f"pub fn {fname}(__env: JVal, __args: &[JVal]) -> JVal {{"]
        for i, p in enumerate(expr.params):
            rn = rust_ident(p.name)
            lines.append(f"    let mut {rn} = __args.get({i}).copied().unwrap_or(jNull());")
            lam_ctx.scopes[0][p.name] = "var"
        self._predeclare_pattern_vars(lines, expr.body, lam_ctx, "    ")
        lines.extend(self.gen_lambda_body(expr, lam_ctx, "    "))
        lines.append("    jNull()")
        lines.append("}")
        if not hasattr(self, "_lambda_bodies"):
            self._lambda_bodies: list[tuple[str, str]] = []
        self._lambda_bodies.append((module, "\n".join(lines)))
        self.lambdas.append((lid, module, fname, lid))
        self._lambda_dispatch.append((lid, module, fname))
        cap_items = []
        for name in captures:
            cap_items.append(f"({rust_str(name)}, {ctx.gen_capture_value(name)})")
        if ctx.has_this() and (captures_this or not ctx.is_static):
            cap_items.append(f"(\"__this__\", {ctx.this_expr()})")
        self.stats["lambdas"] += 1
        return f"jLambda({rust_str(lid)}, &[{', '.join(cap_items)}])"

    def gen_lambda_body(self, expr: LambdaExpr, ctx: "MethodCtx", indent: str) -> list[str]:
        if expr.expression_body:
            return [f"{indent}return {self.gen_expr(expr.body, ctx)};"]
        if isinstance(expr.body, BlockStmt):
            return self.gen_block(expr.body, ctx, indent)
        return [f"{indent}return {self.gen_expr(expr.body, ctx)};"]

    def _collect_used_names(self, node: Any, initial_bound: Optional[set[str]] = None) -> list[str]:
        names: list[str] = []
        visited: set[int] = set()
        def walk(n: Any, bound: set[str]):
            if n is None or isinstance(n, (str, int, float, bool)):
                return
            if id(n) in visited:
                return
            visited.add(id(n))
            if isinstance(n, BlockStmt):
                local_bound = set(bound)
                for s in n.stmts:
                    walk(s, local_bound)
                    if isinstance(s, LocalVarDecl):
                        for d in s.declarators:
                            local_bound.add(d.name)
                return
            if isinstance(n, LocalVarDecl):
                for d in n.declarators:
                    walk(d.init, bound)
                return
            if isinstance(n, ForEachStmt):
                walk(n.iterable, bound)
                b2 = set(bound); b2.add(n.name)
                walk(n.body, b2)
                return
            if isinstance(n, ForStmt):
                if isinstance(n.init, LocalVarDecl):
                    walk(n.init, bound)
                    b2 = set(bound)
                    for d in n.init.declarators: b2.add(d.name)
                    walk(n.cond, b2); walk(n.update, b2); walk(n.body, b2)
                else:
                    walk(n.init, bound); walk(n.cond, bound); walk(n.update, bound); walk(n.body, bound)
                return
            if isinstance(n, (MethodDecl, TypeDecl)):
                return
            if isinstance(n, LambdaExpr):
                b2 = set(bound)
                for p in n.params:
                    b2.add(p.name)
                walk(n.body, b2)
                return
            if isinstance(n, Name):
                if n.name not in bound and n.name not in names and n.name not in ("this", "super"):
                    # only count variable-looking names; method/field names are handled by parent
                    names.append(n.name)
                return
            if isinstance(n, (FieldAccess,)):
                walk(n.target, bound)
                return
            if isinstance(n, CallExpr):
                walk(n.target, bound)
                for a in n.args: walk(a, bound)
                return
            if isinstance(n, NewExpr):
                for a in n.args: walk(a, bound)
                return
            if isinstance(n, AssignExpr):
                walk(n.target, bound); walk(n.value, bound); return
            for attr in ("expr", "left", "right", "cond", "then_expr", "else_expr", "value",
                         "target", "index", "operand", "init", "body", "then_branch", "else_branch",
                         "iterable", "message", "finally_body"):
                if hasattr(n, attr):
                    walk(getattr(n, attr), bound)
            for c in getattr(n, "cases", []) or []:
                for s in c.stmts: walk(s, bound)
                for lab in c.labels: walk(lab, bound)
            if isinstance(n, TryStmt):
                walk(n.body, bound)
                for _, _, cb in n.catches: walk(cb, bound)
            if isinstance(n, ArrayInit):
                for v in n.values: walk(v, bound)
        walk(node, set(initial_bound or ()))
        return names

    def _uses_this(self, node: Any) -> bool:
        found = False
        def walk(n: Any):
            nonlocal found
            if found or n is None: return
            if isinstance(n, (ThisExpr, SuperExpr)): found = True; return
            if isinstance(n, (FieldAccess,)):
                walk(n.target); return
            if isinstance(n, (CallExpr,)):
                walk(n.target)
                for a in n.args: walk(a)
                return
            for attr in ("expr", "left", "right", "cond", "then_expr", "else_expr", "value",
                         "target", "index", "operand", "init", "update", "body", "then_branch",
                         "else_branch", "iterable", "message"):
                if hasattr(n, attr): walk(getattr(n, attr))
            if isinstance(n, BlockStmt):
                for s in n.stmts: walk(s)
        walk(node)
        return found

    # ------------------------------------------------------------------ metadata / report
    def _scan_fabric_meta(self) -> None:
        merged: dict[str, Any] = {}
        root_fm = self.source_root / "fabric.mod.json"
        paths = ([root_fm] if root_fm.is_file() else []) + [
            p for p in sorted(self.source_root.rglob("fabric.mod.json")) if p != root_fm
        ]
        for path in paths:
            try:
                data = json.loads(path.read_text(encoding="utf-8", errors="replace"))
            except Exception:
                continue
            if not merged:
                merged.update(data)
            entries = data.get("entrypoints", {})
            if isinstance(entries, dict):
                dst = merged.setdefault("entrypoints", {})
                if not isinstance(dst, dict):
                    dst = {}
                    merged["entrypoints"] = dst
                for k, v in entries.items():
                    if isinstance(v, list):
                        target = dst.setdefault(k, [])
                        if isinstance(target, list):
                            for item in v:
                                if item not in target:
                                    target.append(item)
        self.fabric_meta = merged if merged else {"id": self.source_root.name, "name": self.source_root.name, "version": "0.1.0"}

    def _write_java_runtime(self) -> None:
        template = Path(__file__).resolve().parent / "runtime" / "java_compat.rs"
        if not template.is_file():
            raise FileNotFoundError(f"java2rs-llm runtime template missing: {template}")
        (self.out_dir / "src" / "java_compat.rs").write_text(
            template.read_text(encoding="utf-8"), encoding="utf-8")

    def _write_manual_stubs(self) -> None:
        lines = ["//! Explicit manual stubs for Java sources that failed to parse."]
        if not self.parse_errors:
            lines.append("// No parse failures in this translation unit.")
        for rel, err in self.parse_errors.items():
            lines.append(f"// MANUAL[{rel}:{self._line_from_parse_error(err)}] Java parser failed: {err}")
            src = self.rel_source_line(rel, self._line_from_parse_error(err))
            if src:
                lines.append(f"//   JAVA: {src}")
        lines.append("pub fn manual_parse_failures() -> usize { " + str(len(self.parse_errors)) + " }")
        (self.out_dir / "src" / "manual_stubs.rs").write_text("\n".join(lines) + "\n", encoding="utf-8")

    def _write_manifest_and_mixins(self) -> None:
        meta = self.fabric_meta
        mod_id = str(meta.get("id", self.source_root.name)).replace("-", "_")
        mod_id = re.sub(r"[^a-zA-Z0-9_]", "_", mod_id) or "translated_mod"
        name = str(meta.get("name", mod_id))
        version = str(meta.get("version", "0.1.0"))
        version = re.sub(r"\$\{[^}]+\}", "0.1.0", version)
        version = re.sub(r"[^0-9A-Za-z.+-]", ".", version) or "0.1.0"
        desc = str(meta.get("description", "Translated Fabric mod (java2rs)"))
        desc = desc.replace('"', "'")[:200]
        side = "both"
        if meta.get("environment") == "client" or meta.get("clientEnv") == "client":
            side = "client"
        manifest_lines = [
            f'id = "{mod_id}"',
            f'name = "{name.replace(chr(34), chr(39))}"',
            f'version = "{version}"',
            f'description = "{desc}"',
            f'side = "{side}"',
            "",
            "[[export]]",
            'symbol = "graft_mod_init"',
            'signature = "extern \\"C\\" fn() -> u32"',
            "",
            "[[export]]",
            'symbol = "graft_mod_register"',
            'signature = "extern \\"C\\" fn()"',
            "",
            "[[hook]]",
            'site = "client.register"',
            'symbol = "graft_mod_register"',
            "priority = 0",
            "",
        ]
        _init_handlers, tick_handlers = self._lifecycle_mixin_handlers()
        if tick_handlers:
            manifest_lines.extend([
                "[[export]]",
                'symbol = "graft_hook_tick_post"',
                'signature = "extern \\"C\\" fn()"',
                "",
                "[[hook]]",
                'site = "client.tick.post"',
                'symbol = "graft_hook_tick_post"',
                "priority = 0",
                "",
            ])
        manifest_lines.extend([
            "[[export]]",
            'symbol = "graft_mod_shutdown"',
            'signature = "extern \\"C\\" fn() -> u32"',
            "",
            "# 机器码直接嵌入 .relink 节；client.register 由基线内置 relink_bridge 调用。",
            "# Mixin 注入点已自动抽取到 graft.mixin.yaml；事件槽位/路线 B 匹配见 report.md",
            "",
        ])
        manifest = "\n".join(manifest_lines)
        (self.out_dir / "relink.mod.toml").write_text(manifest, encoding="utf-8")
        header = [
            "# Generated by java2rs: structured Route B mixin manifest.",
            "# target/at/kind/handler were extracted automatically from Fabric @Mixin annotations.",
        ]
        mixin_lines = header + yaml_dump({"schema_version": 1, "mixins": self.mixin_entries})
        (self.out_dir / "graft.mixin.yaml").write_text("\n".join(mixin_lines) + "\n", encoding="utf-8")

    def _build_report(self) -> dict[str, Any]:
        manual_by_kind = Counter(m.kind for m in self.manual)
        files = sorted({u.file for u in self.units if u.file})
        # coverage estimate: statements + expressions lowered vs manual issues
        stats = dict(self.stats)
        init_handlers, tick_handlers = self._lifecycle_mixin_handlers()
        hook_sites = ["client.register"] + (["client.tick.post"] if tick_handlers else [])
        eps = self.fabric_meta.get("entrypoints", {})
        ep_summary: dict[str, list[str]] = {}
        if isinstance(eps, dict):
            for k, vals in eps.items():
                if isinstance(vals, list):
                    ep_summary[k] = [str(v.get("value") if isinstance(v, dict) else v) for v in vals]

        internal_prefixes = sorted(self.classes.keys(), key=len, reverse=True)
        coverage_counts: Counter[str] = Counter()
        coverage_symbols: dict[str, list[tuple[str, int]]] = {}
        uncovered_sites: list[dict[str, Any]] = []
        for sym, cnt in self.external_calls.most_common():
            cat = classify_external_symbol(sym, internal_prefixes)
            coverage_counts[cat] += cnt
            coverage_symbols.setdefault(cat, []).append((sym, cnt))
            if cat in ("unimplemented", "host_blocked", "partial") and len(uncovered_sites) < 120:
                uncovered_sites.append({
                    "symbol": sym,
                    "count": cnt,
                    "category": cat,
                    "sites": self.external_sites.get(sym, []),
                })
        api_coverage = {
            "call_sites_by_category": dict(coverage_counts),
            "distinct_symbols_by_category": {k: len(v) for k, v in coverage_symbols.items()},
            "implemented_top": coverage_symbols.get("implemented", [])[:30],
            "partial_top": coverage_symbols.get("partial", [])[:30],
            "host_blocked_top": coverage_symbols.get("host_blocked", [])[:30],
            "unimplemented_top": coverage_symbols.get("unimplemented", [])[:40],
            "uncovered_sites": uncovered_sites,
        }
        return {
            "schema_version": 1,
            "tool": "java2rs",
            "target": {"loader": "graft", "minecraft": "26.3", "fabric_api": "0.170.0"},
            "mod": {
                "id": self.fabric_meta.get("id", ""),
                "name": self.fabric_meta.get("name", ""),
                "version": self.fabric_meta.get("version", ""),
            },
            "files": {
                "java_files": self.source_files_total,
                "parsed_files": self.source_files_total - len(self.parse_errors),
                "parse_errors": len(self.parse_errors),
                "types": len(self.classes),
            },
            "stats": stats,
            "translation": {
                "generated_rust_files": len(self.classes) + 1,
                "manual_issues": len(self.manual),
                "manual_by_kind": dict(manual_by_kind),
                "mixin_auto_entries": len(self.mixin_entries),
                "syntax_auto": {
                    "try_catch_finally": self.stats.get("try_auto", 0),
                    "throw": self.stats.get("throws_auto", 0),
                    "anonymous_capture": self.stats.get("anonymous_captures_auto", 0),
                    "anonymous_outer_calls": self.stats.get("anon_outer_calls_auto", 0),
                    "mixin_annotations": self.stats.get("mixin_annotations_auto", 0),
                },
                "mapped_fabric_calls": dict(self.mapped_calls),
                "entrypoints": ep_summary,
                "hook_sites": hook_sites,
                "lifecycle_mixin_handlers": {
                    "init": init_handlers,
                    "tick": tick_handlers,
                },
                "bridge_dynamic_symbols": len(self.external_calls),
                "bridge_dynamic_note": "动态调用按类别统计：implemented=java_compat 已实现；internal=已转译类动态分发；partial=少量 host 门面；host_blocked=Graft ABI 缺少对应 host 能力（需扩展基线）；unimplemented=尚未实现",
                "api_coverage": api_coverage,
                "top_dynamic_symbols": self.external_calls.most_common(60),
            },
            "manual_issues": [
                {
                    "file": m.file,
                    "line": m.line,
                    "kind": m.kind,
                    "message": m.message,
                    "java": m.source,
                }
                for m in self.manual
            ],
            "parse_errors": self.parse_errors,
            "mixin_entries": self.mixin_entries,
        }

    def _render_report_md(self, report: dict[str, Any]) -> str:
        f = report["files"]
        t = report["translation"]
        s = report["stats"]
        lines = [
            f"# java2rs 转译报告：{report['mod'].get('name') or report['mod'].get('id')}",
            "",
            f"- Java 文件：{f['java_files']}（解析成功 {f['parsed_files']}，失败 {f['parse_errors']}）",
            f"- 类型：{f['types']}；方法：{s.get('methods', 0)}；语句：{s.get('statements', 0)}；表达式：{s.get('expressions', 0)}",
            f"- 自动映射 Fabric/Graft 调用：{sum(t['mapped_fabric_calls'].values())} 次 / {len(t['mapped_fabric_calls'])} 类",
            f"- 需要人工处理：{t['manual_issues']} 项",
            f"- 自动抽取 Mixin 条目：{t.get('mixin_auto_entries', 0)} 条（见 graft.mixin.yaml）",
            f"- 嵌入 hook 槽位：{', '.join(t.get('hook_sites', []))}",
            f"- 生命周期 Mixin 自动接线：init {len(t.get('lifecycle_mixin_handlers', {}).get('init', []))} 个，tick {len(t.get('lifecycle_mixin_handlers', {}).get('tick', []))} 个",
            f"- 动态外部调用：{t['bridge_dynamic_symbols']} 个符号（按下表分类；不再把全部未映射调用都当作 null 桩）",
            "",
        ]
        cov = t.get("api_coverage", {})
        if cov:
            lines += [
                "## API 覆盖分类（动态调用计数）",
                "",
                "| 类别 | 调用次数 | 符号数 | 含义 |",
                "| --- | ---: | ---: | --- |",
            ]
            meaning = {
                "implemented": "java_compat / Fabric 映射已实现",
                "internal": "转译后类，由生成的分发器执行",
                "dynamic_dispatch": "字段/变量上的方法，由运行时对象模型分发",
                "partial": "Minecraft 门面仅覆盖部分方法",
                "host_blocked": "Graft ABI 没有对应 host 能力，必须扩展基线",
                "unimplemented": "尚未实现的外部 API",
            }
            calls_by = cov.get("call_sites_by_category", {})
            syms_by = cov.get("distinct_symbols_by_category", {})
            for cat in ("implemented", "internal", "dynamic_dispatch", "partial", "host_blocked", "unimplemented"):
                if cat in calls_by or cat in syms_by:
                    lines.append(f"| `{cat}` | {calls_by.get(cat, 0)} | {syms_by.get(cat, 0)} | {meaning.get(cat, '')} |")
            lines += ["", "### 未覆盖 API 前 25 项（带源码位置）", "", "| 类别 | 符号 | 次数 | 调用位置 |", "| --- | --- | ---: | --- |"]
            for item in cov.get("uncovered_sites", [])[:25]:
                sites = ", ".join(f"`{s.get('file', '')}:{s.get('line', 0)}`" for s in item.get("sites", [])[:2])
                lines.append(f"| `{item['category']}` | `{item['symbol']}` | {item['count']} | {sites} |")
            lines += [
                "",
                "### 已实现 API 前 15 项",
                "",
                "| 符号 | 次数 |",
                "| --- | ---: |",
            ]
            for sym, cnt in cov.get("implemented_top", [])[:15]:
                lines.append(f"| `{sym}` | {cnt} |")
            lines.append("")
        lines += [
            "",
            "## 自动语法转译",
            "",
            "| 语法/结构 | 自动处理数量 |",
            "| --- | ---: |",
        ]
        for k, v in t.get("syntax_auto", {}).items():
            lines.append(f"| `{k}` | {v} |")
        lines += [
            "",
            "## 人工项分类",
            "",
            "| 类型 | 数量 |",
            "| --- | ---: |",
        ]
        for k, v in sorted(t["manual_by_kind"].items(), key=lambda kv: -kv[1]):
            lines.append(f"| `{k}` | {v} |")
        lines += ["", "## Fabric/Graft 自动映射", "", "| 调用 | 次数 |", "| --- | ---: |"]
        for k, v in sorted(t["mapped_fabric_calls"].items(), key=lambda kv: -kv[1]):
            lines.append(f"| `{k}` | {v} |")
        lines += ["", "## 前 30 个外部动态桥接符号", "", "| 符号 | 次数 |", "| --- | ---: |"]
        for k, v in t["top_dynamic_symbols"][:30]:
            lines.append(f"| `{k}` | {v} |")
        lines += ["", "## 人工项明细（前 80 条，完整见 report.json）", "", "| 位置 | 类型 | 说明 | Java 源码 |", "| --- | --- | --- | --- |"]
        for m in report["manual_issues"][:80]:
            java = (m["java"] or "").replace("|", "\\|").replace("\n", " ")[:180]
            lines.append(f"| `{m['file']}:{m['line']}` | `{m['kind']}` | {m['message'][:100]} | `{java}` |")
        if len(report["manual_issues"]) > 80:
            lines.append(f"\n其余 {len(report['manual_issues']) - 80} 条见 `report.json`。")
        return "\n".join(lines) + "\n"


class MethodCtx:
    def __init__(self, tr: Translator, gc: GeneratedClass, info: Optional[ClassInfo],
                 unit: CompilationUnit, rel_file: str, is_static: bool,
                 method_name: str, scopes: list[dict[str, str]],
                 is_constructor: bool = False, is_lambda: bool = False):
        self.tr = tr
        self.gc = gc
        self.info = info
        self.unit = unit
        self.rel_file = rel_file
        self.is_static = is_static
        self.method_name = method_name
        self.scopes = scopes
        self.is_constructor = is_constructor
        self.is_lambda = is_lambda
        self.label_counter = 0
        self.breakables: list[tuple[str, str, Optional[str]]] = []
        self.active_yield_var: Optional[str] = None
        self.active_switch_label: Optional[str] = None
        self.java_label_bind: Optional[str] = None
        self.pending_java_label: Optional[str] = None
        self.try_labels: list[str] = []
        self.finalizers: list[tuple[str, BlockStmt]] = []
        self.temp_counter = 0
        self.anon_owner_fqcn: Optional[str] = getattr(gc.decl, "_anon_owner", None)
        self.anon_captures: set[str] = set(tr.anon_captures.get(gc.fqcn, []))
        self.anon_outer_this: bool = gc.fqcn in tr.anon_outer_this
        self.single_imports, wildcard, self.static_imports = tr.unit_imports(unit)

    def new_temp(self, prefix: str) -> str:
        self.temp_counter += 1
        p = re.sub(r"[^a-zA-Z0-9_]", "_", prefix)
        return f"__{p}_{self.temp_counter}"

    def has_this(self) -> bool:
        return not self.is_static

    def this_expr(self) -> str:
        if self.is_static:
            return "jNull()"
        if self.is_lambda:
            return 'jGet(__env, "__this__")'
        return "this"

    def outer_this_expr(self) -> str:
        if self.anon_owner_fqcn and self.anon_outer_this and self.has_this():
            return f"jGet({self.this_expr()}, \"__cap___this__\")"
        return self.this_expr()

    def qualified_this_expr(self, qualifier: Optional[str]) -> str:
        if qualifier and self.anon_owner_fqcn:
            owner_simple = self.anon_owner_fqcn.rsplit(".", 1)[-1].split("$")[-1]
            q = qualifier.rsplit(".", 1)[-1]
            if q == owner_simple or self.anon_owner_fqcn.endswith("." + qualifier) or self.anon_owner_fqcn.endswith("$" + qualifier):
                return self.outer_this_expr()
        return self.this_expr()

    def push_scope(self, names: dict[str, str]) -> None:
        self.scopes.append(dict(names))

    def pop_scope(self) -> None:
        self.scopes.pop()

    @property
    def current_scope(self) -> dict[str, str]:
        return self.scopes[-1]

    def declare_local(self, name: str, target_scope: Optional[dict[str, str]] = None) -> None:
        (target_scope if target_scope is not None else self.scopes[-1])[name] = "var"

    def declare_capture(self, name: str) -> None:
        self.scopes[0][name] = "capture"

    def lookup(self, name: str) -> Optional[tuple[str, str]]:
        for sc in reversed(self.scopes):
            if name in sc:
                kind = sc[name]
                if kind == "capture":
                    return ("capture", name)
                if kind == "this_capture":
                    return ("this_capture", name)
                return ("var", name)
        if name in self.anon_captures:
            return ("anon_capture", name)
        return None

    def lookup_names(self) -> set[str]:
        out: set[str] = set()
        for sc in self.scopes:
            out.update(sc.keys())
        out.update(self.anon_captures)
        return out

    def gen_capture_value(self, name: str) -> str:
        bound = self.lookup(name)
        if bound and bound[0] == "capture":
            return f"jGet(__env, {rust_str(name)})"
        if bound and bound[0] == "anon_capture":
            return f"jGet({self.this_expr()}, {rust_str('__cap_' + name)})"
        return rust_ident(name)

    def consume_pending_label(self) -> Optional[str]:
        lab = self.pending_java_label
        self.pending_java_label = None
        return lab

    def new_label(self, prefix: str) -> str:
        self.label_counter += 1
        p = re.sub(r"[^a-zA-Z0-9_]", "_", prefix)
        return f"'{p}_{self.label_counter}"

    def push_breakable(self, kind: str, rust_label: str, java_label: Optional[str]) -> None:
        self.breakables.append((kind, rust_label, java_label))

    def pop_breakable(self) -> None:
        self.breakables.pop()

    def find_breakable(self, java_label: Optional[str], for_continue: bool) -> Optional[str]:
        for kind, rust_label, jl in reversed(self.breakables):
            if java_label is not None and jl != java_label:
                continue
            if java_label is None and kind == "block":
                continue
            if for_continue and kind != "loop":
                continue
            return rust_label
        return None