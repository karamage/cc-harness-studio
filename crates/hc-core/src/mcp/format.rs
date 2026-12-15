//! クライアント固有の表記を共通化し、既存の設定を再整形せずに追記する。
use super::{Client, Issue, Server};
use anyhow::{Result, ensure};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json, value::RawValue};
use std::collections::BTreeMap;
use std::fmt;
use url::Url;

type Entries = BTreeMap<String, Value>;

// 挿入位置を元の文字列から求める。重複キーは後勝ちで処理しない。
struct Object<'a>(BTreeMap<String, &'a RawValue>);

impl<'de> Deserialize<'de> for Object<'de> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Unique;
        impl<'de> Visitor<'de> for Unique {
            type Value = Object<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut entries = BTreeMap::new();
                while let Some((key, value)) = map.next_entry()? {
                    if entries.insert(key, value).is_some() {
                        return Err(M::Error::custom("duplicate key"));
                    }
                }
                Ok(Object(entries))
            }
        }
        de.deserialize_map(Unique)
    }
}

pub(super) fn parse(client: Client, text: &str) -> Result<Entries> {
    if client == Client::Codex {
        let mut root: toml::Table = toml::from_str(text)?;
        return match root.remove("mcp_servers") {
            Some(servers) => Ok(serde_json::from_value(serde_json::to_value(servers)?)?),
            None => Ok(Entries::new()),
        };
    }
    let Object(root) = serde_json::from_str(text)?;
    let Some(raw) = root.get("mcpServers") else { return Ok(Entries::new()) };
    let Object(entries) = serde_json::from_str(raw.get())?;
    let mut out = Entries::new();
    for (name, entry) in entries {
        if entry.get().starts_with('{') {
            let _: Object = serde_json::from_str(entry.get())?;
        }
        out.insert(name, serde_json::from_str(entry.get())?);
    }
    Ok(out)
}

fn sensitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    s.contains(['$', '?', '#'])
        || s.chars().any(char::is_control)
        || [
            "token",
            "secret",
            "password",
            "api-key",
            "api_key",
            "apikey",
            "authorization",
            "bearer ",
            "sk-",
            "ghp_",
            "github_pat_",
            "://",
        ]
        .iter()
        .any(|part| lower.contains(part))
}

pub(super) fn normalize(client: Client, name: &str, value: &Value) -> Result<Server, Issue> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)) {
        return Err(Issue::Name);
    }
    let obj = value.as_object().ok_or(Issue::Invalid)?;
    if obj.keys().any(|k| {
        matches!(
            k.as_str(),
            "headers"
                | "http_headers"
                | "env"
                | "env_vars"
                | "env_http_headers"
                | "bearer_token_env_var"
        )
    }) {
        return Err(Issue::Private);
    }
    let kind = obj.get("type");
    let valid_type = |expected: &str| {
        kind.is_none()
            || (client == Client::Claude && kind.and_then(Value::as_str) == Some(expected))
    };
    if let Some(cmd) = obj.get("command") {
        if !valid_type("stdio")
            || obj.keys().any(|k| !matches!(k.as_str(), "type" | "command" | "args"))
        {
            return Err(Issue::Custom);
        }
        let command = cmd.as_str().filter(|s| !s.trim().is_empty()).ok_or(Issue::Invalid)?;
        let args: Vec<String> = match obj.get("args") {
            Some(args) => serde_json::from_value(args.clone()).map_err(|_| Issue::Invalid)?,
            None => vec![],
        };
        if sensitive(command) || args.iter().any(|s| sensitive(s)) {
            return Err(Issue::Private);
        }
        return Ok(Server::Stdio { command: command.into(), args });
    }
    let key = if client == Client::Gemini { "httpUrl" } else { "url" };
    if (client == Client::Claude && kind.is_none())
        || !valid_type("http")
        || obj.keys().any(|k| k != key && k != "type")
    {
        return Err(Issue::Custom);
    }
    let url = obj.get(key).and_then(Value::as_str).ok_or(Issue::Invalid)?;
    let parsed = Url::parse(url).map_err(|_| Issue::Invalid)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || !(url.starts_with("https://") || url.starts_with("http://"))
    {
        return Err(Issue::Invalid);
    }
    if url.contains('@')
        || url.chars().any(char::is_whitespace)
        || url.contains('\\')
        || sensitive(url.split_once("://").unwrap().1)
    {
        return Err(Issue::Private);
    }
    Ok(Server::Http { url: url.into() })
}

fn encode(client: Client, server: &Server) -> Value {
    match server {
        Server::Stdio { command, args } => json!({"command": command, "args": args}),
        Server::Http { url } => match client {
            Client::Claude => json!({"type":"http","url":url}),
            Client::Codex => json!({"url":url}),
            Client::Gemini => json!({"httpUrl":url}),
        },
    }
}

// 既存の値はプレビューにも含めない。追記後に再解析し、全サーバーの同値性を検証する。
pub(super) fn insert(
    client: Client,
    old: Option<&str>,
    additions: &BTreeMap<String, &Server>,
) -> Result<(String, String)> {
    let entries: Entries = additions.iter().map(|(k, v)| (k.clone(), encode(client, v))).collect();
    let mut expected = match old {
        Some(text) => parse(client, text)?,
        None => Entries::new(),
    };
    for (k, v) in &entries {
        ensure!(expected.insert(k.clone(), v.clone()).is_none(), "Duplicate MCP server");
    }
    let newline = if old.is_some_and(|s| s.contains("\r\n")) { "\r\n" } else { "\n" };
    let (next, preview) = if client == Client::Codex {
        let preview = toml::to_string(&json!({"mcp_servers": entries}))?.replace('\n', newline);
        let text = old.unwrap_or("");
        let sep = if text.is_empty() {
            ""
        } else if text.ends_with('\n') {
            newline
        } else {
            "\n\n"
        };
        (format!("{text}{sep}{preview}"), preview)
    } else {
        let text = old.unwrap_or("{}\n");
        let Object(root) = serde_json::from_str(text)?;
        let section = root.get("mcpServers");
        let target = section.map(|v| v.get()).unwrap_or_else(|| text.trim_start());
        let preview = serde_json::to_string_pretty(&json!({"mcpServers": entries}))? + "\n";
        let block = if section.is_some() {
            serde_json::to_string_pretty(&entries)?
        } else {
            preview.trim().to_owned()
        };
        let pos = target.as_ptr() as usize - text.as_ptr() as usize + 1;
        let indent = if section.is_some() { "  " } else { "" };
        let body = block
            .lines()
            .skip(1)
            .take(block.lines().count() - 2)
            .map(|s| format!("{newline}{indent}{s}"))
            .collect::<String>();
        let rest = &text[pos..];
        let comma = if rest.trim_start().starts_with('}') { "" } else { "," };
        let padding = if rest.starts_with(['\n', '\r']) {
            String::new()
        } else {
            format!("{newline}{indent}")
        };
        (format!("{}{body}{comma}{padding}{rest}", &text[..pos]), preview)
    };
    ensure!(parse(client, &next)? == expected, "MCP round trip failed");
    Ok((next, preview))
}
