# チュートリアル　区間の合計を答える

配列の一部を何度も合計する問題を解きます。各例は独立したプログラムです。[インストール](index.md) が済んだら `main.rusk` に一つずつ保存し、`rusk compile main.rusk -o main` でビルドしてください。`./main` を起動して入力を貼り付けるか、入力を保存して `./main < sample.in` で実行します。

## 1　値を読み、条件を判定する

```rusk
in a: Int, b: Int;
let total = a + b;
wt total;
wt total >= 10;
```

入力を `4 7` とすると、結果は次の 2 行です。

```text
11
Yes
```

`in` で変数を宣言して入力します。`Int` は符号付き 64 ビット整数です。`let` では右辺から型が決まり、`total` も `Int` です。各文を `;` で終えます。`wt` は最後に改行し、真偽値は `Yes` または `No` と出力します。

## 2　複数の値をまとめる

配列 `a` のうち 0 始まりの位置 `l` から `r` の直前までを足します。左端を含み、右端を含まない範囲を半開区間 `[l, r)` と呼びます。

```rusk
in n: Int;
in a(n): Vec<Int>;
in l: Int, r: Int;
let total = 0;
for i in l .. r {
    total += a[i];
}
wt total;
```

次の入力では `a[1]`、`a[2]`、`a[3]` の合計 `6` が答えです。

```text
5
3 1 4 1 5
1 4
```

`Vec<Int>` は長さを変えられる整数列です。`a(n)` はここでは n 個の要素を入力する指定です。`l == r` ならループは一度も実行されず、答えは初期値の 0 になります。以降の例では `0 ≤ l ≤ r ≤ n` とし、途中の合計も `Int` に収まるとします。

## 3　何度も尋ねられるなら先に合計を用意する

最初の行を `n q` とし、配列の後に `q` 組の `l r` を与えます。毎回全体を足すと最悪で `n × q` 回の加算が必要です。

`prefix[i]` を「先頭から i 個の合計」とします。先頭に 0 を入れると、左端が 0 のときも `prefix[r] - prefix[l]` で計算できます。

```rusk
in n: Int, q: Int;
in a(n): Vec<Int>;
let prefix = [0];
for x in a {
    prefix.push_back(prefix[-1] + x);
}
for i in 0 .. q {
    in l: Int, r: Int;
    wt prefix[r] - prefix[l];
}
```

入力

```text
5 4
3 1 4 1 5
1 4
0 5
2 2
4 5
```

出力

```text
6
14
0
5
```

`prefix[-1]` は現在の末尾です。`push_back` で新しい合計を末尾に加え、最終的に `[0, 3, 4, 8, 9, 14]` ができます。最初の答えは `9 - 3 = 6` です。準備は O(n)、質問は各 O(1)、全体で O(n + q) 時間、追加領域は O(n) です。

## 4　途中で要素を更新する

次は各質問の先頭に種類を付けます。`0 p x` は位置 `p` の値に `x` を加算し、`1 l r` はこれまでと同じ区間和を尋ねます。加算のたびに累積和を書き直すと、一度の変更で最大 n 個の値が変わります。

標準ライブラリの `FenwickTree` を使うと、加算と区間和の両方を O(log(n + 1)) で処理できます。

```rusk
fn add(ref fw: FenwickTree<Int>, p: Int, x: Int) {
    fw.apply(p, x);
}

in n: Int, q: Int;
in a(n): Vec<Int>;
let fw = FenwickTree(a, 0);
for i in 0 .. q {
    in kind: Int;
    if kind == 0 {
        in p: Int, x: Int;
        add(fw, p, x);
    } else {
        in l: Int, r: Int;
        wt fw.prod(l, r);
    }
}
```

入力

```text
5 4
3 1 4 1 5
1 1 4
0 2 6
1 1 4
1 0 5
```

出力

```text
6
12
20
```

`FenwickTree(a, 0)` の 0 は加算の単位元です。`add` の定義で `ref` を付けると、関数内の変更が呼び出し元の `fw` に残ります。呼び出し側は `add(fw, p, x)` のままです。定義側の `ref` を外すとコピーだけが更新され、2 回目の区間和も 6 になります。

構築は O(n)、合計の処理時間は O(n + q log(n + 1)) です。`p` は 0 以上 n 未満である必要があります。問題で位置が 1 始まりなら、入力の直後に 1 を引きます。両端を含む 1 始まりの区間 `[L, R]` は、0 始まりの半開区間 `[L - 1, R)` に対応します。

## 次に試すこと

- [関数とコピー](functions.md) で `ref` に渡せる値とコピーの規則を確認する。
- [データ構造](collections.md) で、和以外の区間集計に使えるセグメント木を調べる。
- [API リファレンス](library/api.md) で `FenwickTree` を検索し、ゼロで埋めた木を作る別の方法を試す。
- [提出の手順](cli.md) に従って C++20 を生成し、同じ入力を与える。
