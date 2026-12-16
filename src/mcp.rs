//! `hanasu-dictation mcp`: a read-only Model Context Protocol server over stdio,
//! so AI assistants on this computer can list, search, and read meeting notes.
//!
//! It answers both the stateless protocol (2026-07-28, `server/discover` and a
//! version in each request's `_meta`) and the earlier `initialize` handshake.
//! Nothing is shared until the user turns on access in the Meetings view.

use crate::meetings::store::{self, Meeting, clock, meeting_title};
use crate::meetings::{Config, assist};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;

const MODERN: &str = "2026-07-28";
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "/_meta/io.modelcontextprotocol~1protocolVersion";
const ACCESS_OFF: &str = "Hanasu isn't sharing meetings with AI assistants. Open Hanasu, go to Meetings, and turn on “Let AI assistants read your meetings”.";
const INSTRUCTIONS: &str = "Read-only access to meeting notes recorded with Hanasu on this computer. Use search_meetings to find what was said, list_meetings to browse, and get_meeting for a full transcript with times and speakers.";

pub fn run() -> i32 {
    let data_dir = match crate::library::data_dir() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("Hanasu: {error}");
            return 1;
        }
    };
    let server = Server { data_dir };
    let mut stdout = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = server.handle(&line)
            && writeln!(stdout, "{response}")
                .and_then(|()| stdout.flush())
                .is_err()
        {
            break;
        }
    }
    0
}

struct Server {
    data_dir: PathBuf,
}

fn error(id: Value, code: i64, message: &str, data: Option<Value>) -> String {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

impl Server {
    fn handle(&self, line: &str) -> Option<String> {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Some(error(Value::Null, -32700, "Parse error", None));
        };
        let id = message.get("id").cloned();
        // Responses from the client need no answer; this server never asks it anything.
        let method = message.get("method").and_then(Value::as_str)?;
        // Notifications, such as notifications/initialized, need no answer.
        let id = id?;
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        let modern = params.pointer(VERSION_KEY).and_then(Value::as_str);
        if let Some(requested) = modern
            && requested != MODERN
        {
            return Some(error(
                id,
                -32022,
                "Unsupported protocol version",
                Some(json!({"supported": [MODERN], "requested": requested})),
            ));
        }
        let result = match method {
            "initialize" => {
                let requested = params.get("protocolVersion").and_then(Value::as_str);
                let version = requested
                    .filter(|version| LEGACY.contains(version))
                    .unwrap_or(LEGACY[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": server_info(),
                    "instructions": INSTRUCTIONS,
                })
            }
            "server/discover" => json!({
                "supportedVersions": [MODERN],
                "capabilities": {"tools": {}},
                "instructions": INSTRUCTIONS,
                "_meta": {"io.modelcontextprotocol/serverInfo": server_info()},
            }),
            "ping" => json!({}),
            "tools/list" => json!({"tools": tools()}),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call(name, &arguments) {
                    Some(Ok(text)) => {
                        json!({"content": [{"type": "text", "text": text}], "isError": false})
                    }
                    Some(Err(text)) => {
                        json!({"content": [{"type": "text", "text": text}], "isError": true})
                    }
                    None => return Some(error(id, -32602, &format!("Unknown tool: {name}"), None)),
                }
            }
            _ => return Some(error(id, -32601, "Method not found", None)),
        };
        let mut result = result;
        if modern.is_some() {
            result["resultType"] = json!("complete");
        }
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())
    }

    fn call(&self, name: &str, arguments: &Value) -> Option<Result<String, String>> {
        if !["list_meetings", "search_meetings", "get_meeting"].contains(&name) {
            return None;
        }
        if !Config::load(&self.data_dir).ai_access {
            return Some(Err(ACCESS_OFF.into()));
        }
        let number = |key: &str, default: u64, max: u64| {
            arguments
                .get(key)
                .and_then(Value::as_u64)
                .unwrap_or(default)
                .min(max)
        };
        let meetings = store::load_all(&self.data_dir);
        Some(match name {
            "list_meetings" => {
                let limit = number("limit", 20, 200) as usize;
                let offset = number("offset", 0, u64::MAX) as usize;
                let rows: Vec<Value> = meetings
                    .iter()
                    .skip(offset)
                    .take(limit)
                    .map(|meeting| {
                        json!({
                            "id": meeting.id,
                            "title": meeting_title(meeting),
                            "started_at": meeting.created_at,
                            "duration": clock(meeting.duration_ms),
                            "transcript_lines": meeting.lines.len(),
                            "has_summary": meeting.summary.is_some(),
                        })
                    })
                    .collect();
                Ok(json!({"total": meetings.len(), "meetings": rows}).to_string())
            }
            "search_meetings" => {
                let query = arguments
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if query.trim().is_empty() {
                    Err("Give a query with at least one word.".into())
                } else {
                    let limit = number("limit", 50, 200) as usize;
                    let hits: Vec<Value> = store::search(&meetings, query, limit)
                        .into_iter()
                        .map(|hit| {
                            json!({
                                "meeting_id": hit.id,
                                "meeting_title": hit.title,
                                "started_at": hit.created_at,
                                "time": clock(hit.start_ms),
                                "speaker": hit.speaker,
                                "text": hit.text,
                            })
                        })
                        .collect();
                    Ok(json!({"results": hits}).to_string())
                }
            }
            _ => {
                let id = arguments
                    .get("id")
                    .and_then(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok()));
                match id.and_then(|id| meetings.into_iter().find(|meeting| meeting.id == id)) {
                    None => Err("There's no meeting with that id. Use list_meetings or search_meetings to find one.".into()),
                    Some(meeting) => Ok(read_meeting(
                        &meeting,
                        number("start_line", 0, u64::MAX) as usize,
                        number("max_lines", 2000, 5000) as usize,
                    )),
                }
            }
        })
    }
}

fn server_info() -> Value {
    json!({"name": "hanasu", "title": "Hanasu meetings", "version": env!("CARGO_PKG_VERSION")})
}

fn read_meeting(meeting: &Meeting, start: usize, max: usize) -> String {
    let mut text = format!(
        "# {}\nStarted: {}\nDuration: {}\n",
        meeting_title(meeting),
        meeting.created_at,
        clock(meeting.duration_ms)
    );
    if let Some(summary) = &meeting.summary {
        text.push_str(&format!("\n## Summary\n{}\n", summary.trim()));
    }
    text.push_str("\n## Transcript\n");
    let shown = meeting.lines.iter().skip(start).take(max);
    for line in shown {
        text.push_str(&format!(
            "[{}] {}: {}\n",
            clock(line.start_ms),
            meeting.speaker_name(&line.speaker),
            line.text.trim()
        ));
    }
    let end = start.saturating_add(max);
    if end < meeting.lines.len() {
        text.push_str(&format!(
            "\n(Lines {start} to {end} of {}. Call get_meeting with start_line {end} for more.)\n",
            meeting.lines.len()
        ));
    }
    if meeting.lines.is_empty() {
        text.push_str("(No transcript yet.)\n");
    }
    // The model reads this; keep it to whole lines and well within a reply.
    assist::parts(&text, 400_000)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn tools() -> Value {
    let read_only = json!({"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false});
    json!([
        {
            "name": "list_meetings",
            "title": "List meetings",
            "description": "Lists meetings recorded with Hanasu, newest first, with their ids, titles, start times, and lengths.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "How many meetings to return. Defaults to 20."},
                    "offset": {"type": "integer", "minimum": 0, "description": "How many of the newest meetings to skip."}
                },
                "additionalProperties": false
            },
            "annotations": read_only,
        },
        {
            "name": "search_meetings",
            "title": "Search meetings",
            "description": "Finds transcript lines, titles, and summaries that contain every word of the query, ignoring case. Returns the meeting, time, speaker, and text of each match.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Words to look for."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "How many matches to return. Defaults to 50."}
                },
                "required": ["query"],
                "additionalProperties": false
            },
            "annotations": read_only,
        },
        {
            "name": "get_meeting",
            "title": "Read a meeting",
            "description": "Returns a meeting's title, summary, and transcript, one line per turn with its time and speaker.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": ["integer", "string"], "description": "The meeting id from list_meetings or search_meetings."},
                    "start_line": {"type": "integer", "minimum": 0, "description": "The first transcript line to return. Defaults to 0."},
                    "max_lines": {"type": "integer", "minimum": 1, "maximum": 5000, "description": "How many transcript lines to return. Defaults to 2000."}
                },
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": read_only,
        }
    ])
}

/// The command an assistant should run, for the setup text in the Meetings view.
pub fn command() -> String {
    std::env::current_exe()
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| "hanasu-dictation".into())
}

/// A ready-to-paste entry for the `mcpServers` setting of Claude Desktop and similar apps.
pub fn client_config() -> String {
    let config = json!({"mcpServers": {"hanasu": {"command": command(), "args": ["mcp"]}}});
    serde_json::to_string_pretty(&config).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meetings::store::{Line, YOU};

    fn server(access: bool) -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        let mut meeting = Meeting::new(42, true);
        meeting.title = "Budget review".into();
        meeting.duration_ms = 90_000;
        meeting.add_lines(vec![Line {
            start_ms: 65_000,
            end_ms: 70_000,
            speaker: YOU.into(),
            text: "The budget is approved".into(),
        }]);
        store::save(dir.path(), &meeting).unwrap();
        Config {
            ai_access: access,
            ..Config::default()
        }
        .save(dir.path())
        .unwrap();
        let server = Server {
            data_dir: dir.path().into(),
        };
        (dir, server)
    }

    fn ask(server: &Server, request: Value) -> Value {
        serde_json::from_str(&server.handle(&request.to_string()).unwrap()).unwrap()
    }

    fn call(server: &Server, name: &str, arguments: Value) -> Value {
        ask(
            server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": name, "arguments": arguments}}),
        )
    }

    #[test]
    fn legacy_clients_get_an_initialize_handshake_and_tools() {
        let (_dir, server) = server(true);
        let response = ask(
            &server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
        );
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["protocolVersion"], "2025-06-18");
        assert!(response["result"]["capabilities"]["tools"].is_object());
        assert!(response["result"].get("resultType").is_none());
        let unknown = ask(
            &server,
            json!({"jsonrpc": "2.0", "id": 9, "method": "initialize", "params": {"protocolVersion": "2099-01-01"}}),
        );
        assert_eq!(unknown["result"]["protocolVersion"], LEGACY[0]);
        assert_eq!(
            server.handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
            None
        );
        let tools = ask(
            &server,
            json!({"jsonrpc": "2.0", "id": "t", "method": "tools/list"}),
        );
        assert_eq!(tools["id"], "t");
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn modern_clients_discover_the_server_and_check_versions_per_request() {
        let (_dir, server) = server(true);
        let meta = json!({"io.modelcontextprotocol/protocolVersion": MODERN});
        let discover = ask(
            &server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {"_meta": meta}}),
        );
        assert_eq!(discover["result"]["supportedVersions"], json!([MODERN]));
        assert_eq!(discover["result"]["resultType"], "complete");
        let list = ask(
            &server,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"_meta": meta, "name": "list_meetings", "arguments": {}}}),
        );
        assert_eq!(list["result"]["resultType"], "complete");
        let old = ask(
            &server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "1900-01-01"}}}),
        );
        assert_eq!(old["error"]["code"], -32022);
        assert_eq!(old["error"]["data"]["requested"], "1900-01-01");
    }

    #[test]
    fn tools_read_meetings_only_when_access_is_on() {
        let (_dir, closed) = server(false);
        let refused = call(&closed, "list_meetings", json!({}));
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(refused["result"]["content"][0]["text"], ACCESS_OFF);

        let (_dir, open) = server(true);
        let list = call(&open, "list_meetings", json!({"limit": 5}));
        let text = list["result"]["content"][0]["text"].as_str().unwrap();
        let list: Value = serde_json::from_str(text).unwrap();
        assert_eq!(list["meetings"][0]["id"], 42);
        assert_eq!(list["meetings"][0]["duration"], "1:30");

        let search = call(
            &open,
            "search_meetings",
            json!({"query": "BUDGET approved"}),
        );
        let text = search["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(r#""time":"1:05""#), "{text}");

        let meeting = call(&open, "get_meeting", json!({"id": "42"}));
        let text = meeting["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("# Budget review\n"));
        assert!(text.contains("[1:05] You: The budget is approved\n"));

        assert_eq!(
            call(&open, "get_meeting", json!({"id": 7}))["result"]["isError"],
            true
        );
        assert_eq!(
            call(&open, "delete_meeting", json!({}))["error"]["code"],
            -32602
        );
    }

    #[test]
    fn malformed_messages_get_json_rpc_errors() {
        let (_dir, server) = server(true);
        assert_eq!(
            ask(
                &server,
                json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"})
            )["error"]["code"],
            -32601
        );
        let parse: Value = serde_json::from_str(&server.handle("{not json").unwrap()).unwrap();
        assert_eq!(parse["error"]["code"], -32700);
        assert_eq!(
            server.handle(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#),
            None
        );
        assert_eq!(server.handle(r#"{"jsonrpc":"2.0","result":{}}"#), None);
    }

    #[test]
    fn the_setup_text_runs_this_program_with_mcp() {
        let config: Value = serde_json::from_str(&client_config()).unwrap();
        assert_eq!(config["mcpServers"]["hanasu"]["args"], json!(["mcp"]));
        assert!(
            config["mcpServers"]["hanasu"]["command"]
                .as_str()
                .is_some_and(|command| !command.is_empty())
        );
    }
}
