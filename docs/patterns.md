# パターンと網羅性

パターンは、値が条件に合うかを調べながら必要な部分に名前を付ける記法です。`match` の `=>` より左側や、`if let` の `=` より左側に書きます。[文法一覧](grammar.md) の `Pattern` が使える形を定めます。

## 組み立て方

| 形 | 判定と束縛 |
|---|---|
| `_` | どの値にも一致し、名前は付けない |
| `x` | 取り出した値を新しい名前に束縛する。列挙型の引数なしのバリアント名はそのバリアントと照合する |
| `0`、`-1`、`true`、`'A'`、`"ok"` | 対象の型に合うリテラルと比較 |
| `()`、`(x, 0)` | `Unit`、または対応する長さのタプルを照合 |
| `Point { x: 0, y }` | `x` を 0 と比較し、`y` を束縛。`y` は `y: y` の省略 |
| `Point { x: first, .. }` | `x` を `first` として取り出し、残りのフィールドは無視 |
| `Some(x)`、`None`、`Packet::Data(n, s)` | バリアントの種類と引数の数・型を合わせ、内部をさらに照合 |
| `p \| q` | 左から最初に一致した候補の束縛を使う。全候補で束縛する名前と型をそろえる |

タプル、構造体、バリアントの中にもパターンを入れられます。配列を `[x, y]` で分解するパターンや、`1..5` のような範囲パターンはありません。範囲の判定はガードに書きます。

```rusk
enum Packet<T> { Data(Int, T), End }

fn describe(p: Packet<Str>) -> Str {
    return match p {
        Packet::Data(0 | 1, s) => s,
        Packet::Data(n, _) if 2 <= n < 10 => "small",
        Packet::Data(_, _) => "other",
        Packet::End => "done",
    };
}

wt describe(Packet::Data(0, "zero"));
wt describe(Packet::Data(4, "four"));
wt describe(Packet::<Str>::End);
```

出力は順に `zero`、`small`、`done` です。パターンの `0 | 1` は 0 と 1 の両方を受け付けます。右辺などの式では `0 | 1` はビット OR で 1 になります。

## どの構文を選ぶか

| 構文 | 一致しなかったとき | 成功した名前の範囲 |
|---|---|---|
| `match` | 次の腕を試す | その腕のガードと本体 |
| `if let` | `else` があれば実行 | ガードと真の側 |
| `while let` | ループが自然終了する | ガードとその反復 |
| `for let` | その要素を飛ばし、次の要素を試す | ガードとその反復 |
| `let … else` | `else` で現在の経路を終了する | 成功後の同じブロックの残り |

```rusk
fn double_or_zero(item: Option<Int>) -> Int {
    let Some(n) = item else { return 0; };
    return 2 * n;
}
let items: Vec<Option<Int>> = [Some(3), None, Some(-2), Some(4)];
for let Some(x) in items if x > 0 {
    wt double_or_zero(Some(x));
}
wt double_or_zero(None);
```

配列の中にある `None` の型が決まるよう、`items` に型注釈を付けています。出力は 6、8、0 の 3 行です。`for let` は `None` でも走査を続けます。入力を読み尽くすには `while let Some(x) = try_read::<Int>()` のように終了条件へパターンを置きます。

## ガードと副作用

`match` の対象を一度評価し、腕を上から調べます。パターンに一致したときだけ `if` に続くガードを実行します。候補を縦棒で並べた腕でガードが偽になると、同じ腕の残りの候補を飛ばし、次の腕へ進みます。

```rusk
let item = Some(3);
let x = 100;
let seen = 0;
let result = match item {
    Some(x) if { seen += 1; item = None; x = 9; false } => x,
    Some(x) => x,
    None => 0,
};
wt result, seen, item.is_none(), x;
```

結果は `3 1 Yes 100` です。`seen` と `item` への変更は残ります。次の腕が照合する対象は最初に取得した `Some(3)` のままです。最初の腕の `x` はその腕だけの変数で、次の腕や外側の `x` には変更が伝わりません。ガードが真になった場合は、同じ腕の本体で更新後の束縛を使えます。

## 網羅性と到達不能

`match` では全ての入力を処理する必要があります。`Bool` なら `true` と `false`、列挙型なら全バリアントを考え、内部のパターンも組み合わせて検査します。たとえば `Option<Bool>` で `Some(true)` と `None` だけを処理すると `Some(false)` が残ります。任意の整数や文字列を処理するには、最後に名前または `_` で残りを受けます。

ガードは偽になる可能性があるため、網羅性の保証に使えません。`if true` と書いたガードも同様です。反対に、無条件の `_` の後に腕を置いた場合など、前の腕ですでにすべて処理されると [コンパイルエラー](errors.md) になります。回復方法は条件の狭い腕を先に置き、無条件の腕を最後に置くことです。

式の各腕は同じ結果型にします。複数の処理が必要な腕はブロックにし、最後に値を置きます。文として使うときは [条件分岐と繰り返し](control-flow.md) の規則に従います。
