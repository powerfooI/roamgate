//! The writers against their golden files, `contract/vectors/session-convert.json`:
//! a conversation in, each agent's session out (its lines, or an AGY
//! database's rows). `SESSION_CONVERT_BLESS=1 cargo test -p roamgate-agents
//! session_convert` writes what they give now as the expected results.

use serde_json::{Value, json};

use super::*;
use roamgate_protocol::vectors;

fn context(value: &Value) -> WriteContext {
    WriteContext {
        session_id: value["session_id"].as_str().unwrap().to_owned(),
        cwd: value["cwd"].as_str().unwrap().to_owned(),
        now_ms: value["now_ms"].as_i64().unwrap(),
        model: value["model"].as_str().map(str::to_owned),
    }
}

fn lines(bytes: &[u8]) -> Value {
    Value::Array(
        String::from_utf8_lossy(bytes)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
    )
}

fn run(call: &vectors::Call) -> Value {
    match call.target().as_str() {
        "sessionConvert.convert" => {
            let agent = call.args[0].as_str().unwrap();
            let transcript: Transcript = serde_json::from_value(call.args[1].clone()).unwrap();
            let ctx = context(&call.args[2]);
            let max_bytes = call
                .args
                .get(3)
                .and_then(Value::as_u64)
                .map_or(MAX_SESSION_BYTES, |n| n as usize);
            match convert_within(agent, transcript, &ctx, max_bytes) {
                None => Value::Null,
                Some(Err(error)) => json!({"error": error}),
                Some(Ok(native)) => json!({
                    "session_id": native.session_id,
                    "relative_path": native.relative_path,
                    "turns": native.turns,
                    "left_out": native.left_out.len(),
                    "content": if agent == "agy" { agy::dump(&native.bytes) } else { lines(&native.bytes) },
                }),
            }
        }
        "sessionConvert.append" => {
            let agent = call.args[0].as_str().unwrap();
            let existing: Transcript = serde_json::from_value(call.args[1].clone()).unwrap();
            let existing = convert(agent, existing, &context(&call.args[2]))
                .unwrap()
                .unwrap()
                .bytes;
            let since: Transcript = serde_json::from_value(call.args[3].clone()).unwrap();
            match append(agent, &existing, since, &context(&call.args[4])) {
                None => Value::Null,
                Some(Err(error)) => json!({"error": error}),
                Some(Ok((bytes, turns))) => json!({
                    "turns": turns,
                    "content": if agent == "agy" { agy::dump(&bytes) } else { lines(&bytes) },
                }),
            }
        }
        "sessionConvert.leftAt" => {
            let transcript: Transcript = serde_json::from_value(call.args[0].clone()).unwrap();
            let names: Vec<&str> = call.args[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|name| name.as_str().unwrap())
                .collect();
            json!(transcript.left_at(&names, call.args[2].as_u64().unwrap() as usize))
        }
        "sessionConvert.fromTrajectory" => {
            let images: ImageMap = serde_json::from_value(call.args[1].clone()).unwrap();
            let transcript = Transcript::from_trajectory(&call.args[0], &images).normalized();
            serde_json::to_value(transcript).unwrap()
        }
        "sessionConvert.shellRoot" => {
            json!(shell_root(call.args[0].as_str().unwrap()))
        }
        other => panic!("unknown function {other}"),
    }
}

#[test]
fn session_convert_vectors() {
    let path = vectors::dir().join("session-convert.json");
    let file = vectors::load("session-convert");
    assert!(!file.cases.is_empty());
    if std::env::var_os("SESSION_CONVERT_BLESS").is_some() {
        let mut doc: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for (c, case) in file.cases.iter().enumerate() {
            for (k, call) in case.calls.iter().enumerate() {
                doc["cases"][c]["calls"][k]["result"] = run(call);
            }
        }
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&doc).unwrap()),
        )
        .unwrap();
        return;
    }
    for case in &file.cases {
        for call in &case.calls {
            let expected = call.result.clone().unwrap_or(Value::Null);
            assert_eq!(run(call), expected, "{}", case.title());
        }
    }
}

#[test]
fn every_writer_preserves_large_messages_outputs_and_full_history() {
    let user = format!("{}USER-MIDDLE{}", "u".repeat(70_000), "v".repeat(70_000));
    let assistant = format!(
        "{}ASSISTANT-MIDDLE{}",
        "a".repeat(70_000),
        "b".repeat(70_000)
    );
    let output = format!("{}OUTPUT-MIDDLE{}", "x".repeat(20_000), "y".repeat(20_000));
    let mut turns = Vec::new();
    for i in 0..8 {
        turns.push(json!({"role": "user", "text": format!("exchange-{i}:{}", "h".repeat(80_000))}));
        turns.push(json!({"role": "assistant", "text": format!("reply-{i}")}));
    }
    turns.push(json!({"role": "user", "text": user}));
    turns.push(json!({"role": "assistant", "text": assistant, "calls": [
        {"id": "tool_1", "name": "Bash", "arguments": {"command": "test"}, "output": output}
    ]}));
    let transcript: Transcript = serde_json::from_value(json!({"turns": turns})).unwrap();
    assert!(transcript.turns.iter().map(Turn::weight).sum::<usize>() > 400_000);
    let ctx = WriteContext {
        session_id: "test-session".into(),
        cwd: "/work".into(),
        now_ms: 1_765_000_000_000,
        model: None,
    };
    let native = convert("maki", transcript.clone(), &ctx).unwrap().unwrap();
    assert!(native.left_out.is_empty());
    assert_eq!(native.turns, transcript.turns.len());
    let records = lines(&native.bytes);
    let messages: Vec<_> = records
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["t"] == "msg")
        .collect();
    assert_eq!(messages.len(), 19);
    for i in 0..8 {
        assert_eq!(
            messages[i * 2]["d"]["content"][0]["text"],
            turns[i * 2]["text"]
        );
        assert_eq!(
            messages[i * 2 + 1]["d"]["content"][0]["text"],
            turns[i * 2 + 1]["text"]
        );
    }
    assert_eq!(messages[16]["d"]["content"][0]["text"], user);
    assert_eq!(messages[17]["d"]["content"][0]["text"], assistant);
    let result = &messages[18]["d"]["content"][0];
    assert_eq!(result["content"], output);
    assert!(
        result["content"]
            .as_str()
            .unwrap()
            .contains("OUTPUT-MIDDLE")
    );
    assert_eq!(result["tool_use_id"], messages[17]["d"]["content"][1]["id"]);

    // Every other writer keeps it whole too.
    for agent in ["claude", "codex", "agy"] {
        let native = convert(agent, transcript.clone(), &ctx).unwrap().unwrap();
        assert!(native.left_out.is_empty(), "{agent}");
        assert_eq!(native.turns, transcript.turns.len(), "{agent}");
    }
}

#[test]
fn new_ids_are_of_each_agent_s_kind() {
    let maki = writer("maki").unwrap().new_session_id(1_765_000_000_000);
    assert!((21..=22).contains(&maki.len()), "{maki}");
    assert!(
        maki.chars()
            .all(|c| c.is_ascii_alphanumeric() && !"0OIl".contains(c))
    );
    let codex = writer("codex").unwrap().new_session_id(1_765_000_000_000);
    assert_eq!(&codex[14..15], "7");
    assert_eq!(writer("claude").unwrap().new_session_id(0).len(), 36);
    assert!(writer("pi").is_none());
}

#[test]
fn maki_ids_decode_to_a_uuid_v7_of_the_time() {
    let bytes = maki::uuid_v7(1_765_000_000_000, [0xff; 10]);
    let text = maki::base58(bytes);
    // Decoded back: the time in the first six bytes, version 7.
    let mut n: u128 = 0;
    for c in text.bytes() {
        let digit = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
            .iter()
            .position(|d| *d == c)
            .unwrap();
        n = n * 58 + digit as u128;
    }
    let back = n.to_be_bytes();
    assert_eq!(back, bytes);
    assert_eq!(
        u64::from_be_bytes([0, 0, back[0], back[1], back[2], back[3], back[4], back[5]]),
        1_765_000_000_000
    );
    assert_eq!(back[6] >> 4, 7);
}

#[test]
fn an_agy_database_reads_back_as_the_conversation() {
    let transcript: Transcript = serde_json::from_value(json!({"turns": [
        {"role": "user", "text": "the secret word is PELICAN-42"},
        {"role": "assistant", "text": "Noted", "calls": [
            {"id": "toolu_1", "name": "Bash", "arguments": {"command": "cat build.txt"}, "output": "Build number: 7731"}
        ]},
        {"role": "assistant", "text": "Build 7731"},
    ]}))
    .unwrap();
    let ctx = WriteContext {
        session_id: "11111111-2222-4333-8444-555555555555".into(),
        cwd: "/work".into(),
        now_ms: 1_765_000_000_000,
        model: None,
    };
    let native = convert("agy", transcript, &ctx).unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(&native.relative_path);
    std::fs::write(&path, &native.bytes).unwrap();
    // Roamgate's own reader, as the chat reads AGY's sessions.
    let records = crate::antigravity::read_antigravity_session_records(&path.to_string_lossy());
    let file = crate::session::SessionFile {
        path: path.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let trajectory = crate::trajectory::project_agent_trajectory("agy", &file, &records);
    let back = Transcript::from_trajectory(&trajectory, &ImageMap::new()).normalized();
    let text = serde_json::to_string(&back).unwrap();
    assert!(text.contains("PELICAN-42"), "{text}");
    assert!(text.contains("Build number: 7731"), "{text}");
    assert!(text.contains("\"name\":\"Bash\""), "{text}");
    assert!(text.contains("Build 7731"), "{text}");
}

fn read_back_agy(bytes: &[u8], name: &str) -> Transcript {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let records = crate::antigravity::read_antigravity_session_records(&path.to_string_lossy());
    let file = crate::session::SessionFile {
        path: path.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let trajectory = crate::trajectory::project_agent_trajectory("agy", &file, &records);
    Transcript::from_trajectory(&trajectory, &ImageMap::new()).normalized()
}

#[test]
fn an_agy_session_appended_to_reads_back_as_its_turns_then_the_new_ones() {
    let ctx = WriteContext {
        session_id: "11111111-2222-4333-8444-555555555555".into(),
        cwd: "/work".into(),
        now_ms: 1_765_000_000_000,
        model: None,
    };
    let before: Transcript = serde_json::from_value(json!({"turns": [
        {"role": "user", "text": "the secret word is PELICAN-42"},
        {"role": "assistant", "text": "Noted", "calls": [
            {"id": "toolu_1", "name": "Bash", "arguments": {"command": "cat build.txt"}, "output": "Build number: 7731"}
        ]},
        {"role": "assistant", "text": "Build 7731"},
    ]}))
    .unwrap();
    let since: Transcript = serde_json::from_value(json!({"turns": [
        {"role": "user", "text": "now add the tests"},
        {"role": "assistant", "text": "Added", "calls": [
            {"id": "call_9", "name": "write_file", "arguments": {"path": "t.rs"}, "output": "written"}
        ]},
        {"role": "assistant", "text": "Tests in t.rs"},
    ]}))
    .unwrap();
    let existing = convert("agy", before, &ctx).unwrap().unwrap().bytes;
    let later = WriteContext {
        now_ms: 1_765_000_100_000,
        ..ctx
    };
    let (bytes, turns) = append("agy", &existing, since, &later).unwrap().unwrap();
    assert_eq!(turns, 3);
    let back = read_back_agy(&bytes, "11111111-2222-4333-8444-555555555555.db");
    let texts: Vec<String> = back
        .turns
        .iter()
        .map(|turn| match turn {
            Turn::User { text, .. } | Turn::Assistant { text, .. } => text.clone(),
        })
        .collect();
    assert_eq!(
        texts,
        [
            "the secret word is PELICAN-42",
            "Noted",
            "Build 7731",
            "now add the tests",
            "Added",
            "Tests in t.rs"
        ]
    );
}

/// A conversation far past every model's window: 400 exchanges, each
/// tool output 40k characters, one of them 2M, a message of 300k.
fn large_transcript() -> Transcript {
    let mut turns = Vec::new();
    for n in 0..400 {
        turns.push(Turn::User {
            text: format!("request {n} {}", "r".repeat(2_000)),
            images: vec![],
            images_left_out: 0,
            at: None,
        });
        let output = if n == 7 {
            format!("BIG-START{}BIG-END", "o".repeat(2_000_000))
        } else {
            format!("output {n} {}end {n}", "o".repeat(40_000))
        };
        turns.push(Turn::Assistant {
            text: if n == 3 {
                format!("LONG-START{}LONG-END", "a".repeat(300_000))
            } else {
                format!("answer {n}")
            },
            calls: vec![ToolCall {
                id: format!("call_{n}"),
                name: "Bash".into(),
                arguments: json!({"command": format!("step {n}")}),
                output,
                is_error: false,
            }],
            model: None,
            at: None,
        });
        turns.push(Turn::Assistant {
            text: format!("done {n}"),
            calls: vec![],
            model: None,
            at: None,
        });
    }
    Transcript { turns }
}

#[test]
fn every_writer_keeps_a_conversation_past_any_window_whole() {
    let transcript = large_transcript();
    for agent in ["claude", "maki", "agy", "codex"] {
        let writer = writer(agent).unwrap();
        let ctx = WriteContext {
            session_id: writer.new_session_id(1_765_000_000_000),
            cwd: "/work".into(),
            now_ms: 1_765_000_000_000,
            model: None,
        };
        let native = convert(agent, transcript.clone(), &ctx).unwrap().unwrap();
        assert!(native.left_out.is_empty(), "{agent}");
        assert_eq!(native.turns, 1200, "{agent}");
        let text = if agent == "agy" {
            serde_json::to_string(&read_back_agy(&native.bytes, "x.db")).unwrap()
        } else {
            String::from_utf8(native.bytes.clone()).unwrap()
        };
        for marker in [
            "request 0 ",
            "end 0",
            "BIG-END",
            "LONG-END",
            "output 399 ",
            "done 399",
        ] {
            assert!(text.contains(marker), "{agent} lost {marker}");
        }
        assert!(text.contains(&"o".repeat(2_000_000)), "{agent}");
    }
}

#[test]
fn a_written_session_says_how_much_of_the_window_it_takes() {
    let transcript = large_transcript();
    let tokens = transcript.clone().normalized().estimated_tokens();
    assert!(tokens > 1_000_000, "{tokens}");
    let ctx = WriteContext {
        session_id: "11111111-2222-4333-8444-555555555555".into(),
        cwd: "/work".into(),
        now_ms: 1_765_000_000_000,
        model: None,
    };
    // Claude Code compacts from its last answer's usage.
    let claude = convert("claude", transcript.clone(), &ctx)
        .unwrap()
        .unwrap();
    let last_usage = String::from_utf8(claude.bytes)
        .unwrap()
        .lines()
        .rev()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|record| record["type"] == "assistant")
        .unwrap()["message"]["usage"]["input_tokens"]
        .as_u64()
        .unwrap() as usize;
    assert!(last_usage >= tokens * 9 / 10, "{last_usage} of {tokens}");
    // Codex, from the rollout's last token count.
    let codex = convert("codex", transcript, &ctx).unwrap().unwrap();
    let count = String::from_utf8(codex.bytes)
        .unwrap()
        .lines()
        .rev()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|line| line["payload"]["type"] == "token_count")
        .unwrap();
    assert_eq!(
        count["payload"]["info"]["last_token_usage"]["total_tokens"].as_u64(),
        Some(tokens as u64)
    );
}

#[test]
fn past_the_most_a_session_may_weigh_the_left_out_turns_read_whole_in_markdown() {
    let transcript = large_transcript();
    let ctx = WriteContext {
        session_id: "11111111-2222-4333-8444-555555555555".into(),
        cwd: "/work".into(),
        now_ms: 1_765_000_000_000,
        model: None,
    };
    let native = convert_within("claude", transcript, &ctx, 4_000_000)
        .unwrap()
        .unwrap();
    assert!(native.bytes.len() <= 4_000_000, "{}", native.bytes.len());
    assert!(!native.left_out.is_empty());
    assert_eq!(native.turns + native.left_out.len(), 1200);
    let markdown = left_out_markdown(&native.left_out, "AGY session x");
    assert!(markdown.starts_with("# The start of this conversation"));
    assert!(markdown.contains("request 0 "));
    assert!(markdown.contains("BIG-END"));
    assert!(markdown.contains("### Tool call Bash (call_0)"));
}

#[test]
fn oversized_single_turn_does_not_bypass_the_native_session_limit() {
    let transcript: Transcript = serde_json::from_value(json!({
        "turns": [{"role": "user", "text": "x".repeat(4096)}]
    }))
    .unwrap();
    let ctx = WriteContext {
        session_id: "11111111-2222-4333-8444-555555555555".into(),
        cwd: "/work".into(),
        now_ms: 1_765_000_000_000,
        model: None,
    };
    assert!(
        convert_within("claude", transcript, &ctx, 2048)
            .unwrap()
            .is_err()
    );
}
