//! A chat answer that streams (spec 0033): the server-sent events of
//! `/v1/chat/completions` with `stream: true`, read as they arrive and put back together
//! into the message a non-streamed request would have given.

use serde_json::{Value, json};

/// The `data:` payloads of server-sent events, from bytes as they arrive.
#[derive(Debug, Default)]
pub struct Lines {
    buffer: Vec<u8>,
}

impl Lines {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut out = vec![];
        while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if let Some(data) = line.strip_prefix("data:") {
                out.push(data.trim_start().to_owned());
            }
        }
        out
    }
}

/// The chunks of a streamed answer, added up.
#[derive(Debug, Default)]
pub struct Answer {
    id: Option<Value>,
    model: Option<Value>,
    content: String,
    reasoning: String,
    calls: Vec<(String, String, String)>,
    finish: Option<Value>,
    usage: Option<Value>,
    timings: Option<Value>,
}

impl Answer {
    /// Adds one chunk; answers its text pieces for the window (`content`,
    /// `reasoning_content`), or the error the stream ended with.
    pub fn add(&mut self, chunk: &Value) -> Result<Vec<Value>, String> {
        if let Some(e) = chunk.get("error") {
            return Err(e
                .get("message")
                .and_then(Value::as_str)
                .map_or_else(|| e.to_string(), str::to_owned));
        }
        if self.id.is_none() {
            self.id = chunk.get("id").cloned();
        }
        if self.model.as_ref().is_none_or(|m| m == "") {
            self.model = chunk.get("model").cloned();
        }
        if let Some(u) = chunk.get("usage").filter(|u| !u.is_null()) {
            self.usage = Some(u.clone());
        }
        if let Some(t) = chunk.get("timings") {
            self.timings = Some(t.clone());
        }
        let mut pieces = vec![];
        let Some(choice) = chunk.pointer("/choices/0") else {
            return Ok(pieces);
        };
        if let Some(f) = choice.get("finish_reason").filter(|f| !f.is_null()) {
            self.finish = Some(f.clone());
        }
        let Some(delta) = choice.get("delta") else {
            return Ok(pieces);
        };
        for (key, text) in [
            ("content", &mut self.content),
            ("reasoning_content", &mut self.reasoning),
        ] {
            if let Some(t) = delta
                .get(key)
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                text.push_str(t);
                pieces.push(json!({ key: t }));
            }
        }
        for call in delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            while self.calls.len() <= index {
                self.calls.push(Default::default());
            }
            let slot = &mut self.calls[index];
            if let Some(id) = call.get("id").and_then(Value::as_str) {
                slot.0 = id.to_owned();
            }
            if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                slot.1.push_str(name);
            }
            if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str) {
                slot.2.push_str(args);
            }
        }
        Ok(pieces)
    }

    /// The whole answer, as a non-streamed `chat.completion`.
    pub fn finish(self) -> Value {
        let mut message = json!({ "role": "assistant" });
        message["content"] = if self.content.is_empty() && !self.calls.is_empty() {
            Value::Null
        } else {
            json!(self.content)
        };
        if !self.reasoning.is_empty() {
            message["reasoning_content"] = json!(self.reasoning);
        }
        if !self.calls.is_empty() {
            message["tool_calls"] = self
                .calls
                .into_iter()
                .map(|(id, name, arguments)| {
                    json!({"id": id, "type": "function",
                           "function": {"name": name, "arguments": arguments}})
                })
                .collect();
        }
        let mut answer = json!({
            "id": self.id.unwrap_or(json!("chatcmpl")),
            "object": "chat.completion",
            "model": self.model.unwrap_or(json!("")),
            "choices": [{"index": 0, "message": message,
                         "finish_reason": self.finish.unwrap_or(json!("stop"))}],
        });
        if let Some(u) = self.usage {
            answer["usage"] = u;
        }
        if let Some(t) = self.timings {
            answer["timings"] = t;
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the coordinator sends (spec 0033): an opening chunk, pieces, a comment while
    /// it waits, the end with the tool call, then `[DONE]`.
    const STREAM: &str = concat!(
        "data: {\"id\":\"chatcmpl-j\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"Hm.\"},\"finish_reason\":null}]}\n\n",
        ": waiting for the device\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Чета \"},\"finish_reason\":null}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"файла.\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-1\",\"model\":\"q\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"a.py\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}],\"timings\":{\"predicted_per_second\":32.0}}\n\n",
        "data: [DONE]\n\n",
    );

    #[test]
    fn a_stream_becomes_the_whole_message_and_its_pieces() {
        let mut lines = Lines::default();
        let mut answer = Answer::default();
        let mut pieces = vec![];
        let mut done = false;
        for part in STREAM.as_bytes().chunks(5) {
            for data in lines.push(part) {
                if data == "[DONE]" {
                    done = true;
                } else {
                    pieces.extend(answer.add(&serde_json::from_str(&data).unwrap()).unwrap());
                }
            }
        }
        assert!(done);
        assert_eq!(pieces.len(), 3);
        let whole = answer.finish();
        let m = &whole["choices"][0]["message"];
        assert_eq!(m["content"], "Чета файла.");
        assert_eq!(m["reasoning_content"], "Hm.");
        assert_eq!(
            m["tool_calls"][0]["function"]["arguments"],
            "{\"path\":\"a.py\"}"
        );
        assert_eq!(whole["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(whole["timings"]["predicted_per_second"], 32.0);
        assert_eq!(whole["model"], "q");
    }

    #[test]
    fn an_error_in_the_stream_ends_it() {
        let mut a = Answer::default();
        let e = a
            .add(&json!({"error": {"message": "no connected device", "type": "server_error"}}))
            .unwrap_err();
        assert_eq!(e, "no connected device");
    }
}
