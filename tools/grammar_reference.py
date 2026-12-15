"""Keep the EBNF in the language reference synchronized with the parser."""
import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
PAGE = ROOT / "docs/grammar.md"
SECTIONS = (
    ("Rusk", "ファイルと宣言", "まず Rusk から Item、Statement の順にたどります。型名の中には型引数やコンパイル時の値も書けます。"),
    ("Statement", "文と型定義", "CommonStatement は値を返せるブロックの中にも書ける文です。構造体のフィールドはセミコロン、列挙子はカンマで区切ります。"),
    ("Declaration", "変数、代入、入出力", "代入先には変数名から始まる添字やフィールドを指定できます。分解代入の左辺は二つ以上の代入先をまとめたタプルです。"),
    ("Condition", "条件とパターン", "Pattern の縦棒は候補の区切りです。式中の BitOr とは異なり、左右の整数を計算しません。"),
    ("Iteration", "ループとブロック", "LoopLabel はループの前に付けます。do の末尾はセミコロンか else ブロックのどちらかです。"),
    ("Expression", "式と演算子", "優先順位の低い側から並んでいます。右側で同じ規則を呼ぶ形と、同じ段階を繰り返す形の違いは [演算子一覧](operators.md) で確認できます。"),
    ("Primary", "基本式、分岐、呼び出し", "値を返す match の各枝は、ブロックで終わる場合を除いて末尾にカンマが必要です。通常の呼び出しの引数リストには末尾カンマを付けません。"),
    ("StructKeyword", "キーワードとリテラル", "キーワードの直後に英数字またはアンダースコアが続くときは、識別子の途中で区切りません。数値の符号は単項演算子や負数パターンとして別に扱います。"),
)


def productions(text):
    # Parol attaches labels to CST children. Drop only those annotations.
    body = text.split("\n%%\n", 1)[1]
    rule = []
    for line in body.splitlines():
        if not line.strip() or line.lstrip().startswith("//"):
            continue
        rule.append(line.strip())
        if not line.rstrip().endswith(";"):
            continue
        name, rhs = " ".join(rule).split(":", 1)
        name = name.strip()
        rhs = re.sub(r"(?<=\w)@\w+", "", rhs.strip())
        yield name, f"{name} = {rhs[:-1].strip()} ;"
        rule.clear()
    if rule:
        raise ValueError(f"unterminated production: {rule}")


def reference():
    groups = iter(SECTIONS)
    section = next(groups)
    blocks = []
    for name, production in productions((ROOT / "rusk.par").read_text()):
        if section and name == section[0]:
            if blocks:
                blocks.append("```\n")
            _, title, description = section
            blocks.append(f"## {title}\n\n{description}\n\n```ebnf")
            section = next(groups, None)
        blocks.append(production)
    if section:
        raise ValueError(f"missing section start: {section[0]}")
    return "\n".join(blocks) + "\n```\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    before = PAGE.read_text()
    marker = "<!-- generated from rusk.par -->\n"
    intro, _ = before.split(marker)
    after = intro + marker + "\n" + reference()
    if args.write:
        PAGE.write_text(after)
    elif before != after:
        parser.error("run python3 tools/grammar_reference.py --write")


if __name__ == "__main__":
    main()
