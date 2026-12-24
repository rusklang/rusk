# 演算子

## 優先順位と結合

表の上ほど強く結合します。式を丸括弧で囲むと、その部分を一つの値として扱います。たとえば `1 << 2 + 1` は `1 << (2 + 1)` です。構文上の結合と、実行時の評価順序は区別してください。二項演算の左辺と右辺は、右結合の累乗でも左から評価します。

| 順位 | 書き方 | 結合 | 意味 |
|---|---|---|---|
| 1 | `a[i]`、`a.field`、`f(...)`、`a.f(...)`、`?!` | 左 | 添字、フィールド、関数・メソッド呼び出し、値の取り出し |
| 2 | `**` | 右 | 累乗 |
| 3 | `+x`、`-x`、`~`、`!` | 右 | 符号、ビット反転、論理否定 |
| 4 | `*`、`/`、`%` | 左 | 乗算、除算、剰余 |
| 5 | `+`、`-` | 左 | 加算、連結、減算 |
| 6 | `<<`、`>>` | 左 | 左右のシフト |
| 7 | `<?`、`>?` | 左 | 最小、最大 |
| 8 | `a <=> b` | 連結不可 | 三方比較。結果は `Ordering` |
| 9 | `==`、`!=`、`<`、`<=`、`>`、`>=` | 連鎖 | 等しい、異なる、未満、以下、より大きい、以上 |
| 10 | `&` | 左 | ビット AND |
| 11 | `^` | 左 | ビット XOR |
| 12 | `\|` | 左 | ビット OR |
| 13 | `&&` | 左 | 短絡 AND |
| 14 | `\|\|` | 左 | 短絡 OR |
| 15 | `start..end`、`start..=end` | 連結不可 | どちらも始点を含む。`..` は終点を除き、`..=` は終点を含む |
| 16 | `??` | 右 | 値がないときの代替式 |
| 16 | `=`、`+=`、`-=`、`*=`、`/=`、`%=`、`**=` | 右 | 代入、算術の複合代入 |
| 16 | `&=`、`^=`、`\|=`、`<<=`、`>>=` | 右 | ビット演算の複合代入 |
| 16 | `<?=`、`>?=` | 右 | より小さい値、より大きい値で更新 |

`??` と代入はどちらも [文法](grammar.md) の `ExpressionTail` です。代入を別の式の値として使う場合には `f((x = 1))` のように代入全体を括弧で囲みます。`x = y = 3;` のような代入の連鎖には括弧は不要です。ラムダ `(x: Int) => x + 1` の本体は一つの式で、呼び出すには `((x: Int) => x + 1)(2)` とします。

独立した値を持たせる場合は `=`、関数から元の変数に変更を残す場合は [ref 引数](functions.md) を使います。

## 数値と文字の演算

```rusk
wt -2 ** 2, (-2) ** 2, 2 ** 3 ** 2;
wt -7 / 3, -7 % 3, 7 / -3, 7 % -3;
wt 1 << 2 + 1, 4 >? 2 <? 3, 1 | 3 ^ 2 & 6;
wt 'd' - 'a', 'a' + 3;
```

出力は次のとおりです。

```text
-4 4 512
-3 2 -3 -2
8 3 1
3 d
```

- `Int` 同士の除算は負の無限大方向に丸めます。剰余はゼロまたは除数と同符号です。`-2 ** 2` のマイナスは累乗の後に適用されます。指数には単項式も書けますが、整数の累乗で負の指数を実行するとエラーになります。
- `Int128` 同士では四則演算・剰余・ビット積・ビット和・排他的論理和が使えます。累乗の指数とシフト量は `Int` です。`Float` 同士の `**` は実数の累乗です。`Float` に整数の剰余演算は定義されていません。
- `Char` の差は `Int`、`Char` に `Int` を足し引きした結果は `Char` です。ASCII の範囲を超えると実行時エラーになります。`Str` 同士または同じ型の配列同士の `+` は連結です。
- ビット演算より比較が強く結合するので、下位ビットの判定は `(mask & 1) != 0` と書きます。シフト量やオーバーフローの扱いは [数値の規則](language.md) を参照してください。

## 整数のオーバーフローを扱う

`Int` と `Int128` の通常の加減乗算は、結果が型の範囲を超えると実行時エラーになります。範囲外の結果も扱うには、同じ型の整数どうしで次の関数を使います。減算は `add` を `sub` に、乗算は `mul` に置き換えます。

| 呼び出し | 範囲内 | 範囲外 |
|---|---|---|
| `a.wrapping_add(b)` | 和 | 下位 64 ビットまたは 128 ビットを符号付き整数として解釈した値 |
| `a.checked_add(b)` | `Some(和)` | `None` |
| `a.overflowing_add(b)` | `(和, false)` | `(折り返した値, true)` |
| `a.saturating_add(b)` | 和 | 上限を超えれば最大値、下限を下回れば最小値 |

```rusk
let n = 9223372036854775807;
wt n.wrapping_add(1);
wt n.checked_add(1).is_none();
wt n.overflowing_add(1);
wt n.saturating_add(1);
```

符号反転にも同じ 4 種類の処理を選べます。`a.wrapping_neg()`、`a.checked_neg()`、`a.overflowing_neg()`、`a.saturating_neg()` は、それぞれ同じ型のゼロから `a` を引いた結果に対応します。最小値だけが範囲を超えます。

以下の検査付き関数は、結果を表現できれば `Some(結果)` を返します。

| 呼び出し | 結果 | `None` になる条件 |
|---|---|---|
| `a.checked_abs()` | 絶対値 | `a` が最小値 |
| `a.checked_div(b)` | 負の無限大に丸めた商 | 除数がゼロ、または最小値を −1 で割る |
| `a.checked_rem(b)` | 剰余 | 除数がゼロ |
| `a.checked_pow(e)` | 累乗 | 指数が負、または結果が範囲外 |

最小値を −1 で割ると、剰余は通常の `%` と同じくゼロなので `checked_rem` は `Some(0)` を返します。指数は底の型によらず `Int` です。指数がゼロなら底がゼロでも結果は 1 です。

## 連鎖比較と短絡評価

`a < b <= c` は `a` と `b` を評価して比較し、真のときに限り `c` を評価します。中間の `b` は一度しか評価しません。`a <=> b <=> c` と `a..b..c` は構文エラーです。

```rusk
fn visit(ref log: Vec<Int>, n: Int) -> Int {
    log.push_back(n);
    return n;
}
let log: Vec<Int> = [];
wt visit(log, 1) < visit(log, 3) <= visit(log, 2) < visit(log, 4);
wt log;
wt false && (1 / 0 == 0), true || (1 / 0 == 0);
wt None::<Int>() ?? Some(7) ?? (1 / 0);
```

最初の比較は `No` です。`3 <= 2` が偽になるので記録は `1 3 2` で止まります。次の行は `No Yes`、最後は `7` です。どのゼロ除算も実行されません。`Some(x)?!` は `x` を取り出します。`None` の場合は実行時エラーです。

## 更新の順序

`a[i] += x` は添字を一度だけ評価し、更新前の値を読んでから右辺を評価します。`<?=` は右辺が現在値より小さい場合、`>?=` は大きい場合だけ更新します。値として使った代入式は、書き込み後の値のコピーを返します。

```rusk
let a = [8];
let first = (a[0] <?= 10);
let second = (a[0] >?= 12);
a[0] += 1;
wt first, second, a[0];
```

結果は `8 12 13` です。右辺が配列を置き換える場合や分解代入の順序は [変数と演算](language.md) を参照してください。

## 等値比較

`==` と `!=` は同じ型の値を比較し、`Bool` を返します。ジェネリック関数でこの比較を使うときは、型引数に `PartialEq` を要求します。`Eq` はその親である `PartialEq` の操作に加えて、反射律・対称律・推移律を満たすことを表します。`Float` は NaN が自分自身と等しくないので、`PartialEq` だけを実装します。

```rusk
#[derive(Eq)]
struct Point {
    x: Int;
    y: Int;
}

fn same<T: PartialEq>(a: T, b: T) -> Bool {
    return a == b;
}

let p = Point { x: 2, y: 3 };
wt same(p, p), p != Point { x: 2, y: 4 };
```

出力は `Yes Yes` です。`#[derive(Eq)]` は必要な `PartialEq` も生成します。構造体はフィールドを宣言順に比較し、違いが見つかるとそこで終了します。列挙型は同じバリアントのときだけ中身を比較します。`Vec<T>`、`Option<T>`、タプルの比較にも各要素の等値判定を使います。

`Option<T>` は `T: PartialOrd` のときに順序を比較できます。`None` はどの `Some(x)` よりも小さく、両方が `Some` なら中身を比較します。`T: Ord` なら `<=>` も使えます。[比較と更新の実行例](../tests/cases/derive_order/main.rusk) には、最小・最大の複合代入も含まれます。

特定のフィールドだけを比較する場合は、等値判定を手書きできます。

```rusk
struct Entry {
    id: Int;
    label: Str;
}
impl PartialEq for Entry {
    fn eq(self, other: Self) -> Bool {
        return self.id == other.id;
    }
}
impl Eq for Entry {}
let a = Entry { id: 1, label: "first" };
let b = Entry { id: 1, label: "second" };
wt a == b, a != b;
```

出力は `Yes No` です。`!=` は `eq` の結果を反転します。0.3.0 からは `__eq__` や `__ne__` という名前の自由関数を定義しても、演算子の動作は変わりません。

## 独自型の演算 { #custom-operators }

単項の `+`、`-`、`~` はそれぞれ `Pos`、`Neg`、`BitNot` を実装すると使えます。関連型 `Output` で結果の型を指定します。たとえば [単項演算の例](../tests/cases/trait_unary/main.rusk) では `Point` に対する `-p` が `Int` を返します。ジェネリック関数では `fn negative<T: Neg>(x: T) -> T::Output` のように制約と結果の型を書きます。

| 操作 | 対応する関数名（左から順に対応） |
|---|---|
| 単項 `+`、`-`、`~`、`!` | `Pos::pos`、`Neg::neg`、`BitNot::bitnot`、`Not::not` |
| `+`、`-`、`*`、`/`、`%`、`**` | `Add::add`、`Sub::sub`、`Mul::mul`、`Div::div`、`Rem::rem`、`Pow::pow` |
| `+=`、`-=`、`*=`、`/=`、`%=`、`**=` | `AddAssign::add_assign`、`SubAssign::sub_assign`、`MulAssign::mul_assign`、`DivAssign::div_assign`、`RemAssign::rem_assign`、`PowAssign::pow_assign` |
| `&`、`\|`、`^`、`<<`、`>>` | `BitAnd::bitand`、`BitOr::bitor`、`BitXor::bitxor`、`Shl::shl`、`Shr::shr` |
| `&=`、`\|=`、`^=`、`<<=`、`>>=` | `BitAndAssign::bitand_assign`、`BitOrAssign::bitor_assign`、`BitXorAssign::bitxor_assign`、`ShlAssign::shl_assign`、`ShrAssign::shr_assign` |
| `<?`、`>?` | `Min::min`、`Max::max` |
| `<?=`、`>?=` | `MinAssign::min_assign`、`MaxAssign::max_assign` |
| `==`、`!=` | `PartialEq` の `eq` とその否定 |
| `<`、`<=`、`>`、`>=` | `PartialOrd` の `lt`、`le`、`gt`、`ge` |
| `<=>`、条件への変換 | `Ord` の `cmp`、`Truth::truth` |
| 変数・フィールドへの `=` | 右辺の値をコピーする。オーバーロード不可 |
| 添字の読み書き | 読み取りは `Index::index` または `IndexMut::index`、書き込みは `IndexSet::index_set` |
| `??` の有無の判定と値の取得、`?!` | `__coalesce_test__`、`__coalesce_value__`、`__unwrap__` |

`if`、`while`、`&&`、`||` の条件には `Truth` が必要です。`!x` は `Not` があればその関連型 `Output` の値を返し、`Truth` のみなら真偽を反転した `Bool` を返します。[否定の例](../tests/cases/trait_truth/main.rusk) では、同じ `Flag` を渡しても `invert<T: Truth>` の結果は `Bool`、`negate<T: Not>` の結果は `Int` です。演算子は同名の固有メソッドや自由関数の影響を受けません。

四則演算、剰余、累乗、ビット演算、シフトでは、右辺の型をトレイト引数で指定します。たとえば `impl Shl<Int> for Word` は `Word << Int` に対応し、結果は関連型 `Output` で決まります。`Word <<= Int` を使うには `ShlAssign<Int>` を実装します。`shl_assign(ref self, rhs: Int)` は左辺を更新し、複合代入式の値は更新後の左辺です。[シフトの例](../tests/cases/trait_bits/main.rusk) では同じ型に対して右辺が `Int` と `Bool` の実装を使い分けています。

[加減算の例](../tests/cases/trait_add_sub/main.rusk) では、`Weight + Weight` の結果は `Weight`、`Weight - Weight` の結果は `Int` です。`Weight += Int` には独立した実装を用意しています。`__add__` や `__iadd__` という自由関数を定義しても演算子の動作には影響しません。標準の型と標準のトレイトの組み合わせはユーザー側で再定義できません。

最小・最大演算では専用の実装を優先します。同じ型同士で専用の実装がなければ、`PartialOrd` の `ordered_min`、`ordered_max`、`ordered_min_assign`、`ordered_max_assign` を使います。既定の比較では同値の場合や比較できない場合に左辺を保ちます。ジェネリック関数の中では宣言した制約に従います。[最小・最大の例](../tests/cases/trait_extrema/main.rusk) の `by_order<T: PartialOrd>` は、具体化した型が `Min` も実装していても順序で選びます。

比較関数の選択は [比較と短絡評価](language.md) を参照してください。

### 添字の読み書き

キーの型を `K`、要素の型を `V` とします。型に必要な操作だけを実装できます。

| 式 | 必要なトレイト | メソッド |
|---|---|---|
| `a[k]` | `Index<K, V>` | `fn index(self, key: K) -> V` |
| `a[k]` で元の値を変更する場合 | `IndexMut<K, V>` | `fn index(ref self, key: K) -> V` |
| `a[k] = x` | `IndexSet<K, V>` | `fn index_set(ref self, key: K, value: V)` |

`IndexMut` は読み取り時に変数を更新できます。たとえば `Dict` で未登録のキーを読むと、`V::default()` を挿入して値を返します。`IndexSet` だけを使う代入では既定値が不要です。添字式の値はコピーです。添字代入式は代入した値を返します。

```rusk
fn increment<S: Index<Int, Int> + IndexSet<Int, Int>>(ref a: S, i: Int) {
    a[i] += 1;
}
let a = [3, 8];
increment(a, 0);
wt a;
```

この例では `4 8` を出力します。複合代入ではキーと現在値をそれぞれ一度取得し、右辺を評価してから同じキーに書き戻します。キーと書き込む値はコピー渡しです。タプルそのものから要素を取り出すときは、`pair[0]` のように非負整数リテラルを指定します。

添字にはキーを1つ指定します。座標の組をキーにする場合は、`a[(i, j)]` のようにタプルの括弧を明示します。たとえば `d: Dict<(Int, Int), Int>` では `d[(1, 2)] = 7;` や `d[(1, 2)] += 3;` と書けます。独自型では `Index<(Int, Int), Int>` と `IndexSet<(Int, Int), Int>` を実装できます。`a[i, j]` は構文エラーです。`a[i][j]` は添字を2回適用します。

`a[i][j] += x` のような入れ子の更新では、外側の `a[i]` がトレイトによるアクセスなら、取得した値のコピーを更新してから同じキーで書き戻します。`a[i].field = x` でも外側に `Index` または `IndexMut` と `IndexSet` が必要です。永続列では更新後の版を明示的に受け取ってください。添字式は外側から順に1回ずつ評価し、代入式の結果は最も内側に書いた値です。

[独自型と辞書の例](../tests/cases/trait_index/main.rusk) では、固有メソッド `index` が存在しても添字式はトレイトの実装を使います。[期待型による選択](../tests/cases/index_context/main.rusk) のように、要素型を代入先から推論することもできます。
