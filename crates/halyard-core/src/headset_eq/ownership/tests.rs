use super::*;
use std::{
    collections::hash_map::RandomState, hash::BuildHasher, sync::mpsc, thread, time::Instant,
};

#[test]
fn named_mutex_excludes_another_thread_and_recovers_abandonment() {
    let random = RandomState::new().hash_one((std::process::id(), Instant::now()));
    let name = format!(r"Local\Halyard.HeadsetEq.Test.{random:016x}");
    let mutex = WindowsHubLock::named(&name).unwrap();
    let owner_name = name.clone();
    let (acquired, wait_for_owner) = mpsc::channel();
    let (exit, wait_for_exit) = mpsc::channel();
    let owner = thread::spawn(move || {
        let mutex = WindowsHubLock::named(&owner_name).unwrap();
        let lease = mutex.try_acquire().unwrap().unwrap();
        acquired.send(()).unwrap();
        wait_for_exit.recv().unwrap();
        std::mem::forget(lease);
    });
    wait_for_owner.recv().unwrap();
    assert!(mutex.try_acquire().unwrap().is_none());
    exit.send(()).unwrap();
    owner.join().unwrap();
    drop(mutex.try_acquire().unwrap().unwrap());
    let reopened = thread::spawn(move || {
        WindowsHubLock::named(&name)
            .unwrap()
            .try_acquire()
            .unwrap()
            .is_some()
    });
    assert!(reopened.join().unwrap());
}
