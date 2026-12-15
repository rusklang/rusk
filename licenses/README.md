# 配布バイナリに同梱するライセンス

`tools/candidate_licenses.py` は、Linux x86-64 版の対象クレートと Rust 標準ライブラリのライセンス情報を `THIRD-PARTY-LICENSES` に収録します。

crates.io のパッケージから省かれている MIT の本文は、次の公開元から取得しました。

- [parol_runtime 4.5.0](https://github.com/jsinger67/parol/blob/f966d397412c6b95889f8447a57b3e11a447dab4/LICENSE-MIT)
- [parol-macros 1.0.0](https://github.com/jsinger67/parol/blob/ef119bcdffb72c4d228cd0116580e3ddd319bf79/LICENSE-MIT)
- [scnr2 0.5.3 と同一リポジトリのクレート](https://github.com/jsinger67/scnr2/blob/d0a0cb2cb8caeb13b10695fc71a5e5f896b92f0d/LICENSE-MIT)

`function_name-proc-macro` には同版の `function_name` の MIT 本文を同梱します。`syntree` と `xml_writer` には Cargo マニフェストが指定する選択肢のうち Apache-2.0 の本文を同梱します。
