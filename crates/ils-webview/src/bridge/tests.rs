use std::time::{Duration, Instant};

use super::*;

#[test]
fn holds_requests_until_agent_ready_and_stops_retrying_after_ack() {
    let mut queue = ApiDispatchQueue::new();
    let t0 = Instant::now();
    queue.enqueue(7, "https://qy.51vj.cn/api".to_string());
    assert_eq!(queue.collect_dispatch_scripts(t0), Vec::<String>::new());

    queue.set_agent_ready(true);
    let scripts = queue.collect_dispatch_scripts(t0);
    assert_eq!(scripts.len(), 1);
    assert!(scripts.first().is_some_and(|s| s.contains("api(7,")));

    // Immediately after dispatch, no retry is emitted.
    assert_eq!(
        queue.collect_dispatch_scripts(t0 + Duration::from_millis(200)),
        Vec::<String>::new()
    );

    // After timeout without ack, retries once.
    assert_eq!(
        queue
            .collect_dispatch_scripts(t0 + Duration::from_millis(1001))
            .len(),
        1
    );

    // Once acked, never re-dispatched.
    queue.mark_acked(7);
    assert_eq!(
        queue.collect_dispatch_scripts(t0 + Duration::from_secs(5)),
        Vec::<String>::new()
    );
    assert!(queue.next_retry_deadline().is_none());

    queue.mark_completed(7);
}
