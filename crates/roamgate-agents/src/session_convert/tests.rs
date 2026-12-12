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
            match convert(agent, transcript, &ctx) {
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
