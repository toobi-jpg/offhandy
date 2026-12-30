//! `offhandy mcp`: an MCP server on stdin and stdout, for programs whose tools come that way. Each line is a message of JSON-RPC. Since
//! 2026-07-28 a client names the version of the protocol in each request, before that it began with `initialize`. Both work.

use crate::client::{self, Engine};
use crate::{doctor, name, settings};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};
use std::{process, ptr, thread};
use windows_sys::Win32::System::IO::CancelIoEx;

/// The newest first. It is the only one without `initialize`.
const VERSIONS: [&str; 5] = ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Bytes of a message. It holds all that a call types.
const LONGEST: u64 = 1 << 20;
/// Calls at the same time.
const MOST: usize = 16;

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const NO_SUCH_METHOD: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const OTHER_VERSION: i32 = -32022;

/// A client that does not name its conversation gets one of its own, for as long as this server runs.
static SESSION: LazyLock<String> = LazyLock::new(|| {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    Some(client::session()).filter(|id| !id.is_empty()).unwrap_or_else(|| format!("mcp-{}-{:x}", process::id(), since.as_nanos()))
});

/// A call at work. Whoever takes it out of the list ends it: its own thread with an answer, or `cancel` without one.
struct Call {
    number: u64,
    id: Value,
    /// To the engine, as soon as it is there.
    pipe: Option<Arc<File>>,
}

static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());

fn take(which: impl Fn(&Call) -> bool) -> Option<Call> {
    let mut calls = CALLS.lock().unwrap();
    let at = calls.iter().position(which)?;
    Some(calls.remove(at))
}

/// Sends {"result": ...} or {"error": ...}. When nobody can say which request it answers, it has no id.
fn send(id: &Value, mut answer: Value) {
    answer["jsonrpc"] = "2.0".into();
    if id.is_string() || id.is_number() {
        answer["id"] = id.clone();
    }
    let mut out = io::stdout().lock();
    let _ = out.write_all((answer.to_string() + "\n").as_bytes()); // a client that has gone also closes stdin, and that ends this program
    let _ = out.flush();
}

fn refuse(code: i32, why: &str) -> Value {
    json!({"error": {"code": code, "message": why}})
}

fn result(mut result: Value, modern: bool) -> Value {
    if modern {
        result["resultType"] = "complete".into();
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server()});
    }
    json!({"result": result})
}

fn server() -> Value {
    json!({"name": name::NAME, "title": name::WINDOWS, "version": env!("CARGO_PKG_VERSION")})
}

fn instructions() -> String {
    format!(
        "{} Offhandy uses websites and Windows apps in the background, by the names of their controls, while the user goes on working.",
        settings::order()
    )
}

fn tool() -> Value {
    json!({
        "name": name::NAME,
        "title": name::WINDOWS,
        "description": format!("{}\n{}", settings::order(), include_str!("tool.txt").trim_end()),
        // else Claude Code shows only the name of the tool, and takes one that it sees; Antigravity reads files before its first call
        "_meta": {"anthropic/alwaysLoad": true, "antigravity/alwaysLoad": true},
        "inputSchema": {
            "type": "object",
            "properties": {"args": {"type": "array", "items": {"type": "string"}, "description": "The WINDOW and the steps, one word or value for each entry"}},
        },
        // It clicks what it is told to, also "Delete": so no client may repeat a call.
        "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true},
    })
}

/// Answers a message, or starts its steps. `begun`: the client has sent `initialize`.
fn receive(message: &Value, begun: &mut bool) {
    let (id, params) = (&message["id"], &message["params"]);
    let Some(method) = message["method"].as_str().filter(|_| message["jsonrpc"] == "2.0") else {
        if message["result"].is_null() && message["error"].is_null() {
            send(id, refuse(INVALID_REQUEST, "this is no message of JSON-RPC 2.0"));
        }
        return; // an answer, and nobody has asked
    };
    if message.get("id").is_none() {
        if method == "notifications/cancelled" {
            cancel(&params["requestId"]);
        }
        return;
    }
    if !id.is_string() && !id.is_number() {
        return send(id, refuse(INVALID_REQUEST, "the id of a request must be a string or a number"));
    }
    if !params.is_object() && !params.is_null() {
        return send(id, refuse(INVALID_PARAMS, "params must be an object"));
    }
    let named = |key: &str| &params["_meta"][format!("io.modelcontextprotocol/{key}")];
    let version = named("protocolVersion");
    let modern = !version.is_null();
    if modern && version != VERSIONS[0] {
        let mut answer = refuse(OTHER_VERSION, "Unsupported protocol version");
        answer["error"]["data"] = json!({"supported": VERSIONS, "requested": version});
        return send(id, answer);
    }
    if modern && !named("clientCapabilities").is_object() {
        return send(id, refuse(INVALID_PARAMS, "_meta lacks io.modelcontextprotocol/clientCapabilities"));
    }
    if !modern && !*begun && !matches!(method, "initialize" | "ping") {
        return send(id, refuse(INVALID_PARAMS, "_meta lacks io.modelcontextprotocol/protocolVersion, and there was no initialize before"));
    }
    let answer = match method {
        "initialize" => {
            let Some(wanted) = params["protocolVersion"].as_str() else {
                return send(id, refuse(INVALID_PARAMS, "protocolVersion must be a string"));
            };
            *begun = true;
            let version = VERSIONS[1..].iter().find(|known| **known == wanted).unwrap_or(&VERSIONS[1]);
            json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": server(), "instructions": instructions()})
        }
        "server/discover" => {
            // the user can change the order at any time
            json!({"supportedVersions": VERSIONS, "capabilities": {"tools": {}}, "instructions": instructions(), "ttlMs": 0, "cacheScope": "private"})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": [tool()], "ttlMs": 0, "cacheScope": "private"}),
        "tools/call" if params["name"] != name::NAME => return send(id, refuse(INVALID_PARAMS, "unknown tool")),
        "tools/call" => return call(id, &params["arguments"], modern),
        _ => return send(id, refuse(NO_SUCH_METHOD, "method not found")),
    };
    send(id, result(answer, modern));
}

fn said(text: &str, failed: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": failed})
}

/// The words of a command line, also when some of them stand in a list of their own.
fn words(from: &Value, to: &mut Vec<String>) -> bool {
    match from {
        Value::String(word) => to.push(word.clone()),
        Value::Number(number) => to.push(number.to_string()),
        Value::Array(all) => return all.iter().all(|word| words(word, to)),
        _ => return false,
    }
    true
}

/// Does the steps in a thread of their own, so that a ping or a cancel does not wait for them.
fn call(id: &Value, arguments: &Value, modern: bool) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let mut args = Vec::new();
    let right = match &arguments["args"] {
        Value::Null => arguments.is_null() || *arguments == json!({}),
        from => from.is_array() && words(from, &mut args),
    };
    if !right {
        let form = "FAILED: \"args\" must be a list of words, for example [\"page\", \"--click\", \"Save\", \"--list\"]. Nothing was done";
        return send(id, result(said(form, true), modern));
    }
    let session = match client::take_name(&mut args, &SESSION) {
        Ok(session) => session,
        Err(why) => return send(id, result(said(&format!("FAILED: {why}"), true), modern)),
    };
    if let Some(text) = client::about(&args) {
        return send(id, result(said(&text, false), modern));
    }
    let number = LAST.fetch_add(1, Ordering::Relaxed);
    {
        let mut calls = CALLS.lock().unwrap();
        if calls.len() >= MOST {
            drop(calls);
            return send(id, result(said("FAILED: too many calls are at work, so nothing was done; wait for one of them", true), modern));
        }
        calls.push(Call { number, id: id.clone(), pipe: None });
    }
    thread::spawn(move || {
        let answer = run(number, &args, &session);
        if let Some(call) = take(|call| call.number == number) {
            send(&call.id, result(answer, modern));
        }
    });
}

fn run(number: u64, args: &[String], session: &str) -> Value {
    if *args == ["doctor"] {
        let (lines, problems) = doctor::report();
        return said(&lines, problems);
    }
    if let Some(words) = settings::words(args) {
        let answer = settings::config(words, false);
        return said(&answer.clone().unwrap_or_else(|why| format!("FAILED: {why}")), answer.is_err());
    }
    if let Some(why) = settings::refused() {
        return said(&why, true); // some models call it all the same
    }
    let (mut lines, mut pictures) = (Vec::new(), Vec::new());
    let done = Engine::new().and_then(|engine| engine.connect()).and_then(|pipe| {
        let pipe = Arc::new(pipe);
        match CALLS.lock().unwrap().iter_mut().find(|call| call.number == number) {
            Some(call) => call.pipe = Some(pipe.clone()),
            None => return Ok(1), // cancelled already
        }
        client::ask(&pipe, args, session, true, |answer| {
            lines.extend(["out", "err"].iter().filter_map(|kind| answer[*kind].as_str()).map(str::to_string));
            let kind = |data: &str| if data.starts_with("/9j/") { "image/jpeg" } else { "image/png" }; // every JPEG begins so
            pictures.extend(answer["picture"].as_str().map(|data| json!({"type": "image", "data": data, "mimeType": kind(data)})));
        })
    });
    if let Err(why) = &done {
        lines.push(format!("FAILED: {why}"));
    } else if lines.iter().all(String::is_empty) {
        lines = vec!["done (no output)".into()]; // --done says nothing, and an empty text is an error for some clients
    }
    let asks = lines.iter().any(|line| line.starts_with("ASK THE USER FIRST")); // no error, only a question before the job
    let mut answer = said(&lines.join("\n"), done != Ok(0) && !asks);
    answer["content"].as_array_mut().unwrap().extend(pictures);
    answer
}

/// Stops a call, and nobody gets an answer: the engine stops the steps as soon as their pipe closes.
fn cancel(id: &Value) {
    let Some(pipe) = take(|call| call.id == *id).and_then(|call| call.pipe) else { return };
    // Beside the next messages, which do not wait for it. The thread of the call reads from the pipe, or will do so in a moment: one time can
    // be too early.
    thread::spawn(move || {
        for _ in 0..500 {
            if Arc::strong_count(&pipe) == 1 {
                return;
            }
            unsafe { CancelIoEx(pipe.as_raw_handle(), ptr::null()) };
            thread::sleep(Duration::from_millis(1));
        }
    });
}

pub fn main() {
    let (mut input, mut line, mut begun) = (io::stdin().lock(), Vec::new(), false);
    loop {
        line.clear();
        if !matches!((&mut input).take(LONGEST).read_until(b'\n', &mut line), Ok(n) if n > 0) {
            return; // the client has gone. The end of this program closes all pipes to the engine, and that stops the steps
        }
        if line.len() as u64 == LONGEST && !line.ends_with(b"\n") {
            let _ = input.skip_until(b'\n');
            send(&Value::Null, refuse(INVALID_REQUEST, "the message is longer than 1 MB"));
        } else if !line.trim_ascii().is_empty() {
            match serde_json::from_slice(&line) {
                Ok(Value::Array(batch)) if !batch.is_empty() => batch.iter().for_each(|message| receive(message, &mut begun)),
                Ok(message) => receive(&message, &mut begun),
                Err(error) => send(&Value::Null, refuse(PARSE_ERROR, &format!("this is no JSON: {error}"))),
            }
        }
    }
}
