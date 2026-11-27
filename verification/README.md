# 公開問題による検証

| 解答 | 入力と期待出力 | 実行方法 |
|---|---|---|
| [AtCoder](atcoder/README.md) | 保存済みの公式サンプル | `cargo test --locked --test atcoder` |
| [AOJ](aoj/README.md)・[Library Checker](library_checker/README.md) | verification-helperが取得する公開ケースとチェッカー | `python3 tools/test.py --suite public` |

新しい解答の登録方法と必要なツールは[テストの実行](../docs/development/verification.md)を参照してください。
