//! Strongly typed IPC messages sent from the injected page agent script.

use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn deserialize_decimal_or_zero<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Decimal>::deserialize(deserializer)?.unwrap_or(Decimal::ZERO))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AgentMessage {
    Hello {
        #[serde(default)]
        href: String,
        #[serde(default)]
        title: String,
    },
    Route {
        #[serde(default)]
        href: String,
        #[serde(default)]
        title: String,
    },
    Status(Box<AgentStatusPayload>),
    Event(AgentEventPayload),
    ApiAck {
        id: u64,
    },
    ApiResult {
        id: Value,
        #[serde(default)]
        ok: bool,
        #[serde(default)]
        data: Option<Value>,
        #[serde(rename = "errorKind", default)]
        error_kind: Option<String>,
        #[serde(default)]
        message: Option<String>,
    },
    Pong,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatusPayload {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub route: Option<AgentRoutePayload>,
    #[serde(default)]
    pub identity: Option<AgentIdentityPayload>,
    #[serde(default)]
    pub video: Option<AgentVideoPayload>,
    #[serde(default)]
    pub percent: Option<Decimal>,
    #[serde(default)]
    pub idle_check: bool,
    #[serde(default)]
    pub manual_paused: bool,
    #[serde(rename = "recordCalls5s", default)]
    pub record_calls_5s: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRoutePayload {
    #[serde(default)]
    pub route_key: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentIdentityPayload {
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub department: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentVideoPayload {
    #[serde(default)]
    pub exists: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub ended: bool,
    #[serde(default, deserialize_with = "deserialize_decimal_or_zero")]
    pub current_time: Decimal,
    #[serde(default, deserialize_with = "deserialize_decimal_or_zero")]
    pub duration: Decimal,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentEventPayload {
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub route_key: String,
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub percent: Option<Decimal>,
}

pub fn parse_agent_message(raw: &str) -> Result<AgentMessage, serde_json::Error> {
    serde_json::from_str(raw)
}

#[cfg(test)]
mod tests;
