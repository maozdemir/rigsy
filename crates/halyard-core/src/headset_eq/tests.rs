use super::*;

#[test]
fn waits_for_a_full_second_of_quiet_and_skips_unchanged_values() {
    let mut state = Pending::default();
    let start = Instant::now();
    let first = Some([1.0; 10]);
    let final_value = Some([2.0; 10]);
    state.set(first, start);
    state.set(final_value, start + Duration::from_millis(900));
    assert!(state.begin(start + DEBOUNCE).is_none());
    let ready = start + Duration::from_millis(1900);
    state.set(final_value, ready);
    let work = state.begin(ready).unwrap();
    assert_eq!(Some(work.gains), final_value);
    state.complete(work, Ok(()));
    state.set(None, ready);
    assert!(state.begin(ready + DEBOUNCE).is_none());
    state.set(final_value, ready);
    assert!(state.begin(ready + DEBOUNCE).is_none());
    assert_eq!(state.status(), Status::Saved);
}

#[test]
fn failure_preserves_previous_value_and_only_retries_on_request_or_change() {
    let mut state = Pending::default();
    let now = Instant::now();
    state.set(Some([1.0; 10]), now);
    let work = state.begin(now + DEBOUNCE).unwrap();
    state.complete(work, Ok(()));
    state.set(Some([2.0; 10]), now);
    let work = state.begin(now + DEBOUNCE).unwrap();
    state.complete(work, Err("busy".into()));
    assert_eq!(state.last_saved, Some([1.0; 10]));
    assert_eq!(state.status(), Status::Failed("busy".into()));
    state.set(Some([2.0; 10]), now);
    assert!(state.begin(now + 2 * DEBOUNCE).is_none());
    state.retry(now);
    assert!(state.begin(now + DEBOUNCE).is_some());
}
