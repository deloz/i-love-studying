use super::*;

#[test]
fn parses_hello_status_event_and_api_ack() {
    let Ok(AgentMessage::Hello { href, title }) = parse_agent_message(
        r#"{"kind":"hello","href":"https://qy.51vj.cn/app/home/school","title":"学院","source":"ils"}"#,
    ) else {
        panic!("expected hello");
    };
    assert_eq!(href, "https://qy.51vj.cn/app/home/school");
    assert_eq!(title, "学院");

    let Ok(AgentMessage::ApiAck { id }) = parse_agent_message(r#"{"kind":"apiAck","id":42}"#)
    else {
        panic!("expected apiAck");
    };
    assert_eq!(id, 42);

    let Ok(AgentMessage::Status(status)) = parse_agent_message(
        r#"{"kind":"status","href":"https://qy.51vj.cn","route":{"routeKey":"1:2:3:4"},"video":{"exists":true,"currentTime":12.5,"duration":60.0,"paused":false,"ended":false},"recordCalls5s":3}"#,
    ) else {
        panic!("expected status");
    };
    assert_eq!(status.record_calls_5s, 3);
    assert_eq!(
        status.route.map(|r| r.route_key).as_deref(),
        Some("1:2:3:4")
    );
    assert_eq!(
        status.video.map(|v| v.current_time),
        Some(Decimal::new(125, 1))
    );

    let Ok(AgentMessage::Status(null_video)) = parse_agent_message(
        r#"{"kind":"status","href":"https://qy.51vj.cn","video":{"exists":false,"currentTime":null,"duration":null}}"#,
    ) else {
        panic!("expected null video status");
    };
    assert_eq!(
        null_video.video.as_ref().map(|v| v.current_time),
        Some(Decimal::ZERO)
    );
    assert_eq!(
        null_video.video.as_ref().map(|v| v.duration),
        Some(Decimal::ZERO)
    );

    let Ok(AgentMessage::Unknown) = parse_agent_message(r#"{"kind":"future_event"}"#) else {
        panic!("expected unknown fallback");
    };
}
