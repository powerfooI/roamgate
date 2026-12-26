//! A socket watches one open chat. Keep the SDK process independent of the
//! socket, and never wait for a slow client on the agent's event path.
use std::sync::Arc;
use std::time::Duration;

use roamgate_channel::protocol::{Message, RpcError};
use roamgate_http::front::Sockets;
use serde_json::{Value, json};

use super::{Chat, Chats, Result, field};

impl Chats {
    pub async fn browser_call(
        &self,
        args: Value,
        socket: Option<u64>,
        sockets: Sockets,
    ) -> Result<Value> {
        let Some(socket_id) = socket.filter(|_| args.get("watch").is_some()) else {
            return self.call(args).await;
        };
        let token = field(&args, "watch")?;
        if token.len() > 128 {
            return Err(RpcError::new("Invalid chat subscription"));
        }
        match field(&args, "op")? {
            "unwatch" => {
                sockets.unwatch_chat(socket_id, token);
                Ok(json!({"ok":true}))
            }
            "state" => {
                let id = field(&args, "id")?;
                let directory = self.directory.get_or_try_init(|| self.load()).await?;
                let chat = directory
                    .lock()
                    .await
                    .chats
                    .get(id)
                    .cloned()
                    .ok_or_else(|| RpcError::new("Unknown local chat"))?;
                // Subscribe before taking the snapshot. A change before the
                // RPC reply is delivered is covered by the revision chain.
                let mut updates = chat.view.revision.subscribe();
                let mut initial = chat.state(&args);
                let Some(closed) = sockets.watch_chat(socket_id, token.to_owned()) else {
                    return Ok(initial);
                };
                let token = token.to_owned();
                initial["watch"] = json!(token);
                let mut cursor = Cursor::new(&initial, &args);
                let chat = Arc::downgrade(&chat);
                tokio::spawn(async move {
                    let stream = async {
                        while updates.changed().await.is_ok() {
                            // Batch token bursts, including block corrections.
                            tokio::time::sleep(Duration::from_millis(60)).await;
                            updates.borrow_and_update();
                            let Some(chat) = chat.upgrade() else { break };
                            let Some(mut patch) = cursor.next(&chat) else {
                                continue;
                            };
                            patch["watch"] = json!(token);
                            sockets.from_core(Message::WsSend {
                                socket_id,
                                data: json!({"native_chat":patch}).to_string(),
                                binary: false,
                                context: Some("native-chat".to_owned()),
                                key: Some("native-chat".to_owned()),
                            });
                        }
                    };
                    tokio::select! {
                        biased;
                        _ = closed => (),
                        _ = stream => (),
                    }
                });
                Ok(initial)
            }
            _ => self.call(args).await,
        }
    }
}

// Only the last turn is mutable. Retain it across a turn boundary until
// its final edits have been delivered, even when another device sent next.
struct Cursor {
    revision: Value,
    start: usize,
    messages: Vec<Value>,
}

impl Cursor {
    fn new(state: &Value, args: &Value) -> Self {
        if state["unchanged"] == true {
            return Self {
                revision: args["revision"].clone(),
                start: args["since"].as_u64().unwrap_or(0) as usize,
                messages: vec![],
            };
        }
        let messages = state["messages"].as_array().unwrap();
        let last = messages
            .iter()
            .rposition(|m| m["role"] == "user")
            .unwrap_or(0);
        Self {
            revision: state["revision"].clone(),
            start: state["from"].as_u64().unwrap() as usize + last,
            messages: messages[last..].to_vec(),
        }
    }

    fn next(&mut self, chat: &Chat) -> Option<Value> {
        let mut state = chat.state(&json!({"revision":self.revision,"since":self.start}));
        if state["unchanged"] == true {
            return None;
        }
        let previous = std::mem::replace(self, Self::new(&state, &Value::Null));
        state["base"] = previous.revision;
        compact(&mut state, previous.start, &previous.messages);
        Some(state)
    }
}

fn compact(state: &mut Value, start: usize, previous: &[Value]) {
    if state["from"] != start {
        return;
    }
    let messages = state["messages"].as_array_mut().unwrap();
    let same = messages
        .iter()
        .zip(previous)
        .take_while(|(a, b)| a == b)
        .count();
    messages.drain(..same);
    // Only send newly generated text when an assistant block grows.
    // A rewrite (e.g. block_stop) replaces the block instead.
    let mut from = start + same;
    if let (Some(a), Some(b)) = (previous.get(same), messages.first())
        && a["role"] == "assistant"
        && b["role"] == "assistant"
        && a["key"] == b["key"]
        && let (Some(old), Some(new)) = (a["text"].as_str(), b["text"].as_str())
        && let Some(tail) = new.strip_prefix(old)
    {
        let append = json!(tail);
        messages.remove(0);
        state["append"] = append;
        from += 1;
    }
    state["from"] = json!(from);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_append_to_the_same_streaming_block() {
        let old = json!({"role":"assistant","key":["m",0],"text":"ab"});
        for (key, text, append) in [(0, "abc", true), (0, "new", false), (1, "abc", false)] {
            let block = json!({"role":"assistant","key":["m",key],"text":text});
            let mut patch = json!({"from":4,"messages":[block]});
            compact(&mut patch, 4, std::slice::from_ref(&old));
            if append {
                assert_eq!(patch, json!({"from":5,"append":"c","messages":[]}));
            } else {
                assert_eq!(patch, json!({"from":4,"messages":[block]}));
            }
        }
    }
}
