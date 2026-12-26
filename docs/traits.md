# トレイトとジェネリック関数

トレイトは、関数が引数の型に要求する操作をまとめたものです。たとえば数値を返す型をまとめて扱うときは、値の取得方法を型ごとに実装し、正の値かどうかの判定を共有できます。

## 実装とデフォルトメソッド

```rusk
trait Measure {
    fn value(self) -> Int;
    fn positive(self) -> Bool { return self.value() > 0; }
}
struct Score { points: Int; }
impl Measure for Score {
    fn value(self) -> Int { return self.points; }
}
impl Score {
    fn add(ref self, n: Int) { self.points += n; }
}
fn check<T: Measure>(x: T) -> Bool { return x.positive(); }
let s = Score { points: -1 };
s.add(3);
wt s.value(), check(s);
```

出力は `2 Yes` です。`Score` は `impl Measure for Score` で `Measure` を実装します。同名の関数を別に宣言しただけでは、この制約を満たしません。`positive` には本体があるので省略できます。実装側で同じシグネチャのメソッドを定義すれば、その型だけ処理を変えられます。

`impl Score` の中には、この型に固有のメソッドを書きます。`self` は通常のコピー渡し、`ref self` は呼び出し元を変更します。どちらも呼び出す側には `ref` を付けません。型名を表す `Self` と値を表す `self` は区別します。

ドットで呼ぶときは、適用可能な固有メソッド、トレイトメソッド、先頭引数にその値を取る自由関数の順に探します。同じ優先順位で候補が一つに決まらなければコンパイルエラーです。自由関数を明示するには `value(s)` と書きます。ジェネリックな `check` の本体では `T: Measure` が使用できる操作を決めます。

この規則は `Box<T>` のような型にも適用します。`impl<T: Measure> Box<T>` で定義したメソッドを使うには、呼び出す関数にも `T: Measure` が必要です。制約がなく、代わりに同名の自由関数が選ばれた場合、あとから `T` に `Score` を渡しても呼び出し先は自由関数のままです。

デフォルトメソッドもトレイトの宣言に基づいて検査します。実装が一つもない場合や、すべての実装で本体を上書きした場合も同じです。例えば `fn show(self) { wt self; }` を標準の出力で実装するなら、`trait Show: Writable` のように `Self` に必要な制約を宣言します。

### 同名のメソッドを呼び分ける

`Left` と `Right` がどちらも `value(self)` を宣言するとき、`T: Left + Right` の値 `x` に対する `x.value()` は曖昧です。`Left::value(x)` と `Right::value(x)` で直接宣言したトレイトを指定できます。固有メソッドが優先される場合にもこの書き方が使えます。

最初の引数に対象の値を渡し、`ref self` の場合は変数を渡します。名前付き引数や既定値の規則はドット呼び出しと同じです。ジェネリック関数では、指定した側の制約が必要です。型と同名のトレイトを宣言した場合、`名前::項目` は型を優先するので、呼び分けたいトレイトには別の名前を付けてください。

## 制約と where 句

`fn check<T: Measure>(x: T) -> Bool` は `fn check<T>(x: T) -> Bool where T: Measure` とも書けます。1 個の型に複数の操作を要求するには `T: Eq + Hash`、複数の型に条件を付けるには `where K: Eq + Hash, V: Default` のように書きます。必要な制約がない定義は、呼び出さない場合にも検査されます。

制約を付ける位置は、その操作を使う場所に合わせます。たとえば `Vec<T>` の長さはどんな `T` でも取得できます。要素の等値比較には `T: PartialEq` を要求します。独自のコンテナにも `impl<T: PartialEq> PartialEq for Box<T>` のように条件付きで実装できます。

型パラメーター `T` の値に対して `x.value` と書いても、すべての `T` にそのフィールドがあるとは限りません。複数の型から値を取得するには、上の `Measure` のようなトレイトにメソッドを宣言します。構造体の形が決まっている場合は `struct Slot<T> { value: T; }` に対して `fn show<T: Writable>(x: Slot<T>) { wt x.value; }` のように書けます。パターン分解で取り出した `value` も型は `T` で、出力には同じ制約が必要です。

## 関連型と親トレイト

実装ごとに要素型を一つ決めるときは、トレイトに `type Item;` を宣言します。子の `Front` は親の `HasItem` の実装も要求します。

```rusk
trait HasItem {
    type Item;
}
trait Front: HasItem {
    fn front(self) -> Self::Item;
}
struct Pair<T> { a: T; b: T; }
impl<T> HasItem for Pair<T> {
    type Item = T;
}
impl<T> Front for Pair<T> {
    fn front(self) -> Self::Item { return self.a; }
}
fn first<S: Front>(s: S) -> S::Item { return s.front(); }
fn first_int<S>(s: S) -> Int where S: Front<Item = Int> {
    return s.front();
}
let p = Pair::<Int> { a: 3, b: 7 };
wt first(p), first_int(p);
```

出力は `3 3` です。`Self::Item` は実装する型の要素型、`S::Item` は引数の型 `S` が決める要素型です。`first` は任意の要素型に対応します。`first_int` は `Item` が `Int` の場合だけ呼べます。要素型そのものに順序を要求する場合は `where S: Front, S::Item: Ord` と書けます。

親は `trait Both: Left + Right` のように複数指定できます。同じ親に同じ型引数で到達する経路が二つあっても、関連型の定義は一つです。異なる親がそれぞれ `Item` を宣言している場合、どちらを指すか決められない参照はエラーです。

親で宣言した関連型を子の制約で指定できます。例えば `S: Front<Item = Int>` の `Item` は `HasItem` で照合します。同じ親の同じ関連型に `Int` と `Bool` を同時に指定すると、未使用の関数でもエラーです。

型引数や関連型の宣言、`where` 句に書かれた制約も使えます。例えば `trait Source { type Item: Writable; }` のとき、`T: Source<Item = U>` から `U: Writable` が分かります。制約を満たすかどうかが型引数と無関係に決まる場合は定義時に検査します。

一方、右辺の型ごとに加算を定義する場合の `Add<Rhs>` のように、実装の選択に使う型はトレイト引数にします。`T: Add<Int, Output = T>` は、右辺が `Int` で結果が元の型 `T` になる加算を要求します。

## 定数引数と関連定数

```rusk
trait Width { const N: Int; }
struct Row<N: Int> { values: [Int; N]; }
impl<N: Int> Width for Row<N> { const N: Int = N; }
fn read_width<R: Width>(r: R, xs: [Int; R::N]) -> Int {
    return R::N;
}
let a: [Int; 3] = [2, 4, 6];
let row = Row::<3> { values: a };
wt read_width(row, a), Row::<3>::N;
```

出力は `3 3` です。`Row<3>` と `Row<4>` は異なる型です。`read_width` では第1引数から `R` を決め、第2引数の静的配列の長さが `R::N` と一致するか検査します。型名に直接引数を指定して関連定数を読むときは `Row::<3>::N` と書きます。

## 実装の衝突と自動導出

利用者が実装を追加するときは、型かトレイトの少なくとも一方を自分で定義します。同じ型とトレイト引数に対して実装が重複するとエラーです。広い条件の実装に対して特定の型だけを優先する特殊化はできません。

`#[derive(Ord, Hash)]` では順序とハッシュに加え、必要な親トレイトをまとめて導出できます。親の実装を共有する場合は一度だけ生成します。直接指定したトレイトを同時に手書きすることはできません。独自の等値判定を使う場合は、[比較と演算](operators.md#custom-operators)やハッシュもその判定と一致させてください。

実践例は[イテレーターと区間集約](collections.md)、[読み書き](io.md#custom-io)、[関数の型推論](functions.md)にあります。

## 名前付き引数と既定値

トレイトのメソッドと関連関数でも、`*` の後に名前付き引数を書けます。実装側で既定値を省略すると、トレイトで宣言した式が使われます。たとえば `fn scale(self, n: Int, *, factor: Int, offset: Int = n + factor) -> Int;` では、`x.scale(2, factor: 3)` の `offset` は 5 です。実装側で位置引数の名前を変えても、既定値の式は宣言時の `n` を参照します。

呼び出しに書いた引数は左から右に一度ずつ評価します。名前付き引数を宣言順と異なる順番で渡しても評価順は変わりません。ジェネリック関数内では、宣言されたトレイトの引数名・必須の引数・型を確認します。

### メソッド固有の型引数

`trait Pick { fn pick<U: PartialEq>(self, first: U, *, second: U) -> U; }` の `U` は呼び出しごとに決まります。同じ実装で文字列と整数の両方を扱えます。たとえば `fn choose<T: Pick, V: PartialEq>(t: T, x: V, y: V) -> V { return t.pick(x, second: y); }` では、両方の引数から `U` が `V` と決まります。`V: PartialEq` を省略したり、`second` に別の型の値を渡したりすると、`choose` を呼び出していなくても定義時にエラーになります。

実装側で型引数の名前を変えたり、制約を `where` 句に移したりできます。トレイトが `PartialEq` だけを要求しているとき、実装側で `Ord` まで要求すると、すべての呼び出しに対応できないためエラーです。定数引数の型も宣言と一致させます。
