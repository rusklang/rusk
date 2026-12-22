# 入出力と文字列

## 標準入力と標準出力

`wt` は値を左から順に評価・出力し、項目間に空白を入れます。`wt;` は改行だけを出力します。`wr` は項目間の空白を入れて末尾の改行を省きます。`wf` は改行の直後に標準出力をフラッシュします。`Bool` の場合、`true` は `Yes`、`false` は `No` になります。

`in n: Int;` は新しい整数変数を宣言し、標準入力から空白区切りの10進整数を読みます。先頭に `+` または `-` を付けられます。入力が足りない場合、不正な整数、範囲外の整数では、宣言された名前の位置を診断して終了コード `1` で終了します。

```rusk
in a: Int, b: Int;
wt a + b;
```

この例に `3 -2` を入力すると、`1` を出力します。

## 一括処理と対話型の問題

既定では一括入力を想定し、読み取りのたびに出力をフラッシュしません。対話型のプログラムは、ファイル冒頭で最初の文や関数定義より前に `#interactive` を1行で書くと、入力を待つ前に出力をフラッシュします。指定の前にコメントや空行を置けます。`compile` と `transpile` の両方に適用されます。

```rusk
#interactive
wt "Enter a number:";
in n: Int;
wt n * 2;
```

## 配列と複数の値の入力

`in a, b: Int;` と書けば、同じ型の変数をまとめて宣言して左から順に読み込めます。`in n: Int, a(n), b(n): Vec<Int>;` のように、長さは変数ごとに指定します。

繰り返し配列と配列入力では、長さが負なら `negative array length`、64ビット版の上限（2⁵⁹ − 1 要素）を超えると `array length out of range` を報告します。実際に確保できる長さは要素型と利用可能なメモリにも依存します。

`in flag: Bool;` は `Yes`・`true`・`1` を真、`No`・`false`・`0` を偽として読みます。大文字小文字を区別し、それ以外のトークンは `invalid boolean input` になります。`in flags(n): Vec<Bool>;` は同じ規則で n 個読みます。`Vec<Char>` の入力は空白を飛ばしながら1文字ずつ読みます。

`in c: Char;` は先頭の空白を飛ばし、ASCIIの1文字を読みます。`read_line()` は現在位置から改行までを読みます。直前のトークンに続く空白は行に含まれ、直後が改行なら空文字列を返します。末尾の LF と、行末の CR 1文字は結果から取り除きます。読み始めが EOF なら実行時エラーです。

`rd n, values(n);` は宣言済みの変数に左から順に読み込みます。この例では最初に `n` を更新し、その個数の整数で `values` を置き換えます。`rd` も、入力先の型に対応する読取関数を使います。スカラー、長さ指定付きの配列、タプルやグラフなどを読み直せます。

`in words(h): Vec<Str>;` は空白区切りの文字列を h 個読みます。`in grid(h, w): Vec<Vec<Int>>;` は h 行 w 列の整数を行順に読みます。各次元の長さは左から一度ずつ評価し、読み込み前にすべての長さを検査します。`grid[i][j] += 1;` で要素を更新できます。`let copy = grid;`、反復リテラル、配列への追加では、内側の配列や文字列も独立してコピーします。入れ子配列の比較は各階層での辞書順です。

`try_read::<T>()` は引数なしで読み取れる型 T の値を `Option<T>` で返します。`Int`、`Int128`、`BigInt`、`Float`、`Char`、`Bool`、`Str`、読み取り可能な要素のタプルなどが対象です。空白を読み飛ばして入力の終端に達すると `None` を返し、指定の型で読めないトークンは通常の入力と同じエラーになります。最初の値を読み始める前に EOF なら `None` です。タプルの途中で入力が尽きた場合はエラーになります。

## 独自の型を読み書きする { #custom-io }

引数なしの `in`・`rd` と `try_read` は、入力先の型が実装した `Readable` の `read()` を呼びます。ジェネリック関数で型引数 `T` の値を読み取る場合は `T: Readable` と宣言します。

次の例では座標の組を EOF まで読みます。`Writable` の `write` は 1 項分を出力するので、末尾の改行は外の `wt` に任せます。

```rusk
struct Point { x: Int; y: Int; }
impl Readable for Point {
    fn read() -> Self {
        in x, y: Int;
        return Point { x: x, y: y };
    }
}
impl Writable for Point {
    fn write(self) { wr self.x, self.y; }
}
while let Some(p) = try_read::<Point>() {
    wt p;
}
```

入力が `1 2 3 4` なら、`1 2` と `3 4` の 2 行になります。最後に空白だけが残った場合、`try_read` は `read()` を呼びません。1 回の読み取りで入力位置を進めない関数を EOF まで繰り返すと、同じ入力を見続けるので注意してください。

## 引数を付けて読み取る

`in g(n, m, weighted: true): Graph;` は `Graph::read(n, m, weighted: true)` を使います。自作の型でも、型の `impl` に引数を取る `read` を定義できます。戻り値はその型自身です。引数は左から一度ずつ評価します。

```rusk
struct Score { value: Int; }
impl Score {
    fn read(k: Int, *, offset: Int = 0) -> Self {
        in n: Int;
        return Score { value: k * n + offset };
    }
}
in a(3, offset: 1): Score;
wt a.value;
```

入力が `4` なら `13` を出力します。`in rows(2, 3): Vec<Score>;` では外側の長さが 2 で、各要素を `Score::read(3)` で読み取ります。配列の内側に渡す長さは非負の `Int` の値引数です。内側の関数で名前付き引数や `ref` 引数を使う場合は、要素ごとにループ内で読み取ってください。

### 出力とコピー

`wt` と `wr` は各項目に `Writable` の `write(self)` を使います。`self` は値のコピーです。ベクターとタプルは各要素が `Writable` を実装していればそのまま出力できます。タプル全体に独自の書式を付ける場合は、[構造体で包む例](../tests/cases/tuple_writers/main.rusk) を参照してください。

出力時に呼び出し元の変数を更新する必要がある型は `WritableMut` の `write_mut(ref self)` を実装します。この場合、出力する項目は変数に限ります。両方を実装した型の通常の出力では `Writable` を優先します。ジェネリック関数では宣言した制約に従います。[出力の例](../tests/cases/trait_output/main.rusk) の `advance<T: WritableMut>` は同じ変数を 2 回出力し、1 回目の更新が 2 回目の値に反映されます。

## 文字と文字列

文字リテラルは単引用符で囲みます。ASCII文字1個、またはエスケープ `\n`、`\r`、`\t`、`\0`、`\\`、`\'`、`\"` を指定できます。改行文字は `\n` で書きます。

`Str` は ASCII 文字列です。`in word: Str;` は空白を飛ばして1トークンを読み、非 ASCII の入力は実行時エラーになります。`"abc"` や `""` で文字列を作り、文字列リテラルでは文字リテラルのエスケープに加えて、JSON の `\/`・`\b`・`\f`・`\uXXXX` も使えます。`\uXXXX` は16進数4桁で ASCII の範囲を指定します。`word.len()` または `len(word)` は文字数、`word[i]` は `Char` を返します。添字は0始まりで、`-1` は末尾です。`word[i] = c` は指定位置の文字を更新します。範囲外の添字は実行時エラーになります。`wt word;` は文字列を出力します。通常の代入や引数渡しでは文字列をコピーし、`ref` 仮引数からは文字列全体を置き換えられます。

## 型変換と文字列の操作

`Int()`・`Bool()`・`Char()`・`Str()` の初期値は順に `0`・`false`・NUL・空文字列です。`Str(letters)` は `Vec<Char>` の内容を独立した文字列にコピーします。`Char(text)` は長さ1の文字列を1文字に変換し、それ以外の長さなら実行時エラーになります。

`Str(n)` は整数を符号付き10進表記に変換し、`Int(text)` は文字列全体を10進整数として読みます。先頭の `+`・`-` と先頭のゼロに対応し、空白・数字以外の文字・範囲外の値は実行時エラーになります。`Str(flag)` は `"Yes"` または `"No"`、`Str(c)` は NUL を含めて長さ1の文字列です。

`Int(text)` は空文字列、符号だけの文字列、数字以外の文字を `invalid integer conversion` として拒否します。桁を左から読み、途中で符号付き 64 ビットの範囲を超えた時点で `integer conversion out of range` になります。標準入力から `Int` を直接読む場合の診断はそれぞれ `invalid integer input` と `integer input out of range` です。EOF は別に扱います。

`contains(a, x)` は `a.contains(x)` とも書けます。配列では等しい要素を検索し、`["abc"].contains("bc")` は偽です。文字列では1文字または部分文字列を検索し、`"abc".contains("bc")` は真です。空文字列はすべての文字列に含まれます。配列の `a.find(x)` は等しい最初の要素の添字を `Some(i)` として返し、見つからなければ `None` を返します。

文字列同士、または要素型が同じ配列同士の `a + b` は独立した連結結果を返します。`a += b` は末尾に追加し、`a += a` は元の内容を2回並べます。`push_back` または `push` は文字列に1文字、配列に1要素を追加します。

`Char` に `Int` を加減すると文字が移動し、文字同士を引くとコードの差が `Int` で得られます。`Char(n)` と文字の加減算は結果が 0〜127 の範囲外なら実行時エラーになります。`Int(c)` は文字のコード、`Int(flag)` は偽なら 0、真なら 1 です。標準型の `Bool(x)` は条件式と同じ真偽判定を使います。ただし `Option` には `Bool(x)` を使えません。明示的に判定するには `x.is_some()` を使います。

### Into と From

`Into<D>` は変換元に、`From<S>` は変換先に実装します。`let n: Int = true.into();` は代入先から変換先を推論します。変換先が複数ある場合は `Int::from(true)` のように型名を指定することもできます。

```rusk
struct Score {
    points: Int;
}
impl Into<Int> for Score {
    fn into(self) -> Int {
        return self.points;
    }
}
fn cast<S: Into<D>, D>(x: S) -> D {
    return D(x);
}
let score = Score { points: 42 };
let n: Int = cast(score);
wt Int(score), Int::from(score), n;
```

この例は `42 42 42` を出力します。型パラメーターを変換先にした `D(x)` は `Into<D>` の実装を使います。`fn as_type<T>(x: Int) -> T where Int: Into<T>` のように、変換元が決まっていても必要な制約を宣言します。`D::from(x)` を使う関数は変換先に `D: From<S>` を要求します。

`Int`、`Int128`、`Float`、`Bool`、`Char`、`Str`、`BigInt` は変換元の `Into` に応じて `From` を提供します。独自型を変換先にするときは、その型に `From` を実装できます。独自型の条件判定は `Truth`、明示的な `Bool(x)` は `Into<Bool>` で定義します。変換に伴う数値範囲や文字列の検査は従来の関数と共通です。

[独自型を使った例](../tests/cases/trait_conversion/main.rusk) と [標準型の変換一覧](../tests/cases/trait_conversion_table/main.rusk) も参照してください。
