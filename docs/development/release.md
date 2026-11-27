# γ版の配布

1. `Cargo.toml`・`Cargo.lock` のパッケージ版と導入例をそろえ、対象コミットを `main` にpushします。
2. そのコミットに `v<パッケージ版>` の注釈付きタグを付けます。たとえば `v0.0.1-gamma.2` です。タグの注釈がリリースノートになります。
3. タグをpushすると、GitHub ActionsがLinux x86-64用バイナリをビルドし、展開したバイナリで版表示・生成C++のリビジョン・A+Bの実行結果を検証します。成功するとアーカイブとSHA-256チェックサムを[GitHub Releases](https://github.com/shogo314/rusk_c/releases)にプレリリースとして公開します。

同じタグで[版別のドキュメント](documentation.md)も公開します。

利用者向けの手順は[導入と実行](../getting-started/index.md)を参照してください。
