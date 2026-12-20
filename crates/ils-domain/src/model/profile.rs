use std::sync::Arc;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnerProfile {
    pub user_id: i64,
    pub open_user_id: Arc<str>,
    pub display_name: Arc<str>,
    pub department: Arc<str>,
    pub avatar_url: Option<Arc<str>>,
    pub total_credit: Decimal,
    pub total_duration_sec: Decimal,
    pub today_duration_sec: Decimal,
}
