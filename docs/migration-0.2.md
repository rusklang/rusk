# 0.1.1 から 0.2.0 への移行

0.2.0 の配布物は単独で動作します。移植前のプログラムを試す場合は [v0.1.1 のリリース](https://github.com/rusklang/rusk/releases/tag/v0.1.1) を別の場所に展開します。以下ではその実行ファイルを `./v0.1.1/rusk` と表記します。

## 変更点の早見表

| 0.1.1 で使っていた書き方・機能 | 0.2.0 での扱い |
|---|---|
| `compile` で提出コードを作る | `transpile --target cpp` で生成。`compile` は Clang を通して実行ファイルを作る |
| `:=` で結び付けを変更する | 通常は `=` で独立した値を格納。共有を必要とする箇所は呼び出しの設計を確認 |
| 引数から配列や構造体を変更する | 仮引数に `ref` を書く。実引数には変数名を渡す |
| `fixed`、`rebindable`、`readonly`、`noescape` | 値渡しと `ref` の規則で書き換える。旧契約の検査が必要なら旧処理系を指定 |
| 捕捉した変数の更新 | 状態を引数として渡す。[名前の寿命](semantics.md) を参照 |
| 走査中に元の配列やビューを更新 | 走査状態とスライスはコピーを保持。`Slice.version` は廃止 |
| `IntArray` 専用の操作 | `Vec<Int>` に統合。更新には添字代入を使う |
| `extern` による C++ 連携 | 旧版向けのソースは旧処理系で処理。新規の処理は Rusk 関数で記述 |

旧版の個別の宣言と移行記録は [文書と実装の対応](coverage.md) から調べられます。

## 値を更新する関数

0.2.0 は変数への代入、通常の引数、戻り値で値をコピーします。配列・構造体・辞書の要素もこの規則に従います。呼び出し元に変更を残す仮引数には `ref` を付けます。呼び出し側では変数名をそのまま書きます。

```rusk
fn bump(ref x: Int) { x += 1; }
let n = 3;
bump(n);
wt n;  // 4
```

0.1 の `let a := b;` で作っていた共有先は、0.2.0 で `let a = b;` とすると独立します。辞書から取り出した配列を編集して格納し直す場合は、`let row = table[key]; row.push_back(value); table[key] = row;` と書けます。カーソルやスライスから書き換えを所有元に伝えていたコードは、所有元を `ref` で受け取る操作へ移せます。

関数が返した構造体も独立した値です。戻り値を通して元の変数を更新していた場合は、変更を残す変数に書き戻します。[評価順の例](../tests/cases/field_receivers/main.rusk) では、先に `let target = counted(count, a);` で更新対象を一度だけ求め、右辺を評価した後で `old = target;` としています。

引数は左から評価し、通常の引数はその時点の値をコピーします。[引数評価の例](../tests/cases/argument_snapshots/main.rusk) では `a` が 1 のとき、`pair(a, (a = 2))` の引数は 1 と 2 になります。0.1 で両方が 2 になることを利用していた場合は、先に `a = 2;` を実行してから `pair(a, a)` と書きます。

[構造体と列挙型の代入例](../tests/cases/assignment_parameter_modes/main.rusk) では、通常の引数に代入した値を戻り値で受け取る場合と、`ref` で直接置き換える場合を比較できます。0.1 の `noescape` は変更を禁止する指定ではありません。0.1.1 では同じ代入でも構造体の例は通り、列挙型の例では `noescape` を証明できずコンパイルエラーになります。

0.2.0 で通常の代入をしても、要素に定義した `__copy__` は暗黙には呼ばれません。検査や変換を伴う場合は、[構造体のフィールド](../tests/cases/assignment_copy_record/main.rusk) や [列挙型の中身](../tests/cases/assignment_copy_enum/main.rusk) に対して `copy` を明示します。

### 式の途中で元の値が変わる場合

[分岐・Option・比較の実行例](../tests/cases/expression_snapshots/main.rusk) では、同じ式でも 0.1 と 0.2.0 で結果が変わります。

| 操作 | 0.1 で共有した場合 | 0.2.0 |
|---|---|---|
| `if` が選んだ配列の先頭を 7 に変更 | 元の配列も 7 | 元は 1 のまま |
| `present?!` で得た配列の先頭を 9 に変更 | `present` の中身も 9 | 中身は 1 のまま |
| `1 < shared < change(shared)` | `Yes` | `No` |

最後の例では、最初の `shared` は 2 です。`change` は引数を 0 に変え、1 を返します。最初の比較が成功すると、0.1 は更新された値で `0 < 1` を判定し、0.2.0 は最初に読み取った値で `2 < 1` を判定します。更新後の値を比較したい場合は `if 1 < shared` の中で先に `let right = change(shared);` を実行し、続けて `shared < right` を評価します。これで最初の比較が偽のときは `change` を呼びません。

## fixed と rebindable を使うコード

0.1 の `fixed` は初期化後の `:=` による名前の結び直しを禁止します。`=` や `+=` による更新、配列への追加は可能です。0.2.0 では代入を `=` に統一し、変数に値をコピーします。修飾を外して移植すると、**初期化後の再代入をコンパイル時に禁止する保証は失われます**。この制約や旧版の IR の `AnnotateBinding` を必要とする場合は旧処理系を使います。

- [分岐で初期化する例](../tests/cases/binding_disjoint/main.rusk) では、両方の経路で `answer` に代入してから読みます。0.2.0 でも初期化前の読み取りはエラーです。
- [ループで初期化する例](../tests/cases/binding_loops/main.rusk) では、反復ごとに使う変数をループ内で宣言します。
- [引数と捕捉の例](../tests/cases/binding_parameters/main.rusk) では、呼び出し元の値を更新する引数だけを `ref` に変えます。外側のカウンターを書き換える関数にも、カウンターを明示的に渡します。
- [extern の例](../tests/cases/binding_extern/main.rusk) では、旧 C++ の実装が引数の中身を更新していた `bump` に `ref` を使います。引数を別の値に結び直して返すだけの `redirect` はコピー渡しです。

## 反復中に元のコレクションを更新する場合

[辞書・集合の例](../tests/cases/collection_changes/main.rusk) では、反復を始めた時点のコピーを走査します。元の辞書を空にしても、作成済みの `map` からは以前の値を読み取れます。0.1 の「走査中に変更した」というエラーでループを終了させていたプログラムは、終了条件を明示してください。捕捉した集合を `map` の中で変更する処理は、例の `kind == 8` のように `for` の本体で更新できます。

旧版の C++ extern が `entries` や `version` を直接操作するコードは、0.1 の内部表現に依存します。ハッシュ計算・等値判定・キーのコピー中の再入検査を含め、こうしたコードは旧処理系で実行します。

## readonly と noescape を使うコード

0.1 の `readonly` はその経路での変更を禁止します。別の変数から元の値を更新すると、読み取り側にも新しい値が見えます。0.2.0 で型の修飾を外し、通常の変数で受け取ると、受け取った時点の値が残ります。受け取った変数自体は書き換えられます。

| 目的 | 0.2.0 での書き方 |
| --- | --- |
| 元の値の更新を反映する | [戻り値の例](../tests/cases/readonly_returns/main.rusk) の `first(values)` のような取得関数を、最新の値を使う位置でもう一度呼びます。 |
| 取り出した要素と格納先を別々に更新する | [入れ子の配列](../tests/cases/readonly_nested/main.rusk) や [列挙型の中身](../tests/cases/readonly_patterns/main.rusk) を通常の変数に受け取ります。 |
| 捕捉した定数を読みながら回数を記録する | [ローカル関数の例](../tests/cases/readonly_captures/main.rusk) のように、カウンターだけを `ref` で渡します。 |
| 渡した配列に値を追加する | [追加処理の例](../tests/cases/noescape_mutation/main.rusk) では、配列を `ref` で受け取り、追加する要素はコピーします。追加後に呼び出し元で整数を変更しても、格納した値は変わりません。 |

[旧版の公式例](../tests/cases/readonly_example/v0.1/main.rusk) と [移植後の例](../tests/cases/readonly_example/main.rusk) では、最初の出力が `9 4 9 5 3` から `1 4 1 5 3` に変わります。元の変数を 9 に更新する前に 1 をコピーしたためです。アクセス経路の書き込み禁止、引数の保持禁止、制約違反の経路を示す診断が必要なコードは旧処理系で実行します。

## 配列の型と添字

0.2.0 では型の手がかりがない `let a = [];` の型は `Vec<Int>` です。`let a = [[], [1]];` は `Vec<Vec<Int>>` と推論します。ほかの型を意図した空配列には `let flags: Vec<Bool> = [];` のように型を書きます。

0.2 の `__getitem__` は 0.3 で `Index` に、`__setitem__` は `IndexSet` に移りました。添字で取り出した値もコピーです。入れ子の添字を更新するとき、キーの式に副作用があれば、読み取りと書き戻しで同じキーを使えるように変数に保存します。[書き戻しの例](../tests/cases/index_writeback/main.rusk) では、対象・キー・右辺をこの順で一度ずつ評価します。

```rusk
struct Table { rows: Vec<Vec<Int>>; }
fn counted(t: Table, ref log: Vec<Int>) -> Table { log.push_back(1); return t; }
fn key(ref log: Vec<Int>) -> Int { log.push_back(2); return 0; }
fn rhs(ref log: Vec<Int>) -> Int { log.push_back(3); return 5; }
impl Index<Int, Vec<Int>> for Table {
    fn index(self, i: Int) -> Vec<Int> { return self.rows[i]; }
}
impl IndexSet<Int, Vec<Int>> for Table {
    fn index_set(ref self, i: Int, value: Vec<Int>) { self.rows[i] = value; }
}
let table = Table { rows: [[7]] };
let log: Vec<Int> = [];
let target = counted(table, log);
let i = key(log);
let row = target[i];
row[0] += rhs(log);
target[i] = row;
table = target;
wt table.rows[0], log;  // 12 1 2 3
```

この方法は最後に `table` 全体を置き換えます。右辺でも `table` を変更する場合は、残したい変更を上書きしないように更新箇所を分けてください。

配列を走査している途中で別変数にコピーした配列を変更しても、走査は元の順で続きます。文字列から取り出した文字も独立しているため、文字を保持したまま元の文字列を伸ばせます。[旧版で実行時エラーになる例](../tests/cases/borrowed_mutations/main.rusk) と [文字を書き戻す例](../tests/cases/block_chars/main.rusk) を参照してください。

`slice(a)` は作成時の値を保持します。`a.push_back(2)` の後も既存のスライスからは元の長さと要素が見えます。新しい要素を含めたいときはスライスを作り直します。[旧版との比較例](../tests/cases/numeric_rejections/main.rusk) の入力 `15` では、旧版は追加後の `len()` で停止し、0.2.0 は `1` を出力します。

[走査状態とビット列の例](../tests/cases/sequence_snapshot_updates/main.rusk) では、Deque の先頭への挿入や固定長配列の再代入後も、作成済みのイテレーターは元の要素を返します。`BitVec` と `Bits<N>` の `bits[i] = value` はビット列を更新し、事前に取り出した Bool は変わりません。

## 末尾カンマと等値比較

0.1.1 の文法表と実際のコンパイラで、分解の末尾カンマの扱いに差があります。0.2.0 は固定版のコンパイラに合わせ、[タプルの例](../tests/cases/tuple_trailing_commas/main.rusk) のように `let (x, y,) = (1, 2,);` と書けます。タプル式、分解宣言、分解代入、タプルと列挙型のパターンでは末尾カンマを使えます。配列、タプル型、関数の引数・仮引数、型引数・型仮引数、`for (x, y) in ...` の変数一覧では使えません。

[構造体・列挙型の等値比較](../tests/cases/aggregate_equality_hooks/main.rusk) では、要素型に独自の `__eq__` があればその関数を呼びます。構造体は宣言順に比較し、違いを見つけた時点で終了します。列挙型は同じバリアントのときだけ中身を比較します。`Option` もこの規則に従い、`Some(1) == Some(1)` は両版で `Yes` です。比較する要素に `Unit`、`Dict`、`Set` を含むと、標準の等値比較だけではコンパイルできません。用途に合う比較関数を定義してください。

[Unit を含む値の比較例](../tests/cases/aggregate_unit_equality/main.rusk) では `fn __eq__(a: Unit, b: Unit) -> Bool { return true; }` を定義しています。実行時に別の列挙子を比較する場合も、型検査の時点で全ての列挙子の要素に比較関数が必要です。

## 条件とパターンの束縛

タプルや構造体のパターンで多数の `|` を組み合わせると、網羅性を調べる組み合わせが増えます。0.2.0 は一度の探索につき 100,000 ステップ、深さ 256 を上限とし、超えると `pattern analysis limit exceeded` と位置を表示します。たとえば `Bool` のどちらの値でもよい箇所は `true | false` を `_` に置き換えられます。条件を絞る場合は一部のフィールドを先に `match` で分ける方法があります。

`if` や `??` で選んだ配列を更新しても、元の配列は変わりません。`??` の右辺は左辺が空の場合だけ実行します。[比較の連鎖](../tests/cases/chain_effects/main.rusk) では各項を左から一度ずつ評価し、途中で偽になれば残りを実行しません。後の項で変数を書き換えても、比較に使う前の項の値は変わりません。

`match` は最初に対象の値を保存します。ガードが偽なら、次の分岐はその時点で保存した値を使います。ガードで外側の変数に行った代入は残りますが、束縛した変数の変更はその分岐の中だけで有効です。

```rusk
let e = Some(1);
wt match e {
    Some(x) if { e = None; x = 7; false } => 100,
    Some(x) => x,
    None => 0,
}, e.is_none();  // 1 Yes（0.1 の共有では 7 Yes）
```

`for let` の束縛もコピーです。[配列の走査例](../tests/cases/for_let_calls/main.rusk) の `n += 10;` は元の要素を変更しません。変更を残すには添字で走査し、`if let Some(n) = items[i] { items[i] = Some(n + 10); }` と書きます。

## ブロック式とラベル

ブロック式で途中の `if` から脱出し、その後に値を返していた場合は、残りの処理を `else` に移せます。[クロージャの例](../tests/cases/block_closures/main.rusk) では、負の入力で外側の値を返し、それ以外では計算した値を返します。ローカル変数の名前が外側の変数と重なる場合は別の名前を使います。

```rusk
let outer = 10;
let f = (n: Int) => {
    if n < 0 { return outer; } else { let next = n + 1; next * 2 }
};
wt f(-1), f(2);  // 10 6
```

`if` や `return` などの予約語はループラベルに使えません。`outer: for` のように名前を付けると、内側のブロック式でも `continue outer;` と `break outer;` を使えます。

## 明示的なコピー

`copy(x)` と `x.copy()` は、型に対応する `__copy__` があればそれを呼びます。通常の `let y = x;` では値をそのまま複製します。たとえば [Score の例](../tests/cases/custom_copy_call/main.rusk) で `__copy__` が点数を 1 増やす場合、元の点数が 7 なら `copy(x)` は 8、`let y = x;` の `y` は 7 です。旧版で暗黙に行っていた変換が必要な箇所は `let y = copy(x);` と書きます。

## ValueArray の移植

動的配列の型を `Vec<T>` に統一しました。固定長の `Array<T, N>` は長さが型に含まれるので、用途に応じて使い分けます。

| 旧版の型・式 | 0.2.0 |
|---|---|
| `ValueArray<T>`、`IntArray` | `Vec<T>`、`Vec<Int>` |
| `let a = ValueArray::<T>();` | `let a: Vec<T> = [];` |
| `IntArray(n, x)`、`ValueArray(n, x)` | `[x; n]`。副作用を含む式は必要な順に先に変数に保存 |
| `ValueArray(xs)`、`a.to_vec()` | `xs`、`a` をそのまま代入 |
| `a.get(i)`、`a.set(i, x)` | `a[i]`、`a[i] = x` |
| `ValueArrayIter<T>`、`IntArrayIter` | `Iter<Vec<T>>`、`Iter<Vec<Int>>` |
| `IntSegTree`、`ValueSegTree` | `SegTree` にベクターを渡す |
| `IntLazySegTree`、`ValueLazySegTree` | `LazySegTree` にベクターを渡す |

`Vec` と値配列を引数型で区別していたオーバーロードは、共通の関数にまとめるか別名にします。添字代入は更新先の添字を先に評価するため、右辺で同じ配列の長さを変更する場合は右辺の結果を先に変数へ保存してください。

0.2.0 の `Vec<T>` は、構築や取り出しのたびに要素の `__copy__` を自動では呼びません。旧版でコピーの際に値を変換していた場合は、必要な箇所で `copy(scores[i])` のように呼び出します。要素の更新には `scores[i] = value` を使います。

`__copy__` が引数をそのまま返しても、元の変数の変更は格納済みの要素に伝わりません。[レコードと再帰型を格納する移植例](../tests/cases/packed_custom_copy/main.rusk) では、元の値を 1 から 7 に変えた後も配列には 1 が残ります。旧版の共有を保ったまま実行するには旧処理系を使います。

遅延セグメント木の作用に渡される値と区間長もコピーです。[作用の呼び出し例](../tests/cases/packed_tree_callbacks/main.rusk) では、左の子の処理で区間長に 1 を足しても、右の子には元の区間長 2 が渡ります。旧版の左右の結果は `2 3`、0.2.0 は `2 2` です。

提出用 C++20 のレコード要素は `record_box` に格納します。0.1 の `RuskPackedValueArray` とメモリ配置が異なるため、大きな入力では使用メモリを確認してください。

## 関数値の呼び出し

配列要素の `actions[0](n)`、関数が返した関数の `make(6)(7)`、ラムダの `((x: Int) => x * 2)(7)` を式に書けます。呼び出す関数を先に一度だけ評価し、その後に引数を左から評価します。

```rusk
let actions = [(ref x: Int) => (x += 3)];
let n = 14;
actions[0](n);
wt n;  // 17
```

0.1 で関数の戻り値を `:=` で受け取って更新していた場合は、コピーの影響を確認してください。例えば文字を返す関数で `let held = f(); held = 'Z';` と書いても、関数が捕捉した文字は変わりません。

## イテレーターと集計結果のコピー

0.2.0 の `map` と `filter` は遅延評価します。ラムダには `x => x + 1` のように引数型を省略した箇所にも、`(x: Int) => x + 1` と型を書きます。外側の配列はラムダを作る時点の値を保持し、そのラムダからは読み取り専用です。元の配列を更新したい場合はループにして、更新先を添字で指定するか、更新用の関数に `ref` で渡します。

走査位置もコピーされます。`for`、`any`、`to_vec`、`argmin` などにカーソルを渡しても、元のカーソルの位置は変わりません。続きから読みたいときは、同じ変数を `has_next()` と `next()` に渡して進めます。

```rusk
let it = (0 .. 5).filter((x: Int) => x % 2 == 0);
wt it.next();  // 0
let saved = it;
wt it.to_vec();        // 2 4
wt it.next();  // 2
wt saved.to_vec();     // 2 4
```

`zip` は左、右の順で次の要素の有無を確認します。片方だけが尽きると実行時エラーになります。[短絡終了の例](../tests/cases/adapter_short_circuit/main.rusk) のように、それより前に走査を終えれば残りの長さは調べません。[同じカーソルを両側に渡した場合](../tests/cases/adapter_invalidation/main.rusk) は、二つのコピーを独立に進めます。逆順走査の開始後に元の配列や文字列へ追加しても、カーソルが読み取る内容は変わりません。

| 操作 | 0.2.0 での結果 |
| --- | --- |
| [同じ最小値が複数ある場合](../tests/cases/aggregate_selection/main.rusk) | `argmin` は最初の位置を返します。`min` から取り出した値を変更しても元の列は変わりません。 |
| [空の列の合計](../tests/cases/aggregate_seedless/main.rusk) | 初期値を指定するとそのコピーを返します。省略すると要素型の `T()` を使います。 |
| [集計途中の値](../tests/cases/adapter_scan_copy/main.rusk) | `scan` は初期値と各段階のコピーを返します。`fold` は最後の値を返します。 |
| [入れ子の配列の収集](../tests/cases/adapter_collect_copy/main.rusk) | `to_vec` の結果と元の列は要素ごとに独立します。 |

0.1 の `readonly`・`noescape` の制約下で、要素の共有や構造変更の検出に依存するコードは旧処理系で検証できます。0.2.0 では [コールバックの返り値](../tests/cases/adapter_result_copies/main.rusk) と [集計結果](../tests/cases/aggregate_result_copies/main.rusk) の両方がコピーになります。

### 独自の列を配列に変換する

標準の `to_vec` と同じように、型引数を省略して呼べる関数を定義できます。入力の型からカーソル型 `I` と要素型 `T` を推論するには、0.3 では関連型の等式を使って型引数を結び付けます。

```rusk
fn collect_items<S: IntoIterator<IntoIter = I>, I: Iterator<Item = T>, T>(source: S) -> Vec<T> {
    let values: Vec<T> = [];
    let cursor: I = source.into_iter();
    while cursor.has_next() {
        let item: T = cursor.next();
        values.push(item);
    }
    return values;
}
wt collect_items([3, 1, 4]); // 3 1 4
```

0.2 では `__iter__` と `__iter_next__` の呼び出しから推論していました。0.3 では同じ制約を宣言すれば、関数本体を `for item in source { values.push(item); }` と書いても型が決まります。[独自の列と文字列を同時に読む例](../tests/renamed_library/main.rusk) の `unpack` では、入力ごとに別のカーソル型を推論します。

### 配列の比較・並べ替えと入出力

`sort_by_key` と `sort_by_comp` は渡した配列を安定ソートします。あらかじめコピーした配列や作成済みの走査子には、並べ替え前の順序が残ります。キー関数は元の順に各要素について一度ずつ呼ばれます。コールバックで捕捉した配列を変更しようとすると、短絡する `all` や `any` でもコンパイルエラーになります。

[要素の比較](../tests/cases/vector_equality_copy/main.rusk) や [出力](../tests/cases/vector_writer_copy/main.rusk) の値引数を変更しても元の配列には反映されません。[独自の読取関数](../tests/cases/vector_read_rows/main.rusk) で `in rows(n): Vec<Row>;` を使う場合は、0.2 では `fn __read__() -> Row`、0.3 では `impl Readable for Row` に `fn read() -> Self` を定義します。0.1 の C++ から外側の長さ変数を書き換える処理や破棄時の副作用を使う場合は旧処理系で動作を確認してください。

### 多次元配列の読取関数

配列全体に合う読取関数（0.2 の `__read__`、0.3 の固有関数 `read`） があれば、まずその関数を呼びます。標準の配列入力では、外側から長さを一つずつ消費し、残った引数と要素型に合う読取関数を使います。[独自の読取関数の例](../tests/cases/nested_reader_override/main.rusk) で `in cube(2, 4, 5): Vec<Vec<Vec<Int>>>;` と書くと、0.3 では `Vec::<Vec<Int>>::read(4, 5)` を 2 回呼びます。

長さの式は左から一度ずつ評価し、読み始める前に負の長さがないことを検査します。内側の関数が受け取る長さは値引数です。0.1 の外部コードが読みながら長さを書き換える場合は、旧処理系を使うか、行ごとに長さを計算するループへ書き換えてください。[長さの評価と空配列の例](../tests/cases/nested_reader_snapshot/main.rusk) では、外側の長さが 0 でも内側の長さの式は評価され、読取関数の呼び出しは省略されます。

`try_read` は最初のトークンを読む前に EOF を検査します。空白だけが残っていれば [値を読み捨てる独自の読取関数](../tests/cases/try_read_unit/main.rusk) も呼ばず `None` を返します。[タプルの読取](../tests/cases/try_read_pair/main.rusk) の途中で入力が終わると、その入力位置でエラーになります。

## ローカル関数

ブロック内の `fn` はそのブロックだけで名前を使えます。外側に同名関数があっても、内側で引数の型が合わなければコンパイルエラーになります。外側の変数を使わない関数は宣言前から呼び出せます。相互再帰する関数が外側の変数を読む場合は、それぞれの宣言時点の値を保持します。間接的に呼ぶ関数も含めて、必要な捕捉がすべて済む前に関数を呼び出したり、関数値を取り出したりするとコンパイルエラーになります。

```rusk
let op = {
    let base = [3, 4];
    fn sum(n: Int) -> Int {
        if n == 0 { return base[0]; }
        return base[1] + sum(n - 1);
    }
    sum
};
wt op(3);  // 15
```

捕捉する値は宣言時にコピーし、関数内では読み取り専用です。呼び出しをまたいで状態を更新するときは、状態を `ref` 引数に渡してください。外側の関数の型引数はローカル関数でも使えます。ローカル関数自体の型引数・名前付き引数・オーバーロード、0.1 の共有規則を使うコードには旧処理系が必要です。

### 状態を持つ関数を移す例

独立したカウンターを持つ関数が複数必要な場合は、状態を変数としてコピーし、呼び出すときに対象の変数を渡します。複数の関数が同じ状態を使う場合は、同じ変数を渡します。例では旧版の出力を保つため、次のように書き換えています。

| 旧版で使う機能 | 0.2.0 の移植例 |
| --- | --- |
| 再帰呼び出しで捕捉した値を更新 | [自己再帰と相互再帰で同じ状態を参照する](../tests/cases/migrate_copied_recursion/main.rusk) |
| 型ごとの呼び出しでカウンターを共有 | [型引数を持つ関数をトップレベルへ移し、状態を渡す](../tests/cases/migrate_local_generics/main.rusk) |
| 関数値をコピーし、それぞれで状態を更新 | [関数と状態の組を分け、状態を更新する map をループに置き換える](../tests/cases/migrate_function_families/main.rusk) |
| 同名のローカル型を複数定義 | [宣言ごとに名前を分け、型と操作をトップレベルへ移す](../tests/cases/migrate_local_types/main.rusk) |
| C++ から捕捉を持つ関数を呼ぶ | [コールバックを呼ぶ処理を Rusk の関数に移す](../tests/cases/migrate_native_captures/main.rusk) |

### ローカル型と操作の名前解決

同じブロックの型は宣言より前から使えます。型別名の右辺は宣言位置で解決されます。[型別名の例](../tests/cases/local_alias_bindings/main.rusk) では、内側で同名の `Point` を定義しても、外側で定義した `Outer` は外側の `Point` の別名です。同じラムダを繰り返し呼ぶと、同じ具体化の中で宣言した型は同一です。別の宣言で作った同名の型を混ぜて関数呼び出しに失敗した場合は、診断に表示される宣言位置で区別できます。`Tuple` と `__Rusk` で始まる型名は処理系が予約しています。

0.1 では引数の型を手掛かりに、その型を定義したブロックから関数を探すことがありました。0.2.0 でブロック外から同じ操作を使う場合は、[型と操作を一緒にトップレベルへ移す](../tests/cases/local_operation_lookup/main.rusk) か、[値と関数と状態を組にして返す](../tests/cases/local_operation_state/main.rusk) 方法があります。ジェネリック関数から読みたい外側の変数は [引数で渡せます](../tests/cases/local_operation_capture/main.rusk)。

演算子や並べ替えのフックもトップレベルに置きます。[加算と集約の例](../tests/cases/local_operator_reduction/main.rusk) の末尾では、ブロック内に別の型の `__add__` があっても整数の `1 + 2` は 3 になります。0.1 では同じローカル宣言が整数の加算を隠し、コンパイルエラーになります。

`for p in points` の `p` は要素のコピーです。[配列の走査例](../tests/cases/record_element_copies/main.rusk) では `p.x += 1;` を実行しても、配列内の値は 9 のままです。配列を更新する場合は `rep i, points.len() { points[i].x += 1; }` のように添字で要素を指定します。

## 型を先に宣言する変数

`let x: Int;` と宣言し、後で `x = 3;` または `rd x;` と書けます。読み取りや `ref` 引数への受け渡しには、その位置に到達するすべての経路で初期化が必要です。`return` や `break` を含む分岐もこの判定に入ります。ループ内で宣言した変数は、次の反復で再び未初期化になります。

`__assign__` を持つ型でも、最初の代入では右辺をコピーします。初期化後の代入が `__assign__` を呼びます。旧版で最初の結び付けに使っていた `:=` は `=` に置き換えられます。

0.2.0 の初期化検査は、真偽リテラルで確定する分岐を考慮します。例えば `let x: Int; let y = if true { (x = 1) } else { 2 }; wt x;` は `1` を出力します。0.1.1 はこの例で両分岐を検査し、未初期化と診断します。

## 整数の変換エラー

`Int(text)` の変換失敗を区別します。符号だけ、空文字列、数字以外の文字は `invalid integer conversion`、桁の累積中に表現範囲を超えた場合は `integer conversion out of range` です。エラー文字列を検査するテストでは以前の `invalid or out of range integer conversion` を更新してください。

## コンパイルと提出

| 用途 | コマンド |
| --- | --- |
| LLVM 経由で実行ファイルを作る | `rusk compile main.rusk -o main` |
| LLVM IR を確認する | `rusk transpile main.rusk --target llvm-ir -o main.ll` |
| 提出用の単一 C++20 ソースを作る | `rusk transpile main.rusk --target cpp -o main.cpp` |
| 0.1.1 の構文・共有規則で C++ を生成する | `./v0.1.1/rusk compile main.rusk -o main.cpp` |

提出ファイルを短くするには `rusk transpile main.rusk --target cpp --compact -o main.cpp` を使います。使わない入出力・計算処理を省き、一部の内部名を短くします。生成後のソース位置や実行時エラーは通常出力と同じです。短縮しても元のソースを含む JSON コメントが残るため、提出前にコメントや読み込んだファイルの内容も確認してください。

0.2.0 の `compile` の最適化レベルは既定で `-O2` です。

`rusk help compile` や `rusk transpile --help` でコマンドごとのオプションを確認できます。引数の指定ミスは終了コード2、ソースやファイル入出力のエラーは1です。`--output="file name"` の形式を使えます。同じオプションを複数回指定すると最後の値を採用します。先頭にハイフンを含むソースには `rusk compile -- -source.rusk` と書きます。

0.2.0 の中間出力は `rusk transpile main.rusk --target llvm-ir` で確認できます。0.1.1 の CST・AST・HIR・LIR を調べるには、旧構文のソースに対して `./v0.1.1/rusk compile old.rusk --emit hir -o old.hir` などを使います。このコマンドが表示するのは旧版の内部表現です。

処理系の内部エラーでは `Rusk internal compiler error` に続き、版、処理段階、原因、Rust のソース位置を表示します。`RUST_BACKTRACE=1 rusk compile main.rusk` で再現すると呼び出し履歴も確認できます。ソースの構文や型のエラーは通常の診断として扱います。

## ソースの整形

```bash
rusk fmt main.rusk
rusk fmt --check main.rusk helper.rusk
rusk fmt --write main.rusk helper.rusk
./v0.1.1/rusk fmt old.rusk
```

通常の `fmt` は 0.2.0 の構文で解析し、整形結果を標準出力に表示します。型検査や `include` 先の読み込みは行いません。`ref` 引数や `#interactive` をそのまま扱えます。移行前の `:=` や C++ の `extern` が残るファイルには旧処理系を使ってください。整形による構文の移行は行いません。

複数ファイルを指定する場合は `--check` または `--write` を使います。`--check` は整形が必要なファイル名を標準エラーに表示し、終了コード1を返します。`--write` は全入力の解析と整形を済ませてから、変更が必要なファイルだけを同じディレクトリの一時ファイルで置き換えます。権限とシンボリックリンクは保持します。更新中に書き込みエラーが起きた場合、それ以前に更新した別のファイルは元に戻りません。

字下げは空白4つ、引数や型引数の改行は100文字を目安にします。コメント、リテラル、末尾のセミコロンは保持します。`cargo test --locked format::tests` は標準ライブラリ、サンプル、検証用解答と 0.2.0 のテスト用ソースを対象に、整形前後の構文木と再整形結果を比較します。

### リポジトリ全体の検査

```bash
cargo build --locked
python3 tools/check_format.py
python3 tools/check_format.py --write
```

通常の検査では標準ライブラリと単独のサンプルが整形済みか確認します。`--write` を指定すると、これらのソースを更新します。ライブラリを直接 `include` するプログラムでは、行番号が変わると診断位置も変わるため、更新後に `bash tests/run.sh` で確認してください。

競プロの解答は旧版とのソース比較に使い、テスト入力にはエラー位置や整形前の状態を検証するものがあります。このため `examples/atcoder`、`verification`、`tests/cases` は一時コピーに対して `fmt --write` と `fmt --check` を実行します。`v0.1` 以下の旧構文は互換経路の検証に残します。

## ライブラリの検索と API 文書

```bash
rusk search sort
rusk search "最小値" --file main.rusk --stdlib
rusk doc --file main.rusk --json > api.json
rusk doc --source-url https://example.org/project/blob/main/lib > api.md
```

既定では標準ライブラリと [組み込み宣言](../lib/core/builtins.rusk-api) を調べます。`--file` は指定したファイルと相対 include 先を調べ、同じファイルは一度だけ読みます。`--stdlib` の併用で標準ライブラリも加わります。`--all` は内部用の関数や標準ライブラリ内のローカル宣言も表示します。型検査やコード生成は行いません。0.1 の extern 宣言や C++ 資源の情報を調べるときは `./v0.1.1/rusk doc --file main.rusk` または `./v0.1.1/rusk search 名前 --file main.rusk` を使います。

`search` は大文字小文字を区別せず、名前の完全一致、前方一致、署名やスコープを含む部分一致、説明の一致の順で結果を返します。`doc` は宣言と説明を Markdown にまとめます。`--source-url` の基準は標準ライブラリの `lib` ディレクトリです。どちらも `--json` では同じ形式の宣言を返します。`scope` は外側から順に並べたスコープ、`qualified_name` は所有者やスコープを含む表示名です。整形で位置が変わっても同じファイルの同じ宣言は `id` を維持します。0.2.0 では各仮引数の `by_ref` でコピー渡しと参照渡しを区別できます。

### 文書コメント

```rusk
//! 整数の操作

/// 呼び出し元の値を 1 増やします。
fn bump(ref x: Int) { x += 1; }
```

最初のコードより前の `//!` がファイルの説明です。途中に空行を入れると段落が分かれます。関数・型・フィールド・列挙型の各バリアントには、直前の独立した行に `///` で Markdown を書きます。本文の空行は `///` だけの行で表します。空行や通常のコメントを挟んだ説明、コードに続く行末のコメント、`////` は宣言に付きません。ローカル宣言にも同じ規則を適用します。

標準 API の実行例は `rusk` のコードブロック、空行、`出力`、空行、期待値を示す `text` のコードブロックの順で記載します。[API テスト](../tests/native_api.py) が例を抽出し、LLVM と単一 C++20 の両方で実行結果を照合します。

## C++ extern を含むプログラム

外部ヘッダーに計算だけを切り出している場合は、計算を Rusk の関数に移し、呼び出す側から相対パスで `include` します。[移植前の例](../tests/cases/runtime_resources/v0.1/main.rusk) は `outer.hpp` が `leaf.hpp` に依存し、`depends` で出力順を指定しています。[移植後の例](../tests/cases/runtime_resources/main.rusk) では `lib/outer.rusk` の先頭で `include "leaf.rusk";` と書きます。どちらも標準の `map` と組み合わせて、1行目に `10`、2行目に `11 3` を出力します。

ヘッダーをそのまま使う場合、依存ファイルの取得にも `./v0.1.1/rusk dependencies main.rusk` を使います。旧版の `code_file` で指定したヘッダーが一覧に含まれます。ヘッダー内の C++ の `#include` は解析しません。

0.1.1 の `extern fn`・`extern type`・`extern symbol` と、テンプレート中の `@{...}` は、`./v0.1.1/rusk compile` で従来どおり使えます。0.1.1 の `Obj<T>` の同一性、解放時に実行する C++ コールバック、`Unit` のオブジェクト返却、標準宣言による C++ コードの展開を必要とする場合もこの経路を使います。通常の 0.2.0 ソースへ移す場合は、外部コードの入出力や効果を Rusk の関数で表現します。

[外部の型とジェネリック関数の移植例](../tests/cases/generic_result_context/main.rusk) では `Cell<T>` を構造体にし、`put` の更新先に `ref` を付けます。`let a: Cell<Int> = empty();` のように戻り型で不足する型引数を補えます。実引数で型が決まった同順位の候補が二つあるとき、代入先の型を指定しても曖昧さは解消しません。[C++ 本体で参照していた操作](../tests/cases/generic_chain_context/main.rusk) を通常の関数呼び出しに移し、空配列の要素型が呼び出し側から分からない場合は `typed_empty::<Int, Str>(1, [])` と明記します。

[暗黙の呼び出しを使う例](../tests/cases/implicit_call_migration/main.rusk) では、0.1 の `implicit_call` 付きの `Vacant` を `Vacant()` に変えます。呼び出すたびに増えるカウンターを `tick(count)` に渡すと、`wt tick(count), tick(count), tick(count);` は `1 2 3` を出力します。関数自体を変数に格納するときは、従来どおり括弧を付けません。

たとえば `tests/cases/named_enumerate` は、旧版で C++ テンプレートから参照していた `enumerate` を、同じ戻り型の Rusk 関数から呼びます。

[名前付き引数を使うイテレーターの移植例](../tests/cases/named_enumerate/) · [移行時の台帳](../compatibility/0.1.1/)

循環グラフは `Vec<Node>` に頂点を置き、辺に頂点番号を格納すると、閉路を保ったままグラフ全体をコピーできます。移植例は二つの辺をたどってコピー側の始点を更新し、元の頂点の値を確かめています。[循環グラフのコピー](../tests/cases/cyclic_graph_copy/main.rusk)

### C++ のコンパイルで失敗するとき

`./v0.1.1/rusk compile main.rusk -o main.cpp` が成功しても、外部実装と `cpp_name` が一致しないと C++ コンパイラで名前解決に失敗します。`c++ -std=c++20 -fsyntax-only main.cpp` で最初のエラーを確認し、関数の定義、引数・戻り値の型、必要なヘッダを照合してください。切り分けには最小の Rusk ソース、外部ファイル、入力、生成コマンド、`c++ --version` と標準エラーを残します。通常の 0.2.0 で単一ファイルを生成するコマンドは `rusk transpile main.rusk --target cpp -o main.cpp` です。

## ジャッジ用解答の移植

0.1.1 の検証用解答199本のうち、37本はバイト単位で同じソースを使い、127本は `:=` を `=` に置き換えています。個別に調整した35本のうち24本は集計関数や最小・最大の更新演算子などを活用するよう整理しました。

当初の 0.2.0 への移植で個別に修正した13本（今回整理した2本を含む）のうち、7本では不要になった `copy` を省き、2本では配列を `Vec` に統一しました。その他の4本は下表のとおりです。`python3 -B tests/compatibility.py check target/rusk-c-reference` は固定版の各ファイルと比較し、互換性台帳の `source_form` を検証します。

| 個別に修正した解答 | 0.2.0 への変更 |
| --- | --- |
| AtCoder ABC247 D | `Deque.front()` から取り出した個数を減らしたあと、`set` で先頭に書き戻す。 |
| AtCoder ABC285 D | 利用者名と頂点番号の対応を追加する関数の辞書引数に `ref` を付ける。 |
| AtCoder 典型90 029 | 区間境界を追加する関数の順序付き辞書引数に `ref` を付ける。 |
| AOJ ITP1_3_C の Option 版 | 値を返すブロック内で、最初の整数を読めた場合の束縛と EOF 時の脱出を `let Some(first) = … else { break cases; };` と書く。 |

AOJ の53解答は公開サンプル86件、AtCoder は固定版の128解答377サンプルと追加の4解答11サンプル、Library Checker の19問20解答は公式 checker の375ケースで検証します。AtCoder の提出用 C++20 ソースには 512 KiB の上限も適用します。

## 検証結果の読み方

`compatibility/0.1.1/` は移行時点の履歴です。`migration` は書き換えや実行方法の変更が必要だった項目です。`route` が `compat=0.1` の項目は当時の旧処理系での検証を表します。現在の CLI には互換モードがありません。

旧版との比較だけを行う場合は、公式リポジトリで `git worktree add --detach target/rusk-c-reference v0.1.1` を実行してから `python3 tools/test.py --suite reference` を使います。通常のテストと配布には不要です。


### 旧版の掲載例を確認する

0.1.1 の文書テストから、実行できる 109 例を `tests/cases/example_*/` に移しました。各ディレクトリに 0.2.0 用の `main.rusk` と期待出力を置き、入力がある例には `.in` を添えています。たとえば、[関数の戻り値を通した更新](../tests/cases/example_functions_04/main.rusk) は更新先を受け取る関数に、[カウンターを持つクロージャ](../tests/cases/example_closures_04/main.rusk) は状態を引数に取る関数に変更しました。

`python3 -B tests/verify.py compare target/rusk-c-reference --group example_functions_04` で 1 例ずつ比較できます。旧版のソースは固定リビジョンの Markdown から取得し、入力と期待出力は旧テストの記述と突き合わせます。`docs/library/extended.md` の ValueArray の例は旧テストに期待値がないので、文書内の出力例 `red green` を使っています。

## 標準ライブラリの内部関数を使っていた場合

0.1 の内部名を直接呼ぶコードは、次の公開操作に書き換えられます。独自型に定義する演算子や入出力のフックは引き続き使えます。

| 0.1 の標準型の内部処理 | 0.2.0 での書き方 |
|---|---|
| `__copy__`、`__assign__` | `copy(x)`、`x = y`。通常の代入でもコピーされます。 |
| `__eq__`、`__lt__`、`__cmp__` など | `a == b`、`a < b`、`a <=> b` などの演算子 |
| `__hash__`、辞書内部のキー比較 | `hash(key)`、`table.contains(key)`。等しいキーには同じハッシュ値が必要です。 |
| `__getitem__`、`__setitem__` | 読み出しは `a[i]`。更新には Vec なら `a[i] = x`、ValueArray・IntArray なら `a.set(i, x)` を使います。 |
| `__read__`、`__write__` | `in`・`rd` と `wr`・`wt` |

[配列をキーにする例](../tests/cases/packed_hash_keys/main.rusk) のように、空の `IntArray` も辞書や集合のキーにできます。登録後に元の配列を変更しても、登録済みのキーは変わりません。ハッシュの数値や走査順は版をまたいで保証されません。

旧ランタイムの C++ シンボルや旧版専用の内部名に直接依存している間は旧処理系を使ってください。
