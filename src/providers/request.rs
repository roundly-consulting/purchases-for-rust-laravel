//! What a provider reads from an HTTP request: the raw body, the headers and the input, with
//! Laravel's `Request::input()` semantics (the JSON or form body, then the query string).

use percent_encoding::percent_decode_str;
use serde_json::{Map, Value};

use crate::data_set;

/// An incoming store request, decoupled from the HTTP stack so a provider (and a test) can build
/// one by hand. [`from_http`](Self::from_http) takes it from a Laravel Rust request.
#[derive(Clone, Default)]
pub struct ProviderRequest {
    content: Vec<u8>,
    headers: Vec<(String, String)>,
    query: Map<String, Value>,
    body: Map<String, Value>,
}

impl std::fmt::Debug for ProviderRequest {
    // Headers carry bearer tokens and signatures: only their names are shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRequest")
            .field("content_length", &self.content.len())
            .field(
                "headers",
                &self.headers.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl ProviderRequest {
    /// An empty request.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A request carrying `body` as JSON (`Content-Type: application/json`).
    #[must_use]
    pub fn json(body: &Value) -> Self {
        Self::new().body(body.to_string(), "application/json")
    }

    /// The raw body and its content type; a JSON or URL-encoded form body becomes the input.
    #[must_use]
    pub fn body(mut self, content: impl Into<Vec<u8>>, content_type: &str) -> Self {
        self.content = content.into();
        self.headers.retain(|(name, _)| name != "content-type");
        self.headers.push(("content-type".to_owned(), content_type.to_owned()));
        self.parse_body();
        self
    }

    /// A header (the name is case-insensitive; a repeat replaces the earlier value).
    #[must_use]
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        let name = name.to_ascii_lowercase();
        self.headers.retain(|(held, _)| *held != name);
        self.headers.push((name.clone(), value.into()));
        if name == "content-type" {
            self.parse_body();
        }
        self
    }

    /// The query string (`token=…&a[b]=c`), parsed like PHP's `parse_str`.
    #[must_use]
    pub fn query_string(mut self, query: &str) -> Self {
        self.query = parse_query(query);
        self
    }

    /// The request a Laravel Rust handler received.
    #[must_use]
    pub fn from_http(request: &laravel::http::Request) -> Self {
        let mut built = Self::new();
        for (name, value) in request.headers() {
            if let Ok(value) = value.to_str() {
                built
                    .headers
                    .push((name.as_str().to_ascii_lowercase(), value.to_owned()));
            }
        }
        built.content = request.content().map_or_default(|bytes| bytes.to_vec());
        built.query = parse_query(request.uri().query().unwrap_or(""));
        built.parse_body();
        built
    }

    /// The body exactly as it was sent (`getContent()`).
    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }

    /// The body as text, lossily.
    #[must_use]
    pub fn content_text(&self) -> String {
        String::from_utf8_lossy(&self.content).into_owned()
    }

    /// A header's value.
    #[must_use]
    pub fn header_value(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(held, _)| *held == name)
            .map(|(_, value)| value.as_str())
    }

    /// The `Authorization: Bearer` token (`bearerToken()`).
    #[must_use]
    pub fn bearer_token(&self) -> Option<&str> {
        let header = self.header_value("authorization")?;
        let position = header.to_ascii_lowercase().find("bearer ")?;
        let token = header[position + 7..].split(',').next().unwrap_or("").trim();
        (!token.is_empty()).then_some(token)
    }

    /// A query-string value (`query()`), by key or dot path.
    #[must_use]
    pub fn query(&self, key: &str) -> Option<&Value> {
        data_set::get(&self.query, key)
    }

    /// An input value (`input()`): the body's, else the query string's, by key or dot path.
    #[must_use]
    pub fn input(&self, key: &str) -> Option<&Value> {
        data_set::get(&self.body, key).or_else(|| data_set::get(&self.query, key))
    }

    fn parse_body(&mut self) {
        let content_type = self.header_value("content-type").unwrap_or("").to_ascii_lowercase();
        self.body = if content_type.contains("/json") || content_type.contains("+json") {
            match serde_json::from_slice::<Value>(&self.content) {
                Ok(Value::Object(map)) => map,
                _ => Map::new(),
            }
        } else if content_type.starts_with("application/x-www-form-urlencoded") {
            parse_query(&String::from_utf8_lossy(&self.content))
        } else {
            Map::new()
        };
    }
}

/// PHP's `parse_str`: `+` is a space, `a[b]=c` nests, `a[]=c` appends.
fn parse_query(query: &str) -> Map<String, Value> {
    let mut parsed = Map::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode(key);
        let value = decode(value);
        let (head, rest) = match key.find('[') {
            Some(index) if index > 0 && key.ends_with(']') => (&key[..index], Some(&key[index..])),
            _ => (key.as_str(), None),
        };
        if head.is_empty() {
            continue;
        }
        let path: Vec<String> = rest.map_or_else(Vec::new, |rest| {
            rest.trim_start_matches('[')
                .trim_end_matches(']')
                .split("][")
                .map(str::to_owned)
                .collect()
        });
        insert(&mut parsed, head, &path, Value::String(value));
    }
    parsed
}

fn insert(map: &mut Map<String, Value>, key: &str, path: &[String], value: Value) {
    let Some((next, rest)) = path.split_first() else {
        map.insert(key.to_owned(), value);
        return;
    };
    let entry = map.entry(key.to_owned()).or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    if let Value::Object(inner) = entry {
        let key = if next.is_empty() {
            let index = inner
                .keys()
                .filter_map(|key| key.parse::<usize>().ok())
                .max()
                .map_or(0, |max| max + 1);
            index.to_string()
        } else {
            next.clone()
        };
        insert(inner, &key, rest, value);
    }
}

fn decode(text: &str) -> String {
    percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_reads_input_like_laravel() {
        let request = ProviderRequest::json(&json!({"message": {"data": "abc"}, "token": "body"}))
            .query_string("token=query&extra=a+b&list[]=1&list[]=2&nested[x][y]=z");
        assert_eq!(request.input("message.data"), Some(&json!("abc")));
        assert_eq!(request.input("token"), Some(&json!("body")));
        assert_eq!(request.query("token"), Some(&json!("query")));
        assert_eq!(request.input("extra"), Some(&json!("a b")));
        assert_eq!(request.query("list"), Some(&json!({"0": "1", "1": "2"})));
        assert_eq!(request.query("nested.x.y"), Some(&json!("z")));
    }

    #[test]
    fn it_reads_a_form_body_and_the_bearer_token() {
        let request = ProviderRequest::new()
            .body("session_id=cs_1&payment_intent=", "application/x-www-form-urlencoded")
            .header("Authorization", "Bearer tok.en");
        assert_eq!(request.input("session_id"), Some(&json!("cs_1")));
        assert_eq!(request.input("payment_intent"), Some(&json!("")));
        assert_eq!(request.bearer_token(), Some("tok.en"));
        assert_eq!(request.header_value("AUTHORIZATION"), Some("Bearer tok.en"));
        assert!(format!("{request:?}").contains("authorization"));
        assert!(!format!("{request:?}").contains("tok.en"));
    }
}
