//! ローカルの `claude -p` を読み取り専用で動かす。書き込みはアプリが検証してから行う。
pub mod command;
pub mod preflight;
pub mod prompt;
pub mod runner;
pub mod schema;
pub mod tasks;
