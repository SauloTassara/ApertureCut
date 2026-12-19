# Apple Silicon・macOS 26 でのローカルビルド

対象は macOS 26.0 以降です。26.5.1 の Mac では SDK 26.5 を使い、配布対象を 26.0 に設定します。以前の macOS 27 用 ZIP は使用しないでください。実機での検証は未完了です。

## 1. 新しい作業フォルダで準備

Git、Python 3.9 以上、Apple Command Line Tools が必要です。既にインストール済みなら再インストールは不要です。以下はターミナルで順に実行します。途中で失敗した場合は原因を確認してください。

```bash
git clone --branch main https://github.com/SauloTassara/ApertureCut.git "$HOME/ApertureCut-mac26"
cd "$HOME/ApertureCut-mac26"
git rev-parse HEAD
uname -m
sw_vers -productVersion
xcrun --sdk macosx --show-sdk-version
bash scripts/build-macos.sh --swift-preflight
```

arm64 と SDK 26 以上を確認します。xcodebuild は必須ではありません。ツールや SDK が不足する場合は、この Mac に対応する Xcode 26 系の環境を使用してください。

## 2. Rust とビルド

rustup がない場合のみ [Rust 公式サイト](https://rustup.rs/) の手順でインストールしてください。以下はこの作業フォルダで実行します。Rust 1.95 以上が必要です。

```bash
source "$HOME/.cargo/env"
rustup toolchain install stable --profile minimal --target aarch64-apple-darwin
export RUSTUP_TOOLCHAIN=stable
bash scripts/build-macos.sh
```

最後に Built local archive と表示された場合のみ次に進んでください。失敗時は以前の ZIP が残る場合があります。

```bash
(cd dist && shasum -a 256 -c SHA256SUMS.txt)
python3 -B scripts/verify-macos-archive.py --standalone dist/ApertureCut-arm64.app.zip
```

## 3. インストールと確認

両アプリを終了し、既存のアプリと設定・プロジェクトをバックアップします。Finder で ZIP を展開し、ApertureCut.app と ApertureCut MCP Setup.app の両方を /Applications に直接コピーします。アドホック署名のため、Apple の公証はありません。Gatekeeper と SIP は有効のままにしてください。

ApertureCut を起動し、ローカルの Codex モードを選択します。既存設定がある場合はエディタを終了してから設定アプリを開きます。登録済みの Premiere は同じパスなら再登録不要です。テストプロジェクトを開き、Codex で premiere_snapshot を実行してください。保存、再起動、再読み込み、書き出しも確認します。ローカル接続に API キーは不要です。
