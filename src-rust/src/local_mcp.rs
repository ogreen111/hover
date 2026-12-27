//! Opt-in access to a trusted local server. MCP annotations are claims, not a sandbox.
use anyhow::{ensure, Context, Result};
use reqwest::{header::HeaderValue, Client, StatusCode};
use serde_json::{json, Value};
use std::{env, time::Duration};

const VERSION: &str = "2025-11-25";
const MAX_BYTES: usize = 256 * 1024;

fn validate(url: &str, allowed: &str, tool: &str) -> Result<()> {
    let port = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.strip_suffix("/mcp"))
        .and_then(|s| s.parse::<u16>().ok())
        .context("Expected http://127.0.0.1:<port>/mcp")?;
    ensure!(
        port != 0 && url == format!("http://127.0.0.1:{port}/mcp"),
        "Invalid MCP endpoint"
    );
    ensure!(
        (1..=128).contains(&tool.len())
            && tool
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && allowed.split(',').any(|name| name.trim() == tool),
        "MCP tool not allowed"
    );
    Ok(())
}

fn check_tool(list: &Value, name: &str) -> Result<()> {
    ensure!(
        list.get("nextCursor").is_none(),
        "Paginated MCP list unsupported"
    );
    let mut matches = list["tools"]
        .as_array()
        .context("Invalid MCP list")?
        .iter()
        .filter(|t| t["name"] == name);
    let hints = &matches.next().context("MCP tool unavailable")?["annotations"];
    ensure!(
        matches.next().is_none()
            && hints["readOnlyHint"] == true
            && hints.get("destructiveHint").is_none_or(|v| v == false),
        "Expected a unique read-only MCP tool"
    );
    Ok(())
}

fn plain_text(result: &Value) -> Result<String> {
    ensure!(
        result.get("isError").is_none_or(|v| v == false),
        "MCP tool failed"
    );
    let blocks = result["content"]
        .as_array()
        .context("Missing MCP content")?;
    ensure!(!blocks.is_empty(), "Empty MCP result");
    let mut lines = Vec::new();
    for block in blocks {
        ensure!(block["type"] == "text", "Expected MCP text only");
        let text = block["text"].as_str().context("Invalid MCP text")?;
        ensure!(
            !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
            "Unsafe control character in MCP text"
        );
        lines.push(text);
    }
    Ok(lines.join("\n"))
}

struct Server {
    client: Client,
    url: String,
    session: Option<HeaderValue>,
}

impl Server {
    async fn post(&mut self, msg: Value) -> Result<Value> {
        let body = serde_json::to_vec(&msg)?;
        ensure!(body.len() <= MAX_BYTES, "MCP request too large");
        let mut req = self
            .client
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .body(body);
        if msg["method"] != "initialize" {
            req = req.header("MCP-Protocol-Version", VERSION);
            if let Some(id) = &self.session {
                req = req.header("Mcp-Session-Id", id.clone());
            }
        }
        let mut res = req.send().await?;
        if msg.get("id").is_none() {
            ensure!(
                res.status() == StatusCode::ACCEPTED,
                "MCP notification rejected"
            );
            return Ok(Value::Null);
        }
        ensure!(
            res.status() == StatusCode::OK
                && res
                    .headers()
                    .get("Content-Type")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.split(';').next())
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json")),
            "Expected MCP JSON response"
        );
        if msg["method"] == "initialize" {
            if let Some(id) = res.headers().get("Mcp-Session-Id") {
                ensure!(
                    (1..=1024).contains(&id.as_bytes().len())
                        && id.as_bytes().iter().all(u8::is_ascii_graphic),
                    "Invalid MCP session"
                );
                self.session = Some(id.clone());
            }
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            ensure!(
                chunk.len() <= MAX_BYTES - bytes.len(),
                "MCP response too large"
            );
            bytes.extend_from_slice(&chunk);
        }
        let mut reply: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            reply["jsonrpc"] == "2.0"
                && reply["id"] == msg["id"]
                && reply.get("error").is_none()
                && reply.get("method").is_none()
                && reply["result"].is_object(),
            "Invalid or failed MCP response"
        );
        Ok(reply["result"].take())
    }
}

pub async fn call(tool: &str, arguments: Value) -> Result<String> {
    let url = env::var("HOVER_READONLY_MCP_URL").context("Local MCP disabled")?;
    let allowed = env::var("HOVER_READONLY_MCP_TOOLS").context("No MCP tools allowed")?;
    validate(&url, &allowed, tool)?;
    ensure!(arguments.is_object(), "Expected MCP arguments object");
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()?;
    let mut server = Server {
        client,
        url,
        session: None,
    };
    let init = server
        .post(json!({"jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"protocolVersion":VERSION,"capabilities":{},
        "clientInfo":{"name":"hover","version":env!("CARGO_PKG_VERSION")}}}))
        .await?;
    ensure!(
        init["protocolVersion"] == VERSION && init["capabilities"]["tools"].is_object(),
        "Unsupported MCP server"
    );
    server
        .post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await?;
    let list = server
        .post(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
        .await?;
    check_tool(&list, tool)?;
    let result = server
        .post(json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
        "params":{"name":tool,"arguments":arguments}}))
        .await?;
    plain_text(&result)
}

/// Only the fixed clock tool can be selected by a natural-language request.
pub fn clock_request(goal: &str) -> Option<&'static str> {
    let text = goal.trim_end_matches(['?', '.', '!']).to_lowercase();
    let zone = match text.as_str() {
        "what time is it" | "what's the time" | "what’s the time" | "what is the current time" => {
            ""
        }
        "what time is it in chicago" | "what time is it in central time" => "America/Chicago",
        "what time is it in new york" | "what time is it in eastern time" => "America/New_York",
        "what time is it in utc" | "what is the utc time" => "UTC",
        _ => return None,
    };
    validate(
        &env::var("HOVER_READONLY_MCP_URL").ok()?,
        &env::var("HOVER_READONLY_MCP_TOOLS").ok()?,
        "local_time",
    )
    .ok()?;
    Some(zone)
}

pub async fn clock(zone: &str) -> Result<String> {
    let args = if zone.is_empty() {
        json!({})
    } else {
        json!({"zone":zone})
    };
    let reply = call("local_time", args).await?;
    // Never forward arbitrary tool prose to a voice session.
    let time = regex::Regex::new(
        r"^(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday), (?:January|February|March|April|May|June|July|August|September|October|November|December) [0-3][0-9], [0-9]{4} ((?:0[1-9]|1[0-2]):[0-5][0-9] [AP]M (?:[CE][DS]T|UTC))$",
    )?;
    let parsed = time.captures(&reply).context("Unexpected clock response")?;
    let suffix = parsed[1].split_whitespace().last().unwrap_or_default();
    ensure!(
        match zone {
            "America/New_York" => matches!(suffix, "EST" | "EDT"),
            "America/Chicago" => matches!(suffix, "CST" | "CDT"),
            "UTC" => suffix == "UTC",
            "" => true,
            _ => false,
        },
        "Unexpected clock zone"
    );
    Ok(format!("It’s {}.", &parsed[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_endpoint_and_allowlist() {
        let url = "http://127.0.0.1:8080/mcp";
        validate(url, "other, read", "read").unwrap();
        for bad in [
            "http://localhost:80/mcp",
            "http://user@127.0.0.1:80/mcp",
            "http://127.0.0.1:0/mcp",
            "http://127.0.0.1:65536/mcp",
            "http://127.0.0.1:80/mcp?k=x",
        ] {
            assert!(validate(bad, "read", "read").is_err());
        }
        for allowed in ["", "*", "reader", "Read"] {
            assert!(validate(url, allowed, "read").is_err());
        }
    }

    #[test]
    fn requires_unambiguous_read_only_metadata() {
        let tool = json!({"name":"read","annotations":{"readOnlyHint":true}});
        check_tool(&json!({"tools":[tool]}), "read").unwrap();
        for list in [
            json!({"tools":[tool,tool]}),
            json!({"tools":[tool],"nextCursor":"more"}),
            json!({"tools":[{"name":"read"}]}),
            json!({"tools":[{"name":"read","annotations":{"readOnlyHint":true,"destructiveHint":true}}]}),
        ] {
            assert!(check_tool(&list, "read").is_err());
        }
    }

    #[test]
    fn returns_only_successful_plain_text() {
        let block = json!({"type":"text","text":"ok"});
        assert_eq!(
            plain_text(&json!({"content":[block,block]})).unwrap(),
            "ok\nok"
        );
        for bad in [
            json!({"isError":true,"content":[block]}),
            json!({"content":[block,{"type":"image"}]}),
            json!({"content":[{"type":"text","text":"\x1b[2J"}]}),
        ] {
            assert!(plain_text(&bad).is_err());
        }
    }
}
