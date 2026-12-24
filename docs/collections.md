# コレクションとデータ構造

## 列の共通操作

要素数だけが必要な関数には `S: HasLen` を指定します。`s.len()` で件数を取得し、`s.empty()` または `is_empty(s)` で空かどうかを調べます。グラフと木の件数は頂点数です。

| 必要な操作 | 制約 | 標準型の例 |
|---|---|---|
| 要素数・空判定 | `HasLen` | 列、文字列、辞書、集合、優先度付きキュー、座標圧縮表、グラフ、木 |
| 添字順の読み取り・配列化 | `Sequence` | `Vec`、各種配列と動的列、`Deque`、`BitVec`、`Bits`、`Slice`、`ReadonlySlice` |
| その場での更新 | `SequenceMut<T>` | 通常の列と書き換え可能な `Slice` |
| 新しい版を返す更新 | `PersistentSequence<T>` | 永続配列、永続動的列 |
| 先頭からの走査 | `IntoIterator` | 標準の全 `Sequence` 実装 |

`find` と `contains` は `Sequence` の要素を先頭から比較し、最初の一致で停止します。`argsort` は要素が同順位なら元の添字順を保ちます。`reverse_range`、`next_permutation`、`prev_permutation` と比較関数を渡す順列操作は `SequenceMut` を使います。読み取り専用スライスでは更新できません。

```rusk
let a = Deque([2, 3, 2]);
wt a.find(2) ?? -1, a.argsort();
a.reverse_range(0, 2);
wt a.to_vec();
```

出力は1行目が `0 0 2 1`、2行目が `3 2 2` です。

木を使う列と疎配列の `SequenceIter` は、走査開始時の列を保持し、`next()` のたびに `get` を1回呼びます。疎配列では初期値の位置も走査します。長さ n の列の全走査には n 回の読み取りが必要です。1回の取得が O(log n) なら全体は O(n log n) です。要素をすべて並べた中間配列は作りません。巨大な疎配列では `any` や `break` で必要な位置まで読んでください。

## 列と辞書・集合

座標圧縮は `let c = Compress([40, 10, 40]);` と書きます。`c.ids([40, 10, 40])` は `[1, 0, 1]`、`c[0]` は `10` を返します。番号は `sort` と同じ全順序で決まり、`bisect_left(x)` と `bisect_right(x)` はそれぞれ x 未満・x 以下の登録値の個数を返します。`id(x)` に未登録の値を渡した場合や、負の番号・範囲外の番号で逆引きした場合は実行時エラーです。構築後に入力や逆引きした値を書き換えても、表は変わりません。

`slice(source, left, right)` は半開区間を保持します。`Vec`、`Deque`、固定長の `Array`、`StaticArray` を受け取り、区間を省くと全体を選びます。所有元をコピーするので、`view[0] = x` はそのスライスだけを更新します。呼び出し元の列を更新する関数には `ref` で元の列を渡してください。`readonly_slice` は添字代入できない読み取り専用のコピーを返します。`copy_to_vec()` は区間の要素を取り出します。

区間を渡すだけなら `Slice` は元の列と開始位置、長さを一つの値として扱えます。`ReadonlySlice` は添字代入をコンパイル時に拒否し、部分区間を取り出しても読み取り専用のままです。どちらも元の列全体を保持します。コピーや変更に伴う領域の複製には元の列の長さに比例する費用がかかる場合があります。長い列の短い区間だけを保存する場合は `copy_to_vec()` で必要な要素だけを取り出せます。

同じキーを複数格納するには `MultiSet::<T>()` を使います。`len()` は重複を含む要素数、`count(key)` はそのキーの個数です。`erase_one(key)` は削除できたかを返し、`erase_all(key)` は削除した個数を返します。比較で同順位になる要素は挿入順に走査できます。

ハッシュ辞書と集合は `Dict::<K,V>()`、`Set::<K>()` で作ります。`get(key)` は未登録なら `None` を返します。辞書の添字読み出しは未登録なら既定値を追加するため、`counts[word] += 1;` で出現回数を数えられます。複合代入はキーと現在値を一度ずつ取得し、右辺を評価してから結果を書き戻します。取得値と走査開始時の内容はコピーされます。

`Dict<K, V>` と `OrderedDict<K, V>` の添字読み出しには `V: Default` が必要です。キーがないときだけ `V::default()` を呼びます。`get` や `set` にはこの制約がありません。たとえば `Vec<T>` の既定値は空配列なので、`T` が `Default` を実装していなくても `Dict<Int, Vec<T>>` を添字で読めます。

ハッシュ辞書と集合のキーには `Eq + Hash` が必要です。構造体と列挙型に `#[derive(Eq, Hash)]` を付けると、フィールドや列挙型の中身から等値判定とハッシュを生成します。`PartialEq` の `eq` を手書きする場合は、等しいキーが同じハッシュ値を返すように `impl Hash for 型名` で `fn hash(self) -> Int` も定義します。空の辞書や集合を作るときにもキーの型を検査します。

整列辞書は `let d = OrderedDict::<Int, Str>();` で作ります。`set`、`erase`、`get`、`lower_bound`、`upper_bound` はキー数に対して O(log n) 回の比較を行います。`get` は不在なら `None` を返し、添字で不在のキーを読むと値型の既定値を登録します。取得した値はコピーです。`for (key, value) in d` は走査開始時の内容をキーの昇順に返します。

`OrderedSet::<K>()` はキーを昇順で走査できます。挿入と削除は O(log n)、最小値の取得は O(1) です。`Counter(values)` はキーの個数を数え、`mode()` は最頻のキーと個数を返します。同数なら小さいキーを選びます。`MexUpdate(values)` は `set(position, value)` で配列の1要素を O(log(n+1)) で更新し、`mex()` で未出現の最小の非負整数を O(1) で返します。

`Deque::<T>()` は空の両端キューを作り、`Deque(values)` は配列の要素をコピーします。`push_front`・`push_back` は償却 O(1)、`pop_front`・`pop_back`、添字での読み書きは O(1) です。負の添字は末尾から数えます。`front()` と `back()` は要素のコピーを返し、たとえば先頭の更新には `q[0] = value;` を使います。`for x in q` は走査開始時点の要素を順に返します。

### 列に必要な操作を指定する

| 制約 | 使える操作 |
|---|---|
| `HasLen` | `len()`、`empty()` |
| `Sequence` | `HasLen` の操作、`get(i)`、`to_vec()`、要素型 `Item` |
| `SequenceMut<T>` | `Sequence<Item=T>` の操作と、元の列を変更する `set(i, x)` |
| `PersistentSequence<T>` | `Sequence<Item=T>` の操作と、新しい版を返す `set(i, x)` |

```rusk
fn first<S: Sequence>(a: S) -> S::Item {
    return a.get(0);
}
fn replace<S: SequenceMut<T>, T>(ref a: S, x: T) {
    a.set(0, x);
}
let a: [Int; 2] = [1, 2];
replace(a, 8);
wt first(a);  // 8
```

`Vec`、`StaticArray`、`Array`、`SparseArray` で同じ `replace` が使えます。`PersistentArray` を更新する関数は `PersistentSequence<T>` を要求し、`a.set(0, x)` の結果を返します。

### 巨大な添字範囲を使う

`let a = SparseArray(1000000000, 7);` は同じ初期値を持つ区間を共有します。`a[-1] = 4;` とすると末尾だけが変わり、未更新の位置は引き続き 7 です。構築と点更新で追加する節点数はそれぞれ O(log(n+1)) です。`to_vec()` は全要素を展開するため、長さに比例するメモリが必要です。

疎な配列で過去の版も必要なら `PersistentArray(n, value)` を使います。密な要素列から構築した版とも区間をやり取りできます。

### 更新前の配列を残す

`PersistentArray<T>` の `set(i, x)` は新しい版を返します。過去のどの版からも更新でき、`a.copy(b, l, r)` は `a` の半開区間 `[l, r)` を同じ長さの `b` の対応区間で置き換えた版を返します。添字への直接代入はできません。

```rusk
let a = PersistentArray([1, 2, 3]);
let b = a.set(-1, 7);
let c = a.set(0, 5);
wt a;                  // 1 2 3
wt b.copy(c, 0, 2);    // 5 2 7
```

変更のない部分木を共有するため、版の複製は O(1) です。点更新と区間コピーで新たに作る節点数は O(log(n+1)) です。同じ初期値を使う `PersistentArray(n, x)` も同じ大きさの部分木を共有します。要素列から構築するときや `to_vec()` で取り出すときは全要素をコピーします。

## 区間集計

### よく使う区間集約

次の構築関数はすべて `FoldableArray` を返します。たとえば `let a = RMinQ([6, 10, 15]);` では `a.prod(1, 3)` が 10 です。点更新は `a.set(i, x)`、全体集約は `a.all_prod()` で行います。

| 関数 | 集約 | Int での既定の単位元 |
|---|---|---|
| `RMinQ` | 最小値 | 最大の Int |
| `RMaxQ` | 最大値 | 最小の Int |
| `RSumQ` | 和 | 0 |
| `RProdQ` | 積 | 1 |
| `RXorQ` | 排他的論理和 | 0 |
| `RGcdQ` | 非負整数の最大公約数 | 0 |

`RGcdQ` 以外は第2引数で単位元を指定でき、演算の制約を満たす独自型にも使えます。たとえば `RMinQ(words, upper)` の `upper` は更新後も含めて全要素以上の値にします。永続版や可変長の列にも同じモノイドを渡せます。たとえば `PersistentFoldableArray(values, MinMonoid(upper))` です。

### モノイドと作用の順序

`Monoid` は区間の値を表す関連型 `Value`、左と右を順にまとめる `op(a, b)`、空区間の値 `e()` を持ちます。分割の仕方によらず同じ結果になるように `op(op(a, b), c) == op(a, op(b, c))` が必要です。空区間を左右どちらにつないでも値は変わりません。左右の交換は不要なので文字列の連結にも使えます。

```rusk
fn twice<M: Monoid>(m: M, x: M::Value) -> M::Value {
    return m.op(x, x);
}
wt twice(SumMonoid(0), 7);     // 14
wt twice(SumMonoid(""), "ab"); // abab
```

`ActedMonoid<T>` は `Monoid<Value=T>` に作用の型 `Action` を加えます。`mapping(f, x, len)` は長さ `len` の区間の集約値を更新します。左右別々に更新して結合しても、結合してから全体を更新しても値が一致するようにします。`id()` は何も変更しない作用です。

`composition(f, g)` は **g を先に、f を後に** 適用します。各要素に 3 を足してから 2 倍して 1 を足す場合、合成した作用は `2*x + 7` です。逆順なら `2*x + 4` になります。区間和に `a*x + b` を適用する式は `a*sum + b*len` です。

区間和には `FenwickTree(values, zero)` と `RSumQ(values, zero)` を使えます。`fw.apply(i, delta)` は一点加算、`seg.set(i, value)` は一点更新です。どちらも `prod(left, right)` で半開区間の集計を返します。`RSumQ(values, zero)` は `FoldableArray(values, SumMonoid(zero))` と同じ型を返します。既定値が加算の単位元なら `RSumQ(values)` と書けます。結合順を保つため、文字列の連結も扱えます。要素型 `T` には `Add<T, Output = T>` が必要です。Fenwick 木で区間和を求めるときは `Sub<T, Output = T>` も必要です。前方和だけを求める場合は減算を使いません。木のコピーを更新しても、元の木には影響しません。

### 点更新と区間の集約

`FoldableArray(values, monoid)` は要素列の長さを固定し、`Foldable<T>` を実装します。空区間の積は単位元です。結合と要素のコピーが定数時間なら、構築は O(n)、点更新と区間積は O(log(n+1))、全体の積の取得は O(1) です。引数のコピーにかかる時間は別途考慮してください。

```rusk
let a = FoldableArray([1, 2, 3], SumMonoid(0));
a[-1] = 6;
wt a.prod(1, 3), a.all_prod();  // 8 9
```

`FoldableArray(values, identity, operation)` は結合的な演算を受け取り、半開区間の集計と `max_right`・`min_left` による境界探索に使えます。`PriorityQueue(values, compare)` は `compare(a, b)` が真のとき `a` を優先します。例えば整数の最小値から取り出すには `PriorityQueue(values, (a: Int, b: Int) => a < b)` と書きます。

### 遅延伝播による区間更新

`LazyFoldableArray(values, m)` は `ActedMonoid` の実装を受け取ります。`apply(l, r, f)` は半開区間の各要素に同じ作用を適用し、`prod(l, r)` は指定区間、`all_prod()` は列全体の集約値を返します。

`prod` は木を変更しません。区間が部分的に重なると、共通部分の集約に保留中の作用を適用します。再度同じ区間を調べると `mapping` を再実行する場合があります。コールバックの呼び出し回数や出力順に依存しないよう、演算は副作用を持たない関数で定義してください。

`LazyFoldableArray(values, identity, identity_action, operation, mapping, composition)` は半開区間に対する `apply(left, right, action)` を提供します。`mapping(action, total, length)` は作用後の集計値、`composition(newer, older)` は古い作用の後に新しい作用を適用した結果を返します。`get` と `prod` も遅延タグを子に伝播するため、木を変数に格納して呼び出します。

例えば `ModInt998244353` と、それを 2 個持つ作用の構造体を配列に連続して格納します。`LazyFoldableArray` でアフィン変換を合成する[実行例](https://github.com/rusklang/rusk/blob/main/tests/benchmarks/range_affine_range_sum.rusk)では、更新のたびに作用をヒープへ確保する必要がありません。文字列や配列を含む型、大きな構造体、再帰型では、値のコピーでヒープ確保が生じる場合があります。

区間加算と区間和なら、集計値も作用も `Int` で表せます。作用の適用は `total + delta * length`、合成は加算です。中間値が型の範囲に収まることを確認し、提出する形式で最大規模の入力を試してください。

### 過去の版を保持する区間集約

`PersistentFoldableArray(values, m)` は要素列から O(n) で構築します。`m` はモノイドで、代わりに単位元と二項関数を渡すこともできます。`a.set(i, x)` は元の版を残し、点更新した版を返します。`a.copy(b, l, r)` は長さと集約演算が同じ版の間で半開区間を差し替えます。単位元や演算が外部の値に依存するときは、両方の版で同じ値を使ってください。

巨大な長さには `PersistentFoldableArray(n, x, m)` を使います。疎な永続版を兼ねており、未更新の区間の値は初期値 x を区間長だけ結合した結果です。直接更新する場合は `SparseFoldableArray(n, x, m)` を使います。要素コピーと結合が定数時間なら、同値初期化、点更新、区間集約、区間コピーは O(log(n+1))、全体集約は O(1) です。

```rusk
let a = PersistentFoldableArray(1000000000, 3, SumMonoid(0));
let b = a.set(-1, 5);
wt a.all_prod(), b.all_prod();  // 3000000000 3000000002
wt b.prod(0, 0), b.prod(0, 2); // 0 6
```

独自の型では、たとえば `impl Mul<Int> for Box` の中に `type Output = Box;` と `fn mul(self, rhs: Int) -> Box` を定義すると、`Box` と `Int` の乗算ができます。単項の符号、ビット演算、シフトについても [独自型の演算](operators.md#custom-operators) を参照してください。

`Vec` は空のとき偽です。要素ごとの真偽値は `[0, 3].map((x: Int) => x.truth()).to_vec()` で取得できます。独自型の条件判定は `Truth`、否定演算は `Not` で定義できます。

二次元では `PrefixSum2D(grid).prod(top, left, bottom, right)` で半開区間の長方形の和を求めます。`Imos2D(height, width)` に `add(top, left, bottom, right, value)` で長方形への加算を登録し、`build()` でその時点の盤面を独立した二次元配列として取得できます。整数以外の型では、どちらのコンストラクターにも最後の引数に加算の単位元を渡します。

### 疎な区間更新と永続版

同じ `ActedMonoid` が次の3種類で使えます。値のコピー、集約、作用の適用と合成が定数時間なら、点取得・点更新・区間集約・区間更新は O(log(n+1))、全体集約は O(1) です。疎な構築では、初期値を繰り返す部分木を共有します。

| 型 | 構築方法 | 更新結果 |
|---|---|---|
| `LazyFoldableArray` | 要素列から O(n) | 元の列を更新 |
| `SparseLazyFoldableArray` | 長さと初期値から O(log(n+1)) | 元の列を更新 |
| `PersistentLazyFoldableArray` | 上記の両方 | 新しい版を返す |

`let b = a.apply(l, r, f);` は永続版の使い方です。別の版に同じ区間を移すには `let c = a.copy(b, l, r);` と書きます。両方の版は同じ長さ・集約演算・作用を使ってください。まだ子に伝播していない作用もコピーに反映されます。空区間のコピーは元の版をそのまま返します。区間コピーに必要な時間と追加の節点数は O(log(n+1)) です。

## 途中で挿入・削除できる列

| 操作 | 通常版 | 永続版 |
|---|---|---|
| 編集 | `DynamicSequence` | `PersistentDynamicSequence` |
| 編集と区間集約 | `FoldableDynamicSequence` | `PersistentFoldableDynamicSequence` |
| 編集・区間集約・区間作用 | `LazyFoldableDynamicSequence` | `PersistentLazyFoldableDynamicSequence` |

```rusk
let a = DynamicSequence([1, 3]);
a.insert(1, 2);
let b = PersistentDynamicSequence(a.to_vec());
let c = b.reverse(0, 3).concat(b.slice(0, 1));
wt b[0], c[0], c.len(); // 1 3 4
```

`insert(i, x)` は位置 i の手前に挿入します。先頭は 0、末尾は `len()` です。`erase(i)`、`get(i)`、`set(i, x)`、添字には末尾から数える負の位置も使えます。`reverse(l, r)` は半開区間を反転します。通常版を更新する関数には `Editable<T>` と `ref`、更新した版を返す関数には `PersistentEditable<T>` を使います。

`SplitSequence` の `slice(l, r)` と `concat(other)` は通常版・永続版ともに結果を新しい列として返します。どの区間操作も 0 ≤ l ≤ r ≤ n が必要です。空区間も指定できます。集約付きの列を連結するときは、両方に同じ集約演算・単位元・作用を指定してください。

構築時には要素列を渡し、集約付きでは第2引数にモノイドを渡します。たとえば `FoldableDynamicSequence([1, 2], SumMonoid(0))` で区間和を扱えます。反転すると集約の順序も変わるため、文字列の連結などでも現在の並びに沿った値が得られます。作用は各要素に一様に適用できるものを使ってください。

値のコピー・集約・作用が定数時間なら、構築と `to_vec()` は O(n)、長さ・空判定・全体集約は O(1)、点操作・区間操作・連結は O(log(n+1)) です。内部の AVL 木は変更する経路だけを作り直すため、元の列と結果を独立に更新できます。更新ごとに追加する節点は O(log(n+1)) 個です。

## 連結性と履歴

標準の `UnionFind` と `RollbackUnionFind` は `uf.unite(a, b)` で集合を併合します。`let checkpoint = uf.snapshot();` と `uf.rollback(checkpoint);` で後者の状態を復元できます。併合時の頂点番号を履歴にコピーします。

`PotentializedUnionFind(n, identity, combine, inverse)` は群の積と逆元を関数またはラムダで受け取ります。`constrain(u, v, delta)` は併合の成否と矛盾を区別し、`diff(u, v)` は同じ成分なら相対ポテンシャルを返します。

## 走査と集計

`map`、`filter`、`enumerate`、`zip` は値を取り出すときに計算します。`enumerate(source, start)` の開始位置は省略すると 0 です。`zip` は左右の長さが異なる位置で実行時エラーになります。`collect()` または `to_vec()` で残りを配列にでき、走査状態をコピーするとその位置から別々に進めます。

`sort_by_key` は各要素のキーを入力順に一度だけ計算し、同じキーの要素の順序を保ちます。`sort_by_comp` は比較関数で安定ソートし、`partition` は述語を満たす要素を元の順番で前に集め、後半が始まる添字を返します。

`values.sum()` は要素型の初期値から順に加算し、`values.sum(seed)` は指定した値から加算します。整数の途中和が範囲を超えると実行時エラーです。文字列と配列の加算では左から連結します。空配列を初期値にできるため、`[[1, 2], [3]].sum()` の結果は `[1, 2, 3]` です。

初期値を指定する `fold` は空の列なら初期値をそのまま返します。`reduce` は先頭要素を初期値として左から計算し、結果を `Option` で返します。空なら `None`、1 要素なら関数を呼ばずに `Some(先頭要素)` を返します。

```rusk
let it = (1..5).filter(x => x % 2 == 0).map(x => x * x);
wt it.collect();                  // 4 16
wt it.reduce((a, b) => a - b)?!; // -12
wt it.fold(0, (a, b) => a + b);  // 20
```

独自型を `for` で走査するには、走査元に `IntoIterator`、カーソルに `Iterator` を実装します。ループは最初に `into_iter()` を 1 回呼んでカーソルを作り、`has_next()` が真なら `next()` で次の値を受け取ります。`has_next()` は次の要素を先読みしても構いません。同じカーソルで繰り返し呼んでも、その要素を飛ばさないようにします。

走査開始時に元の変数を更新する型には `IntoIteratorMut` を実装し、`fn into_iter_mut(ref self) -> Self::IntoIter` を定義します。両方を実装している場合、通常の `for` はコピーを優先します。`S: IntoIteratorMut` だけを要求するジェネリック関数では更新版を選びます。

### 独自のイテレーターを作る

次のカウントダウンでは、走査元をコピーしてカーソルを作り、1 要素取り出すたびに残数を減らします。残数が 0 以下なら本体を実行しません。

```rusk
struct Countdown { remaining: Int; }
impl IntoIterator for Countdown {
    type IntoIter = Countdown;
    fn into_iter(self) -> Self::IntoIter { return self; }
}
impl Iterator for Countdown {
    type Item = Int;
    fn has_next(ref self) -> Bool { return self.remaining > 0; }
    fn next(ref self) -> Self::Item {
        assert(self.remaining > 0);
        let x = self.remaining;
        self.remaining -= 1;
        return x;
    }
}

let start = Countdown { remaining: 3 };
for x in start { wt x; }
```

出力は 3、2、1 の 3 行です。次の値があるかの判定と値を取り出す操作を分けることで、`break` を実行した後に余分な値を取り出さずに済みます。`next()` を直接使う場合は、呼び出す前に残りがあることを確認します。
