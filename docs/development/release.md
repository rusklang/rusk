# リリースと配布

1. `Cargo.toml`、`Cargo.lock`、導入例のバージョンをそろえます。`release/` で始まるブランチを push すると、GitHub Actions が Linux x86-64 用アーカイブをビルドし、成果物として保存します。
2. 検証済みコミットを `main` に入れ、`v<パッケージ版>` の注釈付きタグを付けます。初回通常版のタグは `v0.1.0` です。タグの注釈がリリースノートになります。
3. タグを push すると、GitHub Actions が配布用アーカイブをビルドします。展開したバイナリで版表示、生成 C++ のリビジョン、A+B の実行結果を検証し、SHA-256 チェックサムとともに [GitHub Releases](https://github.com/rusklang/rusk/releases) へ公開します。

数え上げ DP・木 DP の動作と生成 C++ のサイズを確認する場合は、展開したバイナリを指定して `python3 tools/check_release_examples.py /path/to/rusk` を手動で実行します。

リリース後、同じタグで [版別のドキュメント](documentation.md) を公開します。Releases の最新版、ドキュメントの `latest`、導入例が同じ版を指すことを確認します。

配布アーカイブには、処理系の `LICENSE`、生成 C++ の Rusk 提供部分に対する `LICENSE-MIT-0`、バイナリに関係する第三者のライセンスを集めた `THIRD-PARTY-LICENSES/` を同梱します。

γ版の配布物は、当時の [shogo314/rusk_c の Releases](https://github.com/shogo314/rusk_c/releases) にあります。

利用者向けの手順は[導入と実行](../getting-started/index.md)を参照してください。
