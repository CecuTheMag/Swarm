//! Chat requests through Рояк (spec 0027): one unit per request, answered by a device of
//! the network that holds the model. A model's text cannot be compared between devices,
//! so the quorum is 1; the harness that asked judges the answer.

use super::Template;
use protocol::templates::chat::{ID, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, VERSION};
use protocol::templates::code::{Catalog, needs};
use serde_json::Value;
use std::sync::LazyLock;

pub struct Chat;

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(super::code::CATALOG_JSON).expect("the code catalog is valid")
});

/// The catalog's model a request names, if any.
pub fn model_of(params: &Value) -> Option<&'static str> {
    let id = params.get("model")?.as_str()?;
    CATALOG
        .models
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.id.as_str())
}

/// The catalog's model ids.
pub fn models() -> impl Iterator<Item = &'static str> {
    CATALOG.models.iter().map(|m| m.id.as_str())
}

impl Template for Chat {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        VERSION
    }

    /// The same catalog as writing code: the models and how they run.
    fn kernel_source(&self) -> Option<&'static str> {
        Some(super::code::CATALOG_JSON)
    }

    fn needs(&self, params: &Value) -> Option<String> {
        model_of(params).map(needs)
    }

    fn fixed_quorum(&self) -> Option<u32> {
        Some(1)
    }

    fn split(&self, params: &Value) -> Result<Vec<Value>, String> {
        if model_of(params).is_none() {
            return Err(format!(
                "unknown model {}; GET /v1/models lists them",
                params
                    .get("model")
                    .map_or("(none)".into(), |m| m.to_string())
            ));
        }
        let messages = params.get("messages").and_then(Value::as_array);
        if messages.is_none_or(|m| m.is_empty()) {
            return Err("messages must be a non-empty array".into());
        }
        let size = serde_json::to_vec(params).map_or(usize::MAX, |b| b.len());
        if size > MAX_REQUEST_BYTES {
            return Err(format!(
                "the request is {size} bytes; at most {MAX_REQUEST_BYTES}"
            ));
        }
        let mut unit = params.clone();
        if let Some(object) = unit.as_object_mut() {
            object.remove("stream");
            object.remove("stream_options");
        }
        Ok(vec![unit])
    }

    fn validate_output(&self, _unit_params: &Value, output: &Value) -> Result<(), String> {
        let size = serde_json::to_vec(output).map_or(usize::MAX, |b| b.len());
        if size > MAX_RESPONSE_BYTES {
            return Err(format!(
                "the answer is {size} bytes; at most {MAX_RESPONSE_BYTES}"
            ));
        }
        // The model's refusal of the request is an answer too: it goes back to the
        // harness, and another device would refuse it the same way.
        let refused = output.get("error").is_some_and(Value::is_object)
            && output
                .get("status")
                .and_then(Value::as_u64)
                .is_some_and(|s| (400..500).contains(&s));
        match output.get("choices").and_then(Value::as_array) {
            Some(choices) if !choices.is_empty() => Ok(()),
            _ if refused => Ok(()),
            _ => Err("the answer has no choices".into()),
        }
    }

    /// Never asked: one device answers.
    fn agree(&self, _unit_params: &Value, a: &Value, b: &Value) -> bool {
        a == b
    }

    fn aggregate(&self, _job_params: &Value, outputs: &[Value]) -> Result<Value, String> {
        outputs
            .first()
            .cloned()
            .ok_or_else(|| "no answer".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request() -> Value {
        json!({"model": models().next().unwrap(), "stream": true,
               "messages": [{"role": "user", "content": "hi"}],
               "tools": [{"type": "function", "function": {"name": "run", "parameters": {}}}]})
    }

    #[test]
    fn one_unit_without_stream_and_the_model_it_needs() {
        let units = Chat.split(&request()).unwrap();
        assert_eq!(units.len(), 1);
        assert!(units[0].get("stream").is_none());
        assert!(units[0].get("tools").is_some(), "tools pass through");
        assert_eq!(
            Chat.needs(&request()),
            Some(needs(models().next().unwrap()))
        );
        assert_eq!(Chat.fixed_quorum(), Some(1));
    }

    #[test]
    fn refuses_unknown_models_and_empty_requests() {
        let mut r = request();
        r["model"] = json!("gpt-5");
        assert!(Chat.split(&r).unwrap_err().contains("unknown model"));
        let mut r = request();
        r["messages"] = json!([]);
        assert!(Chat.split(&r).is_err());
        let unit = &Chat.split(&request()).unwrap()[0];
        assert!(Chat.validate_output(unit, &json!({"choices": []})).is_err());
        Chat.validate_output(unit, &json!({"choices": [{"message": {"content": "x"}}]}))
            .unwrap();
    }
}
