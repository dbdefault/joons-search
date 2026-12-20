pub use serde_json::Value as Json;
pub use urlencoding::encode as url_encode;

pub fn obj<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Object(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

pub fn parse(input: &str) -> serde_json::Result<Json> {
    serde_json::from_str(input)
}
