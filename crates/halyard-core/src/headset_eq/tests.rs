use super::*;

#[test]
fn shutdown_deadline_is_two_seconds_from_shutdown_start() {
    let shutdown = Arc::new(OnceLock::new());
    let eq = Control::new((0, 0), shutdown.clone(), Default::default(), Default::default());
    let now = Instant::now();
    shutdown.set(now).unwrap();
    assert_eq!(eq.shutdown_deadline(), Some(now + Duration::from_secs(2)));
}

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
    state.complete(work, Ok(()), true);
    state.set(None, ready);
    assert!(state.begin(ready + DEBOUNCE).is_none());
    state.set(final_value, ready);
    assert!(state.begin(ready + DEBOUNCE).is_none());
    assert_eq!(state.status(true), Status::Saved);
}

#[test]
fn failure_preserves_previous_value_and_only_retries_on_request_or_change() {
    let mut state = Pending::default();
    let now = Instant::now();
    state.set(Some([1.0; 10]), now);
    let work = state.begin(now + DEBOUNCE).unwrap();
    state.complete(work, Ok(()), true);
    state.set(Some([2.0; 10]), now);
    let work = state.begin(now + DEBOUNCE).unwrap();
    state.complete(work, Err("busy".into()), false);
    assert_eq!(state.last_saved, Some([1.0; 10]));
    assert_eq!(state.status(true), Status::Failed("busy".into()));
    state.set(Some([2.0; 10]), now);
    assert!(state.begin(now + 2 * DEBOUNCE).is_none());
    state.retry(now);
    assert!(state.begin(now + DEBOUNCE).is_some());
}

#[test]
fn an_unacknowledged_write_invalidates_the_saved_value_even_if_superseded() {
    let control = Control::new(
        (0x03f0, 0x02cc),
        Default::default(),
        Default::default(),
        Default::default(),
    );
    let old = [1.0; 10];
    let replacement = [2.0; 10];
    control.set_link_confirmed(true);
    control.set(Some(old));
    assert!(control.run_due(Instant::now() + DEBOUNCE, |_, _| Ok(())));
    control.set(Some(replacement));
    assert!(control.run_due(Instant::now() + DEBOUNCE, |gains, job| {
        assert_eq!(gains, replacement);
        job.write_started();
        control.set(Some(old));
        Err("acknowledgement timed out".into())
    }));
    assert_eq!(control.snapshot(), (Status::Applying, None));
    assert!(control.run_due(Instant::now() + DEBOUNCE, |gains, _| {
        assert_eq!(gains, old);
        Ok(())
    }));
    assert_eq!(control.snapshot(), (Status::Saved, Some(old)));
}

#[test]
fn waiting_for_another_job_expires_after_thirty_seconds() {
    let mut state = Pending::default();
    let now = Instant::now();
    state.set(Some([1.0; 10]), now);
    let due = now + DEBOUNCE;
    state.wait_for_hub(due);
    state.wait_for_hub(due + Duration::from_secs(29));
    assert_eq!(state.status(true), Status::Applying);
    state.wait_for_hub(due + Duration::from_secs(30));
    assert!(matches!(state.status(true), Status::Failed(why) if why.contains("another Halyard")));
    assert!(!state.due(due + Duration::from_secs(30)));
}
