# SPDX-License-Identifier: GPL-3.0-only
"""Rebuild reviewed API tables offline. Python 3.10+, no crates or network.

python tools/generate-coverage.py --upstream ../miuix --out docs
python tools/generate-coverage.py --upstream ../miuix --check

coverage.tsv holds human assessments. A source match only relocates a link.
"""
import argparse
import csv
import hashlib
import difflib
import sys
import re
from collections import Counter
from functools import cache
from pathlib import Path

REV = "2cbbe8106ba3213f2bbd5d23015d24f99b8599cb"
URL = "https://github.com/compose-miuix-ui/miuix"
BASE = f"{URL}/blob/{REV}/"
DIGEST = "e9cae9ac40fff3500582a6a8cb225414e66324bacbf5a88d522e488c8ed36e1f"
INDEX = Path(__file__).with_name("coverage.tsv")
DECL = re.compile(
    r"^(?:(?:public|open|const|data|enum|value|sealed|inline|annotation|operator|expect|"
    r"actual|abstract|suspend|infix|external|tailrec|fun(?= interface)) +)*"
    r"(fun|val|var|object|interface|typealias|class) +(?:<[^>]+> +)?([\w.]+)")
EXPECT = re.compile(r"^internal expect (val|fun) ([\w?.]+)")
LEVELS = ("对应", "部分", "宿主")


@cache
def read(path):
    return path.read_text(encoding="utf-8-sig")


def check(value, detail):
    if not value:
        raise ValueError(detail)


def inventory(root, upstream, rows):
    def table(name):
        source = read(root / "docs" / f"{name}.md")
        first = [r.split(" | ")[0] for r in source.splitlines() if r.startswith("| [")]
        paths = re.findall(re.escape(BASE) + r"([^#)]+\.kt)", "\n".join(first))
        check(len(set(paths)) == len(paths) == len(first), f"Recheck {name} links")
        return set(paths)

    modules = re.findall(r'^include\(":(miuix-[\w-]+)"\)', read(upstream / "settings.gradle.kts"), re.M)
    files = {p.relative_to(upstream).as_posix() for m in modules
             for p in (upstream / m / "src/commonMain").rglob("*.kt")}
    generated = {p for p in files if p.startswith("miuix-icons-symbol/") and "/kmp/icon/symbol/" in p}
    prefs = {p for p in files if p.startswith("miuix-preference/")}
    covered = table("COVERAGE")
    scope = files - generated - prefs
    check(prefs <= table("PREFERENCES"), "Missing preferences")
    check((len(files), len(generated), len(prefs), len(covered), len(covered & scope))
          == (1158, 920, 20, 100, 94), "Recheck scope and exclusions")
    digest = hashlib.sha256()
    public, internal = {}, {}
    for path in sorted(scope):
        source = read(upstream / path)
        digest.update((path + "\0" + source + "\0").encode())
        for line, s in enumerate(source.splitlines(), 1):
            for rx, where in ((DECL, public), (EXPECT, internal)):
                if m := rx.match(s):
                    where.setdefault(path, []).append((line, m[1], m[2]))
    check(digest.hexdigest() == DIGEST, "Unexpected Kotlin sources. Review changes before repinning.")
    f, a, i = ({r["upstream"] for r in rows if r["page"] == page} for page in "FAI")
    check((len(rows), len(f), len(a), len(i), len(f | a | i)) == (76, 62, 11, 3, 76), "Index rows")
    check(f | a == set(public) - covered, "Public index mismatch " + str((f | a) ^ (set(public) - covered)))
    check(i == set(internal) - covered - f - a, "Internal expect index mismatch")
    check(stats(public.values()) == (167, 529, 469) and sum(len(internal[p]) for p in i) == 7,
          "Review declaration extraction")
    return public, internal


def stats(groups):
    records = list(groups)
    return len(records), sum(map(len, records)), sum(len({d[2] for d in ds}) for ds in records)


@cache
def rust_line(root, path, ident):
    """Resolve a reviewed owner and declaration, including aliases and macro-generated types."""
    check(re.fullmatch(r"(?:(?:desktop/)?src/[\w/]+|examples/material_wgsl)\.rs", path), path)
    private = ident.startswith("!")
    name = ident.lstrip("!")
    module = path.split("/")[1].removesuffix(".rs")
    if not private and not path.startswith("examples/"):
        check(re.search(rf"^pub mod {module};", read(root / "src/lib.rs"), re.M), module)
    parent, _, leaf = name.rpartition("::")
    if parent == module:
        parent = ""
    if parent in ("NavigationBar", "FloatingNavigationBar"):
        check(re.search(rf"^pub type {parent}<[^>]*> = Navigation<",
                        read(root / "src/navigation.rs"), re.M), parent)
        parent = "Navigation"
    src = read(root / path)
    generated = set(re.findall(r"^color_space!\(\s*(\w+)\(", src, re.M))
    access = r"(?:pub\(\w+\) )?(?=fn )" if private else r"pub "
    pattern = re.compile(r"^\s*" + access + r"(?:(?:const|async) )?"
                         r"(?:(?:struct|enum|type|trait|const|fn|use [\w:]+ as) )?"
                         + re.escape(leaf) + r"\b")
    owner, hits = "", []
    for n, s in enumerate(src.splitlines(), 1):
        if re.match(r"^\s*(?:impl\b|pub (?:enum|struct|trait)\b)", s):
            owner = s
        if parent and not re.search(rf"\b{re.escape(parent)}\b", owner):
            if not (parent in generated and "impl $name {" in owner):
                continue
        hit = pattern.match(s)
        if not parent and leaf in generated:
            hit = re.match(rf"^\s*(?:color_space!\()?{leaf}\(", s)
        if name == "TextStyles::default":
            hit = "impl Default for TextStyles" in owner and s.strip().startswith("fn default(")
        if name == "NavSourceShape::Corners":
            hit = "enum NavSourceShape" in owner and s.strip().startswith("Corners(")
        if hit:
            hits.append(n)
    check(len(hits) == 1, f"Check Rust declaration {path}#{ident} {hits}")
    return hits[0]

def review_integrations(root, rows):
    """Use pre-reviewed notes only if all their source anchors exist. Never promote a rating."""
    by_name = {Path(r["upstream"]).stem: r for r in rows}
    motion = read(root / "src/glass/motion_presets.rs").split("impl GlassMotion {", 1)
    check(len(motion) == 2, "Review glass motion presets")
    impl = motion[1].split("\n}", 1)[0]
    check(len(re.findall(r"^    pub (?:const )?fn ", impl, re.M)) == 38 and
          len(re.findall(r"^    pub const [A-Z]", impl, re.M)) == 18, "Review GlassMotion counts")
    detected = []
    symbols = read(root / "src/symbols.rs")
    if re.search(r"^pub mod vector;", symbols, re.M):
        row = by_name["Symbol"]
        row["rust"] += " src/symbols/vector.rs#Symbol::to_image_vector src/symbols/vector.rs#ImageVector::to_svg src/symbols/vector.rs#Symbol::to_inline_svg"
        row["notes"] = ("固定与动态字重均可附带图像描述。`paint_vector` 直接绘制常规字重，"
                        "`to_image_vector` 按指定字重生成独立矢量快照，可导出 SVG。`to_inline_svg` 在没有默认色时继承 `currentColor`。"
                        "快照使用 Rust 路径节点，不提供 Compose 对象或自动镜像。")
        detected.append("vector")
    if re.search(r"^pub mod painter;", symbols, re.M):
        row = by_name["VariableSymbolPainter"]
        path = "src/symbols/painter.rs#VariableSymbolPainter"
        row["rust"] = " ".join(path + "::" + method for method in
                               ("new", "set_weight", "set_weight_with", "set_color_filter", "icon", "paint"))
        row["notes"] = ("可保留画笔并设置字重、颜色、透明度和颜色转换闭包，直接绘制或生成图标组件。"
                        "固有宽度按常规字重计算。画笔由调用方持有，未提供 Compose 的自动记忆和重组机制。")
        detected.append("painter")

    material = read(root / "src/material.rs")
    host = root / "examples/material_wgsl.rs"
    if re.search(r"^pub const MATERIAL_WGSL:", material, re.M):
        fragment = read(root / "src/material/material.wgsl")
        check(all(f"fn miuix_glass_{name}(" in fragment for name in ("sdf", "gradient", "rim", "shadow")),
              "Review the WGSL fragment")
        row = by_name["MaterialAgsl"]
        row["rust"] = ("src/material.rs#MATERIAL_WGSL src/glass_effect/refraction/contour.rs#GlassSilhouette::shader_uniforms "
                       "src/glass_effect/request.rs#StyledGlassMaterialRequest::render_image")
        row["notes"] = ("可拼接 WGSL 片段计算轮廓距离、梯度、边光和轮廓外阴影。宿主负责绑定参数与创建管线。"
                        "未提供可直接拼接的 Android AGSL 源码。")
        detected.append("material-wgsl")
        if host.is_file():
            check("MATERIAL_WGSL" in read(host), "Review the material host example")
            row["notes"] += ("示例演示{examples/material_wgsl.rs#shader_source|拼接着色器}"
                             "和{examples/material_wgsl.rs#profile_bytes|写入 96 字节轮廓参数}。")
            detected.append("material-host")
    else:
        check(not host.is_file(), "Host example exists without MATERIAL_WGSL")
    print("Detected reviewed additions:", ", ".join(detected) or "none", file=sys.stderr)


def render(root, rows, public, internal, page):
    def link(spec, label=None):
        path, ident = spec.split("#")
        n = rust_line(root, path, ident)
        return f"[{label or ident}](../{path}#L{n})"

    found = page == "F"
    entries = [row for row in rows if row["page"] == page]
    groups = [public[row["upstream"]] for row in entries]
    files, total, names = stats(groups)
    check((files, total, names) == ((62, 141, 128) if found else (11, 28, 26)), "Count mismatch")
    levels = Counter(row["review"] for row in entries)
    check(set(levels) == set(LEVELS), "Unexpected scope")
    title = "基础接口与平台差异" if found else "commonMain 公开接口补充对照"
    companion = "[补充对照](ADDITIONAL.md)" if found else "[基础接口与平台差异](FOUNDATIONS.md)"
    functions = [[d for d in group if d[1] == "fun"] for group in groups]
    _, funcs, unique = stats(functions)
    doc = [f"""<!-- SPDX-License-Identifier: GPL-3.0-only -->

# {title}

本文与[组件对照表](COVERAGE.md)、{companion}互补。对照 [Miuix 上游 {REV[:7]}]({URL}/tree/{REV}) 的 `commonMain` 库源码，本页列出 **{files} 个文件、{total} 项公开顶层声明**，其中 {funcs} 项为函数。按文件合并同名项后共 {names} 个名称，其中 {unique} 个为函数名。类成员不单独计入。

- **对应**（{levels["对应"]} 个文件）主要用法有公开入口，调用方式、单位或默认值可能不同。
- **部分**（{levels["部分"]} 个文件）仍有接口或行为差异，详见各行说明。
- **宿主**（{levels["宿主"]} 个文件）需要应用或图形后端接入平台能力。

本页按源码人工分类。链接定位到接口和实现，未移植的行为在各行说明。统计不包含截图实测，不能据此判断像素、动画或性能一致率。"""]
    if not found:
        doc.append("另见[图标清单](SYMBOLS.md)。`Symbol::widget` 默认使用 24 点正方形和图标原色，单色图标回落到黑色。`Icon::new` 按宽高比布局，默认高度 24 点并继承内容色。")
    section, listing = "", {}
    for row in entries + ([] if found else [r for r in rows if r["page"] == "I"]):
        path = row["upstream"]
        file = Path(path).name
        expectation = row["page"] == "I"
        decls = (internal if expectation else public)[path]
        if not (found or expectation):
            # Link each file to its namesake type or function where possible.
            # Keep overloads in their original source order.
            decls = sorted(decls, key=lambda d: d[2] != Path(path).stem)
        first = f"[{file}]({BASE}{path}#L{decls[0][0]})"
        note = re.sub(r"\{([^{}|]+)\|([^{}]+)\}", lambda m: link(*m.groups()), row["notes"])
        check("{" not in note and "}" not in note, file)
        if expectation:
            if section != row["section"]:
                section = row["section"]
                doc.append(RECOUNT)
                doc.append("## 内部平台适配\n\n以下 3 个文件含 7 项 `internal expect`，不计入公开声明。\n")
            for line, _, name in decls[1:]:
                note = note.replace(f"`{name}`", f"[`{name}`]({BASE}{path}#L{line})")
            doc[-1] += f"\n- {first} 的 {note}"
            continue
        if section != row["section"]:
            section = row["section"]
            head = "" if found else "公开顶层声明 | "
            doc.append(f"## {section}\n\n| Kotlin 文件 | {head}Rust 入口 | 范围 | 用法与差异 |\n"
                       + "|" + " --- |" * (4 if found else 5))
        refs = "、".join(link(item) for item in row["rust"].split())
        check(refs and "!" not in row["rust"], file)
        seen, items = Counter(), []
        for index, (number, _, name) in enumerate(decls):
            seen[name] += 1
            if not index:
                if not found or name != Path(path).stem:
                    items.append(f"`{name}`")
            else:
                count = "" if seen[name] == 1 else f"（{seen[name]}）"
                items.append(f"[{name}{count}]({BASE}{path}#L{number})")
        text = "、".join(items)
        if found and text:
            listing[file] = f"- `{file}`　{text}"
        extra = "" if found else text + " | "
        doc[-1] += f"\n| {first} | {extra}{refs} | {row['review']} | {note} |"
    if found:
        doc.append("<details>\n<summary>Kotlin 声明索引</summary>\n\n首项声明见表格首列。名称与文件名不同时在此补列，同名项按源码顺序编号。")
        doc.extend(["\n".join(listing[k] for k in sorted(listing)), "</details>"])
    result = "\n\n".join(doc) + "\n"
    addresses = re.findall(re.escape(BASE) + r"[^)]+#L\d+", result)
    check(len(addresses) == len(set(addresses)) == total + (0 if found else 7), "Lost Kotlin links")
    print(title, files, total, names, dict(levels), "Rust links", result.count(".rs#L"), file=sys.stderr)
    return result


RECOUNT = """## 如何复算

按 `settings.gradle.kts` 中的 `miuix-*` 库模块扫描 `src/commonMain`。共 1,158 个 Kotlin 文件，排除 `miuix-icons-symbol` 下 `kmp/icon/symbol/` 的 920 个生成实体，以及[偏好组件表](PREFERENCES.md)已列出的 20 个 `miuix-preference` 文件，剩 218 个。示例和文档应用不在库模块内。

仅按表格首列的上游路径计数。组件表 100 个文件中有 2 个位于 `desktopMain`，4 个属于已排除的偏好组件，计入 94 个。基础表另有 62 个，两表无交集。余下 62 个文件中，11 个含公开声明，3 个含内部平台约定，48 个均无上述声明。导航模块 `miuix-nav` 的 39 个文件中，7 个在组件表、13 个在基础表，其余 19 个均属内部实现。`miuix-material` 的 22 个文件依次为 7、12、3 个。

在上述 218 个文件中，**167 个文件共声明 529 项公开顶层接口，按文件和名称去重为 469 个**。计入默认公开的顶层声明、重载和需显式启用的接口。复核时在仓库根目录运行 `python tools/generate-coverage.py --upstream ../miuix --check`，将 `../miuix` 替换为指定版本的上游源码目录。"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--out", type=Path, help="Output directory. Omit for a read-only check of docs/")
    parser.add_argument("--check", action="store_true", help="Compare without writing")
    parser.add_argument("--diff", action="store_true", help="Print a unified diff without writing")
    args = parser.parse_args()
    with INDEX.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    public, internal = inventory(args.repo, args.upstream, rows)
    review_integrations(args.repo, rows)
    docs = {name + ".md": render(args.repo, rows, public, internal, name[0])
            for name in ("FOUNDATIONS", "ADDITIONAL")}
    target = args.out or args.repo / "docs"
    stale = []
    for name, new in docs.items():
        path = target / name
        old = read(path) if path.is_file() else ""
        if old == new:
            continue
        stale.append(name)
        if args.diff:
            before = f"a/docs/{name}" if path.is_file() else "/dev/null"
            delta = difflib.unified_diff(old.splitlines(True), new.splitlines(True), before, f"b/docs/{name}")
            sys.stdout.writelines(delta)
        elif args.out and not args.check:
            target.mkdir(parents=True, exist_ok=True)
            path.write_bytes(new.encode("utf-8"))
            print("Updated", path, file=sys.stderr)
    if args.check or not (args.out or args.diff):
        check(not stale, "Regenerate " + ", ".join(stale))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from error
