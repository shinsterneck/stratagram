# Stratagram

[English](README.md) · [简体中文](README.zh-CN.md) · [Deutsch](README.de.md) · 日本語

[![ビルド](https://github.com/shinsterneck/stratagram/actions/workflows/build.yml/badge.svg)](https://github.com/shinsterneck/stratagram/actions/workflows/build.yml)

Stratagram は、ネットワークを数分で画面に描けるネットワーク図エディタです。統一されたステンシルと線種がスタイルを引き受けるので、トポロジーそのものに集中でき、チームの誰もが同じように図を読めます。

**[stratagram.app](https://stratagram.app)** · **[ブラウザで試す](https://stratagram.app/editor/)** · **[ドキュメント](https://github.com/shinsterneck/stratagram/wiki)**

![Stratagram](site/shots/desktop-app.png)

- 機器の種類ごとに異なる形状と、回線が何を運ぶかを示す線種（802.1Q、L2、L3、IPsec、VXLAN、MPLS など）
- 機器をまとめて追加し、ポート間をドラッグして接続し、自動レイアウトでトポロジーを整列
- 番号付きポートを備えたフロントパネルと、パッチパネルを経由するケーブルの端から端までの追跡
- レイヤー、シート、タイトルブロック付きの図枠、ライト・ダーク・ネオンのテーマ
- SVG、PNG、draw.io、Cisco Modeling Labs へのエクスポート。ファイルはプレーンな JSON

Linux と Windows のデスクトップアプリとして、ブラウザで、そして NetBox のデータから各サイトを描く NetBox プラグインとして動作します。エディタは英語、簡体字中国語、ドイツ語、日本語に対応しています。言語はブラウザ版のツールバー、またはデスクトップ版のステータスバーで選べます。選んだ言語は次回も引き継がれます。

Web 版、NetBox 版、デスクトップ版のエディタは、`web/www/locales/` にある英語、簡体字中国語、ドイツ語、日本語のカタログを共有しています。UI のコードは `file.save` のような固定のキーを参照します。`en.js` の該当するエントリを編集し、必要に応じて `zh-CN.js`、`de.js`、`ja.js` も編集してください。翻訳がない項目は英語で表示されます。`{name}` のような名前付きプレースホルダーはすべての翻訳で残してください。カタログは `node --test web/tests/locales.test.mjs` で確認できます。`core-messages.js` は Rust コントローラーのメッセージをこれらのキーに対応付けます。Rust が生成するラベル、新規ドキュメントの既定値、コマンドラインの診断メッセージは `core/locales/` のカタログを使います。エクスポートはエディタの言語に従います。コマンドラインでのエクスポートとレイアウトは既定で英語です。日本語は `--lang ja`、ドイツ語は `--lang de`、中国語は `--lang zh-CN`、英語は `--lang en` で指定します。診断メッセージは `LC_ALL`、`LC_MESSAGES`、`LANG` の順に参照し、どれもなければシステムのロケールに従います。言語を切り替えても、図にすでに保存されている名前やテキストは変わりません。

![NetBox 内の Stratagram](site/shots/netbox-editor.png)

## 入手方法

- **Windows：** [最新リリース](https://github.com/shinsterneck/stratagram/releases/latest)のインストーラー
- **Arch Linux：** `yay -S stratagram-bin`（ソースからビルドする場合は `stratagram`）
- **その他の Linux：** [最新リリース](https://github.com/shinsterneck/stratagram/releases/latest)の Linux 版をダウンロードするか、ソースからビルド
- **ブラウザ：** <https://stratagram.app/editor/>。オフラインでも使えるアプリとしてインストール可能
- **NetBox 4.5～4.7：** `pip install netbox-stratagram`

[Wiki](https://github.com/shinsterneck/stratagram/wiki) では、[インストール](https://github.com/shinsterneck/stratagram/wiki/Installation)、[ソースからのビルド](https://github.com/shinsterneck/stratagram/wiki/Building-from-source)、エディタの使い方、ファイル形式、コマンドラインを説明しています。Wiki は英語です。

## ライセンス

Copyright 2026 Shin Sterneck. [Apache License, Version 2.0](LICENSE) のもとで提供しています。商用を含め、自由に使用、変更、再配布できます。変更の有無にかかわらず、再配布するコピーやビルドには、このライセンスと、元の著作物を示す [NOTICE](NOTICE) ファイルを含めてください。

Stratagram は、それぞれのライセンス（MIT、Apache-2.0、Zlib、Unicode など）のもとにあるオープンソースのライブラリを使用しています。`cargo about generate -c about.toml about.hbs` でライセンス本文とともに一覧を出力でき、リリースのダウンロードにはその一覧が `THIRD-PARTY-LICENSES.txt` として含まれています。デスクトップアプリは GNU LGPL v3 のもとで Qt を動的リンクして使用しています。

### 商標

Cisco、NetBox、Amazon Web Services（AWS）、Microsoft Azure、Google Cloud、Alibaba Cloud、Deutsche Telekom（Telekom Cloud）、STACKIT、Zscaler、draw.io などの製品名および企業名は、それぞれの所有者の商標です。Stratagram はこれらを、図に示す製品やサービスの名称としてのみ使用しています。クラウド事業者のタイルは、事業者の色で文字や略称を表示した簡易的な代替表示であり、各社のロゴではありません。ルーターの記号は、一般的なネットワーク図の記号にならって Stratagram が独自に描いたものです。Stratagram はこれらのいずれとも提携しておらず、いずれからも承認を受けていません。
