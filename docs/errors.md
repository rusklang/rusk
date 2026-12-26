# エラーと制限事項

## 診断の読み方

通常の診断は標準エラー出力に `ファイル名:行:列: メッセージ` の形で出ます。行と列は 1 から始まります。以下の例ではソースを `main.rusk` とし、ファイル名の前に付くディレクトリは省略します。実際にコードを変更すると行や列も変わります。

| どこで失敗するか | 終了コード | 確認すること |
|---|---|---|
| コマンドの解釈 | 2 | `rusk compile --help` などで必要な引数と選べる値を確認する |
| ソースの読み取り、構文解析、型検査 | 1 | 最初のエラー位置から確認し、具体化の呼び出し元をたどる |
| Clang の起動・リンク | 1 | `CLANG` の設定、入力パス、出力先の権限を確認する |
| 生成したプログラムの実行中の Rusk の検査 | 1 | 実行時の入力と、表示された位置での型・値を確認する |

ジェネリック関数やラムダでは、最初の位置に続いて、必要な制約の宣言や呼び出し元が表示されることがあります。例えば `any` に `Bool` を返さない関数を渡した場合は、まず自分のコードで `any` を呼んだ行を確認してください。`<stdlib/...>` は実行ファイルに組み込んだ標準ライブラリ内の関連位置です。

コンパイルエラーならソースを直してから実行ファイルを作り直します。変換に失敗しても以前のファイルが残る場合があります。`rusk compile main.rusk -o main && ./main` と書くと、ビルドに成功した場合だけ実行できます。実行時エラーの前に出力した内容は取り消されません。

## コンパイルエラー

### 配列の末尾カンマ

```rusk
wt [1, 2,];
```

```text
main.rusk:1:10: syntax error: unexpected "]"
```

配列の最後のカンマを取り除いて `[1, 2]` とします。末尾カンマの可否は [文法一覧](grammar.md) で調べられます。

### 古い共有記法

```rusk
let a := 1;
```

```text
main.rusk:1:8: syntax error: unexpected "="
```

新しい変数に値を格納する場合は `let a = 1;` とします。

### スコープ外の名前

```rusk
let x = 1;
wt missing;
```

```text
main.rusk:2:4: undefined variable 'missing'
```

つづり、宣言の位置、変数を宣言したブロックの範囲を確かめます。この例では `wt x;` なら宣言済みの値を出力できます。

### 初期化していない変数

```rusk
let x: Int;
wt x;
```

```text
main.rusk:2:4: variable used before initialization: 'x'
```

宣言時に初期値を与えるか、読み取りまでに必ず `x = 0;` や `rd x;` を実行します。条件分岐の片側だけで代入すると、未初期化で到達できる経路が残ります。

### 型の不一致

```rusk
let x: Bool = 1;
```

```text
main.rusk:1:5: expected Bool, got Int
```

`expected` の後が必要な型、`got` の後が渡した値の型です。条件の真偽変換は通常の代入には適用されません。`true` または `1 != 0` を使います。

### ジェネリック関数の引数が一致しない場合

```rusk
fn same<T>(a: T, b: T) {}
same(1, true);
```

```text
main.rusk:2:1: no matching overload of 'same' for (Int, Bool)
main.rusk:2:9: candidate at main.rusk:1:4: parameter 'b' expects Int, got Bool
```

1 行目は呼び出し位置を示します。2 行目の先頭は型が合わない `true` の位置で、`candidate at` の後は関数の宣言位置です。第 1 引数の `1` から `T` が `Int` に決まるため、`b` にも整数が必要です。

ユーザー定義の候補について、引数の型の違いや推論できない型・定数パラメーターを説明できる場合は最大 3 件を宣言順に表示します。

### ref に式を渡した場合

```rusk
fn bump(ref x: Int) { x += 1; }
bump(1);
```

```text
main.rusk:2:6: argument 1 of 'bump' must be a variable for a 'ref' parameter
```

`let n = 1; bump(n);` のように更新先の変数を用意します。配列の要素を直接渡せない場合は、いったん変数に取り出して更新し、配列に書き戻します。

### 同じ変数の重複参照

```rusk
fn swap(ref x: Int, ref y: Int) {}
let n = 3;
swap(n, n);
```

```text
main.rusk:3:9: variable 'n' is passed by ref more than once in this call
```

別々の変数を渡します。一方の引数を読み取るだけなら、その仮引数を通常の値渡しにできるか検討してください。

### match の不足

```rusk
wt match Some(1) { Some(n) => n, };
```

```text
main.rusk:1:4: non-exhaustive match; missing: None
```

`None => 0,` などを追加して、型が取り得る全ての場合を扱います。ガード付きの枝は、ガードが偽になる可能性があるため、網羅性の証明には使えません。

### 到達しない腕

```rusk
let x=true;
wt match x { _ => 0, true => 1, };
```

```text
main.rusk:2:22: unreachable match arm
```

`true` の腕を先に置きます。先頭の `_` はどんな値も処理します。

### 同じ名前の異なる型

```rusk
enum Item { A }
fn take(x: Item) {}
{ enum Item { A } take(Item::A); }
```

```text
main.rusk:3:24: argument 1 of 'take' expects Item, got Item
main.rusk:1:6: expected enum declared here
main.rusk:3:8: argument enum declared here
```

関数が受け取るのは 1 行目の `Item` です。3 行目のブロック内では同名の列挙型を新しく宣言したため、引数の `Item::A` は別の型です。両者に同じ型を使う場合はブロック内の宣言を取り除きます。

### 候補ごとに異なる束縛

```rusk
let a=Some(1);
wt match a { Some(n) | None => 1, };
```

```text
main.rusk:2:24: or-pattern alternatives must bind the same names with the same types
```

`None` からは `n` を取り出せません。使わない名前なら `Some(_)` にします。名前が必要なら [腕を分けます](patterns.md)。

## 実行時エラー

### 不正な入力

次のプログラムに `xyz` と改行を入力した場合です。

```rusk
in x: Int;
wt x;
```

```text
main.rusk:1:4: invalid integer input
```

整数を文字列として受け取っていないか、配列長と実際に読み取った個数が一致しているかを確認します。値が範囲外なら `integer input out of range`、必要な値の前で入力が尽きると `unexpected EOF` になります。EOF で自然に終了するループには `try_read::<Int>()` を使えます。

### 配列の範囲外

```rusk
let a = [7, 8];
wt a[2];
```

```text
main.rusk:2:5: array index out of range
```

長さを `n` とすると有効な添字は `-n` 以上 `n` 未満です。最後の要素は `a[-1]` で取得できますが、空の配列には有効な添字がありません。

### ゼロ除算

```rusk
wt 1 / 0;
```

```text
main.rusk:1:6: division by zero
```

整数の除算と剰余では、計算する前に除数がゼロでないことを確認します。

### 整数の範囲外

```rusk
wt 9223372036854775807 + 1;
```

```text
main.rusk:1:24: integer overflow
```

この場合は `9223372036854775807i128 + 1i128` とすれば結果が収まります。結果を後で変換しても計算途中のオーバーフローは防げません。

### 負の整数指数

```rusk
wt 2 ** -1;
```

```text
main.rusk:1:6: negative integer exponent
```

実数の累乗が必要なら `2.0 ** (-1.0)` とします。

### 空の Option

```rusk
let x = None::<Int>();
wt x?!;
```

```text
main.rusk:2:5: absent Option value
```

値がない場合の動作を `if let` や `match` で定めるか、`x ?? 0` のように代替値を用意します。

### アサーション

```rusk
assert(false);
```

```text
main.rusk:1:1: assertion failed
```

標準ライブラリの関数で発生した場合は、呼び出し位置で渡した添字、区間、入力の大きさなどが関数の前提を満たすか確認します。

### zip の長さが違う

```rusk
let v = [1, 2];
wt zip(v, [3]).to_vec();
```

```text
main.rusk:2:16: zip inputs have different lengths
```

一方だけが終わった位置で検出します。入力列の長さをそろえてください。

## 処理系の上限

| 検査対象 | 0.3.1 の上限 | 対処 |
|---|---|---|
| ファイルの読み込み | 起点を含む include の深さ 128 | 依存を整理し、循環を解消する |
| 構文解析 | 括弧類の入れ子と式の深さは各 128、1 ブロック 1,024 文 | 長い式を中間変数に分け、処理を関数に取り出す |
| ジェネリック関数の具体化 | 新しい宣言と型・値引数の組を 256 個まで。既存の組の再利用は数えない | 型や値引数が再帰のたびに変化していないか確認する |
| トレイトの制約 | 親の探索は深さ 128、実装をたどる証明は深さ 64 まで。循環も検査 | 親の指定や条件付き実装が同じ条件を要求し続けていないか確認する |
| 等値比較の自動生成 | 具体化した型 256 個まで | 比較対象の構造を簡単にする |
| 型の大きさ | 具体化時の型引数などの検査で、一つの型の構成要素 16,384 個まで | 大きいタプルを再帰的に複製する型定義を見直す |
| 型引数のある構造体などの配置 | 具体化数 256、展開の深さが 64 に達すると拒否 | 再帰のたびに型が大きくなる定義を避ける |
| パターンの組み合わせ | 一回の探索が 100,000 ステップを超えるか、深さが 256 に達すると拒否 | 不要な場合分けを `_` にまとめる |

関数、等値比較、構造体の具体化はそれぞれ別に数えます。型引数を増やし続ける再帰がコンパイル時のメモリを使い切る前に診断するためです。

配列を生成するときの長さは 0 以上 2⁵⁹ − 1 以下です。両出力で最大幅のスカラー `Int128` でも要素のバイト数が符号付き 64 ビットに収まる共通上限です。負の長さは `negative array length`、上限超過は `array length out of range`、実際の確保失敗は `array allocation failed` です。配列に実際に確保できる要素数や関数呼び出しの再帰の深さは、利用環境のメモリやスタックにも依存します。
