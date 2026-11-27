#!/bin/bash
# examples/pocket-ledger を crates/app/src/sample_files.rs に埋め込む
set -euo pipefail
cd "$(dirname "$0")/.."
{
  echo '//! 試用のためのサンプルリポジトリ。バイナリに埋め込み、初回に展開する。'
  echo '// scripts/gen_sample.sh で生成する。手で書き換えない。'
  echo 'pub const FILES: &[(&str, &str)] = &['
  (cd examples/pocket-ledger && find . -type f | sed 's|^\./||' | sort) | while read -r f; do
    echo "    (\"$f\", include_str!(\"../../../examples/pocket-ledger/$f\")),"
  done
  echo '];'
} > crates/app/src/sample_files.rs
