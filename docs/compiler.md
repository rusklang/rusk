# コンパイラの構成と設計判断

## 小さなプログラムを追う

`examples/hello.rusk` の内容は次の 1 文です。

```rusk
wt 42;
```

`rusk transpile examples/hello.rusk` で LLVM IR を、`rusk transpile --target cpp examples/hello.rusk` で C++20 を生成できます。どちらも `42` と改行を出力します。途中の表現は Rust の単体テスト `cargo test --locked lowers_written_integer_through_each_stage` で確認できます。

| 段階 | この例で保持する情報 | 読み始めるファイル |
|---|---|---|
| ソース | ファイル、行、列。数値の開始位置は 1 行 4 列 | `src/source.rs` |
| CST（具象構文木） | 字句と文法の生成規則に従った構造 | `rusk.par`、`src/syntax/parser.rs` |
| AST（抽象構文木） | `Statement::Write` の引数は文字列 `42` と位置を持つ `Expression::Number` | `src/syntax/ast.rs`、`src/syntax/ast/lower.rs` |
| HIR（高水準中間表現） | 出力項は型の決まった `Value::Int(42)`。利用者定義の出力関数は不要 | `src/hir/ir.rs`、`src/hir/lower.rs` |
| LIR（低水準中間表現） | `'4'`、`'2'`、改行を 1 文字ずつ書く 3 命令。ローカル変数は不要 | `src/lir/ir.rs`、`src/lir/lower.rs` |
| 生成コード | LLVM は `@putchar`、C++ は `std::putchar` に文字コードを渡す | `src/codegen/llvm.rs`、`src/codegen/cpp.rs` |

LLVM IR の出力部分は次のようになります。整数の 42 を渡すと文字 `*` になるため、十進表示に必要な文字コードを渡します。

```llvm
call i32 @putchar(i32 52)
call i32 @putchar(i32 50)
call i32 @putchar(i32 10)
ret i32 0
```

入力から得た `Int` はコンパイル時に桁が決まりません。`src/lir/integer_output.rs` には符号を扱う関数と桁を出力する関数の本体が LIR で書かれています。必要なときに `lir::lower` が追加します。最小負数の絶対値は符号付き 64 ビットに収まらないため、符号の出力後はビット列を符号なしの大きさとして扱います。`Operation::Write` が受け取るのは `CharOperand` 一つです。数値や真偽値の表記を両出力先で個別に実装せずに済みます。

## ファイルの読み込みと構文解析

`src/main.rs` が [コマンド](cli.md) を選び、`src/compiler/source_loader.rs` が起点から `include` をたどります。処理中のパスと完了したパスを分けることで、循環と同じファイルの再取り込みを区別します。位置は `SourceFiles` に登録したファイルを指すため、取り込み先のエラーを元の行に戻せます。`dependencies` は依存ファイルの収集で止まり、コード生成ではさらに `src/compiler/stdlib.rs` が組み込みの宣言を加えます。

`build.rs` が Parol からパーサーと文法トレイトを生成します。文法を変更するときは `rusk.par` を編集し、`OUT_DIR` 内の生成物には手を加えません。`src/syntax/parser/layout.rs` はコメントや字句の配置が必要な処理でも使います。整形器はファイル単位で動作し、取り込み先や型が解決できない編集中のプログラムにも使えます。

`src/syntax/ast/lower.rs` でメソッド記法の受け手を呼び出しに組み込み、`rep` の範囲を整理し、論理演算を条件分岐に変換します。`a && b` の右辺を真の場合にだけ評価する構造にしておけば、後段で引数を先に評価してしまうことを防げます。構文上の由来や位置は診断に残します。文法変更時は [EBNF](grammar.md) も更新します。

## HIR で確定すること

`src/compiler.rs` の `Compilation::transpile` が共通の処理順を定めます。`hir::lower` では名前を解決し、ローカル変数に識別子を割り当て、型と呼び出す関数を決めます。HIR にはループや `match`、代入先のフィールドや添字などの構造が残ります。

| 実装 | 主な責務 |
|---|---|
| `src/hir/lower/functions`、`generics.rs` | 宣言と仮引数、型引数の束縛、必要な具体化 |
| `src/hir/lower/calls.rs` と `calls/` | オーバーロード、既定値、特殊な組み込み操作、引数の検査 |
| `src/hir/lower/lambdas.rs` と `lambdas/` | 関数値と捕捉した値の処理 |
| `src/hir/lower/records.rs`、`enums.rs`、`patterns.rs`、`matches/` | フィールドの型とアクセス、バリアント、分岐で導入する名前 |
| `src/hir/lower/assignment.rs`、`indexed_update.rs` | 代入先と演算の選択、添字付き更新 |
| `src/hir/flow.rs`、`src/hir/borrowing.rs` | 後続の文への到達、ループ脱出、引数に対する書き込みの調査 |

通常の引数は [値渡し](semantics.md) です。実装では、書き込みのない一部の引数を読み取り用に借りて渡せます。`borrowed_parameters` は明示的な `ref` を含む関数ではこの最適化を避けます。同じ変数が値引数と `ref` 引数の両方に渡った場合にも、値引数には変更前の値を残すためです。利用者が書く `ref` と最適化による引数の受け渡しを区別してください。

## LIR の基本ブロックと記憶領域

`src/lir/ir.rs` の `Program` は入口、関数群、レコードの配置情報を持ちます。各関数のローカル変数は `LocalId` で、基本ブロックは `BlockId` で指定します。ローカル変数には再代入できます。各基本ブロックは順に実行する `Operation` の列と、末尾の `Terminator` 一つで構成されます。

| 終端 | 意味 |
|---|---|
| `Jump` | 指定したブロックに移る |
| `Branch` | 条件に従って 2 つの行き先の一方へ移る |
| `Return` | 必要なら値を返して関数を終える |
| `Fail` | `RuntimeError` に対応する診断を出して停止する |
| `Unreachable` | 通常の実行では到達しない位置を示す |

`src/lir/lower/storage.rs` は具体化した構造体とタプルにレコード番号を割り当てます。`Option<T>` は要素数 0 または 1 の列として扱えます。データを伴う列挙型の例は `lowers_enum_matching_before_target_selection` で検査します。タグと格納領域を持つ値を作り、タグを調べて対応する要素を取り出すまでが両経路に共通です。

`src/lir/lower/initialization.rs` は各ブロックの宣言・書き込み・読み取りを記録し、合流する経路を調べます。`arithmetic.rs` はオーバーフローや不正な演算を扱い、`input.rs` と `decimal.rs` は読み取りや数値変換を扱います。異常系を調べるときは [エラー例](errors.md) の位置、終了コード、診断の順で照合します。

## 配列と標準ライブラリの境界

動的配列の記憶領域は `Vec<T>` に集約しています。コンパイラは要素型の推論、読み書き先の特定、範囲検査、領域確保、要素の破棄を担います。`clear` と `resize` は [ベクターの標準関数](library/api.md) として Rusk で記述し、イテレーターとセグメント木も同じ配列を使います。要素型ごとに専用の命令を増やさず、両出力で添字の評価順と診断位置を揃えています。

`Array<T, N>` は要素数が型に含まれるため、関数の引数で長さを静的に検査できます。`BitVec` と `Bits<N>` はビットをまとめて格納し、ワード単位で演算します。これらは `Vec` と異なる制約や用途を持つ型です。

通常の代入ではユーザー定義の `__copy__` を呼びません。配列をコピーするたびにユーザーの処理が実行されると、コピーの省略で副作用の回数が変わるためです。明示的にその処理を使うときは `copy(value)` を呼びます。標準関数の内部で `copy` を呼ぶ箇所にも、この区別が適用されます。

## 最適化と出力先

1. `validate_control_flow` でジャンプ先などの整合性を検査します。
2. `src/lir/control_flow.rs` で命令のないジャンプだけのブロックをたどり、行き先を短縮します。空の無限ループは消さずに残します。
3. `src/lir/reachability.rs` で入口から到達する呼び出しとレコードを追い、不要な定義を除きます。別のレコードのフィールドにだけ現れる型も必要です。
4. `llvm::generate` または `cpp::generate` を呼び出します。共通の処理は `compile -O0` でも行われます。`-O0` と `-O2` はその後に呼び出す Clang の指定です。

LLVM 経路では `src/codegen/llvm/` に入力用の IR、配列、レコード、実行時診断の実装があります。`compile` は生成した文字列を Clang の標準入力へ送り、`-x ir` と `-lm` を指定します。C++20 経路では `src/codegen/cpp/runtime.hpp` と必要なレコードの定義を組み込みます。`compact.rs` が短縮表記を扱います。実行ファイルのビルドに必要な環境と提出手順は [CLI](cli.md) にまとめています。

## 変更するときの切り分け

- 片方だけが誤る場合は、同じ入力と同じ LIR 命令を両生成器で比べます。LLVM なら最適化の有無、C++ なら通常版と短縮版の差も調べます。
- 両方が誤る場合は、まず HIR で選ばれた関数と評価順を確認し、次に LIR の分岐、コピー、破棄を追います。`src/compiler.rs` のテストのように中間表現の不変条件を直接検査できます。
- 新しい演算や型では通常例のほか、空、上限・下限、短絡して実行されない枝、同じ値を二つの経路から更新するケースを加えます。[検証と配布](release-candidate.md) から検査の範囲を選べます。
