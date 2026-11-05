use super::*;
use std::sync::{Arc, Mutex};

fn coordination() -> Coordination {
    Arc::new(Mutex::new(Generations::default()))
}

#[test]
fn operation_permits_are_single_use_bounded_and_expire_closed() {
    let state = coordination();
    let mut ids = Vec::new();
    for _ in 0..MAX_UNCLAIMED_OPERATIONS {
        ids.push(state.lock().unwrap().begin_operation().unwrap());
    }
    assert!(state.lock().unwrap().begin_operation().is_err());
    state.lock().unwrap().release_operation(&ids[0]);
    assert!(Reservation::claim(&state, "chat", None, &ids[0]).is_err());
    let expired = state.lock().unwrap().begin_operation().unwrap();
    state
        .lock()
        .unwrap()
        .unclaimed
        .insert(expired.clone(), std::time::Instant::now());
    assert!(Reservation::claim(&state, "chat", None, &expired).is_err());
    let reservation = Reservation::claim(&state, "chat", None, &ids[1]).unwrap();
    assert!(Reservation::claim(&state, "other", None, &ids[1]).is_err());
    drop(reservation);
    for id in ids {
        state.lock().unwrap().release_operation(&id);
    }
    let state = state.lock().unwrap();
    assert!(state.unclaimed.is_empty());
    assert!(state.active.is_empty());
}

#[test]
fn scoped_stop_cannot_cancel_a_new_send_in_the_same_conversation() {
    let state = coordination();
    let old = state.lock().unwrap().begin_operation().unwrap();
    state.lock().unwrap().stop_operation("chat", &old);
    assert!(Reservation::claim(&state, "chat", None, &old).is_err());
    let next = state.lock().unwrap().begin_operation().unwrap();
    let reservation = Reservation::claim(&state, "chat", None, &next).unwrap();
    state.lock().unwrap().stop_operation("chat", &old);
    reservation.activate().unwrap();
    assert!(reservation.check_cancelled().is_ok());
    state.lock().unwrap().stop_operation("chat", &next);
    assert!(reservation.check_cancelled().is_err());
    drop(reservation);
    assert!(state.lock().unwrap().active.is_empty());
    assert!(state.lock().unwrap().unclaimed.is_empty());
}

#[test]
fn preparing_send_excludes_send_retry_and_branch_until_guard_is_dropped() {
    let state = coordination();
    let send = Reservation::new(&state, "chat", None).unwrap();
    assert!(Reservation::new(&state, "chat", None).is_err());
    let other = Reservation::new(&state, "other", None).unwrap();
    assert_eq!(state.lock().unwrap().active["chat"].phase, Phase::Preparing);
    drop(send);
    assert!(Reservation::new(&state, "chat", None).is_ok());
    drop(other);
    assert!(state.lock().unwrap().active.is_empty());
}

#[test]
fn stop_during_preparation_prevents_activation_and_never_leaves_a_stale_reservation() {
    let state = coordination();
    let preparing = Reservation::new(&state, "chat", None).unwrap();
    state.lock().unwrap().stop("chat");
    assert!(preparing.check_cancelled().is_err());
    assert!(preparing.activate().is_err());
    drop(preparing);
    let next = Reservation::new(&state, "chat", None).unwrap();
    next.activate().unwrap();
    state.lock().unwrap().stop("chat");
    assert!(*next.cancel.borrow());
}

#[tokio::test]
async fn conversation_deletion_cancels_and_waits_for_reserved_preparation() {
    let state = coordination();
    let preparing = Reservation::new(&state, "chat", None).unwrap();
    let (deleting, waiting) = Deletion::begin(&state, &["chat".into()], None).unwrap();
    assert!(*preparing.cancel.borrow());
    assert!(Reservation::new(&state, "chat", None).is_err());
    let mut done = waiting[0].clone();
    assert!(!*done.borrow());
    drop(preparing);
    done.changed().await.unwrap();
    assert!(*done.borrow());
    assert!(Reservation::new(&state, "chat", None).is_err());
    drop(deleting);
    assert!(Reservation::new(&state, "chat", None).is_ok());
}

#[tokio::test]
async fn assistant_deletion_covers_existing_sends_and_unpersisted_starts() {
    let state = coordination();
    let existing = Reservation::new(&state, "saved", Some("assistant")).unwrap();
    let pending = Reservation::new(&state, "pending-start", Some("assistant")).unwrap();
    let unrelated = Reservation::new(&state, "independent", Some("other")).unwrap();
    let (deleting, waiting) = Deletion::begin(&state, &[], Some("assistant")).unwrap();
    assert_eq!(waiting.len(), 2);
    assert!(existing.check_cancelled().is_err());
    assert!(pending.check_cancelled().is_err());
    assert!(unrelated.check_cancelled().is_ok());
    assert!(Reservation::new(&state, "another-start", Some("assistant")).is_err());
    drop(existing);
    drop(pending);
    wait_for_preparation_and_generation(waiting).await;
    drop(deleting);
    assert!(Reservation::new(&state, "another-start", Some("assistant")).is_ok());
}

#[test]
fn concurrent_preparation_does_not_hold_coordination_mutex_and_unwinds_cleanly() {
    let state = coordination();
    let worker_state = state.clone();
    let (ready, ready_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _preparing = Reservation::new(&worker_state, "slow", None).unwrap();
        ready.send(()).unwrap();
        release_rx.recv().unwrap();
        panic!("simulated preparation panic");
    });
    ready_rx.recv().unwrap();
    // Deterministic barrier, not a timing assertion: preparation is still blocked
    // while Stop, deletion and an independent conversation acquire the mutex.
    state.lock().unwrap().stop("slow");
    let (_deletion, waiting) = Deletion::begin(&state, &["slow".into()], None).unwrap();
    let _other = Reservation::new(&state, "fast", None).unwrap();
    assert!(!*waiting[0].borrow());
    release.send(()).unwrap();
    assert!(worker.join().is_err());
    assert!(*waiting[0].borrow());
    assert!(!state.lock().unwrap().active.contains_key("slow"));
}

#[test]
fn overlapping_deletion_markers_are_released_independently_even_on_failure() {
    let state = coordination();
    let (first, _) = Deletion::begin(&state, &["chat".into()], Some("assistant")).unwrap();
    let (second, _) = Deletion::begin(&state, &["chat".into()], Some("assistant")).unwrap();
    drop(first);
    assert!(Reservation::new(&state, "chat", None).is_err());
    assert!(Reservation::new(&state, "new", Some("assistant")).is_err());
    drop(second);
    assert!(Reservation::new(&state, "chat", Some("assistant")).is_ok());
}
