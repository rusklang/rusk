# 条件分岐と繰り返し

## 条件と反復

`if` の条件に応じてブロックを選びます。`else` を省いた場合、条件が偽なら処理を飛ばします。

```rusk
let x = 0;
if x != 0 {
    wt 10 / x;
} else {
    wt 0;
}
```

`while` は条件の真偽を反復ごとに評価します。条件が `true` の間だけ本体を実行します。本体のローカル変数は各反復で宣言し直され、外側の変数は再代入できます。`loop` は無条件に反復します。`break;` と `continue;` は最も内側のループに作用します。`for i in a..b` は両端を左から一度ずつ評価し、`a` 以上 `b` 未満の整数を昇順で走査します。`while` と `for` の `else` は自然終了したときだけ実行します。

```rusk
in a: Int, b: Int;
while b != 0 {
    let r = a % b;
    a = b;
    b = r;
}
wt a;
```

非負整数 `48 18` の最大公約数は `6` です。`48 0` の場合は本体を一度も実行せず `48` を出力します。

`do { 本体 } while 条件;` は最初に本体を1回実行します。`continue` は末尾の条件へ進み、`break` はその条件を評価せずに抜けます。`do { 本体 } while 条件 else { 自然終了時の処理 }` は条件が偽になったときに `else` を実行します。

## 配列と範囲の走査

```rusk
in n: Int, values(n): Vec<Int>;
let total = 0;
for value in values {
    total += value;
}
wt total;
```

`for x in values` は開始時に式を一度評価し、その時点の全要素を順番に走査します。配列では各要素をその型でループ変数にコピーします。`Str` を走査すると `Char` を取り出せます。本体で元の配列に値を追加しても、走査する要素は開始時のままです。旧版でループ変数への代入を使って配列を更新していた箇所は、`for i in 0..values.len() { values[i] += 1; }` のように添字を使います。

`outer: for i in 0..n { ... }` のようにループに名前を付けると、内側から `break outer;` でそのループを抜け、`continue outer;` で次の反復へ進めます。途中で抜けたループの `else` は実行しません。`do` の本体からそのループへ `continue` すると末尾の条件を評価します。ラベルは変数と同じ名前を使えます。有効範囲はループの本体で、自身の `else` の中では外側のラベルを使えます。

`rep n { ... }` は本体を n 回実行します。`rep i, n` は 0 から n 未満、`rep i, a, b, step` は a から b 未満を正の step 刻みで走査します。step を省くと 1 です。`rrep i, ...` は同じ添字列を逆順に走査します。端点と刻みは開始時に左から一度ずつ評価し、空範囲でも刻みが 0 以下なら実行時エラーになります。自然終了時の `else`、`break`、`continue` は `for` と共通です。

`let r = lo..hi;` で半開区間を変数に保存できます。`r.step_by(n)` は正の刻み幅で進み、`reversed()` で実際に含まれる最後の値から逆順に走査します。いずれも範囲の長さにかかわらず一定のメモリで動作します。

## Option とパターン分岐

値がない場合は `Option<T>` を使います。`Some(value)` は値をコピーして格納し、`None::<Int>()` と `Option::<Int>()` は空の `Option<Int>` を作ります。代入先や戻り値で型が決まる場合は `None` と書けます。`value ?? fallback` は空の場合だけ右辺を評価します。`value?!` と `value.unwrap()` は中身をコピーして取り出し、空ならその位置で実行時エラーになります。

独自型でも `x ?? fallback` を使えます。`__coalesce_test__(x) -> Bool` が真なら `__coalesce_value__(x)` を呼び、偽なら右辺を評価します。左辺の式は1回だけ評価します。`x?!` は独立したフック `__unwrap__(x)` を呼びます。フックの引数と戻り値にも通常のコピーと `ref` の規則が適用されます。

```rusk
let scores: Vec<Int> = [];
while let Some(n) = try_read::<Int>() { scores.push_back(n); }
if let Some(i) = scores.argmax() { wt i, scores[i]; }
```

`if let` は式としても使えます。たとえば `let first = if let Some(i) = scores.argmax() { scores[i] } else { 0 };` は空配列に既定値を与えます。`for let Some(n) in values if n > 0 { wt n; }` は存在する正の値だけを出力します。パターンには `Some(Some(n))` のような入れ子や、`Some(0)` のような定数も書けます。ガードはパターンが一致した場合だけ評価し、取り出した値はガードと本体で使えます。ガードが偽のとき、`for let` は次の要素へ進み、`while let` は自然終了して `else` を実行します。

## match と分解

`match` は対象を一度評価し、上から順にパターンとガードを調べます。最初に両方が成立した分岐だけを実行します。ガードのない分岐で全ての値を扱う必要があります。たとえば次の式は、入力がなかった場合も扱います。

```rusk
let label = match try_read::<Int>() {
    Some(n) if n > 0 => "positive",
    Some(_) => "zero or negative",
    None => "end of input",
};
wt label;
```

式の各分岐は同じ型の値を返します。文として使う場合は各分岐を `{ ... }` で囲み、その中で `return`・`break`・`continue` を使えます。パターンで取り出した値は分岐ごとにコピーされます。

パターンの `Some(0 | 1)` は `Some(0)` と `Some(1)` の両方に一致します。式の `let x = Some(0 | 1);` ではビット OR を計算して `Some(1)` を作ります。`Some(None) | None` のようにパターン全体を並べることもできます。各候補は同じ名前を同じ型で束縛します。複数の候補が一致しても、ガードは最初に一致した候補について一度だけ評価します。ガードが偽なら次の分岐へ進みます。このパターンは `if let`、`while let`、`for let`、`let ... else` にも書けます。

`let Some(value) = item else { return fallback; };` では、成功後は同じブロックの残りで `value` を使えます。不一致時の `else` は `return`・`break`・`continue` などでその先への実行を打ち切る必要があります。取り出した配列はコピーされます。
