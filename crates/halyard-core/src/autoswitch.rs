//! Picking a profile from the programs that are running.

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

use crate::profile::Profile;

pub struct Watcher;

impl Watcher {
    /// Lower-case names of running programs, sorted and without repeats. Empty
    /// where the platform will not list processes.
    pub fn running(&self) -> Vec<String> {
        // Listed afresh each time: a kept `System` never notices a process that
        // changes its name, as a launcher script does when it becomes the game.
        let Ok(mut system) = System::new_with_specifics(RefreshKind::nothing()) else {
            return Vec::new();
        };
        let _ = system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let mut names: Vec<String> = system
            .processes()
            .values()
            // Linux lists every thread as a process of its own.
            .filter(|p| p.thread_kind().is_none())
            .map(|p| p.name().to_string_lossy().to_lowercase())
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

/// Linux cuts process names off at this many bytes.
const CUT: usize = 15;

/// The first profile that lists a running program. `.exe` is optional.
pub fn choose<'a>(profiles: &'a [Profile], running: &[String]) -> Option<&'a Profile> {
    let bare = |s: &str| s.trim().to_lowercase().trim_end_matches(".exe").to_string();
    profiles.iter().find(|p| {
        p.apps.iter().any(|app| {
            let app = bare(app);
            let full = format!("{app}.exe");
            !app.is_empty()
                && running.iter().any(|r| bare(r) == app || (r.len() == CUT && full.starts_with(r.as_str())))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_names_loosely_but_whole() {
        let mut p = Profile::new("Game");
        p.apps = vec!["  Raid.EXE".into(), "".into()];
        let ps = [Profile::new("Default"), p];
        let run = |n: &str| vec![n.to_string()];
        assert_eq!(choose(&ps, &run("raid")).unwrap().name, "Game");
        assert_eq!(choose(&ps, &run("raid.exe")).unwrap().name, "Game");
        assert!(choose(&ps, &run("raider")).is_none());
        assert!(choose(&ps, &[]).is_none());
    }

    #[test]
    fn matches_names_linux_cut_short() {
        let mut p = Profile::new("Game");
        p.apps = vec!["LongGameLauncher.exe".into()];
        let ps = [p];
        assert!(choose(&ps, &["longgamelaunche".into()]).is_some());
        assert!(choose(&ps, &["longgame".into()]).is_none());
        assert!(choose(&ps, &["longgameeditor1".into()]).is_none());
    }

    #[test]
    fn sees_running_programs() {
        assert!(!Watcher.running().is_empty());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn follows_a_launcher_into_the_program_it_becomes() {
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 0.5; exec tail -f /dev/null"])
            .spawn()
            .unwrap();
        let watcher = Watcher;
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(watcher.running().iter().any(|n| n == "sh"));
        std::thread::sleep(std::time::Duration::from_millis(900));
        let after = watcher.running();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(after.iter().any(|n| n == "tail"));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn leaves_out_threads() {
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        let t = std::thread::Builder::new()
            .name("halyard-thread".into())
            .spawn(move || wait.recv().is_err())
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let names = Watcher.running();
        drop(stop);
        t.join().unwrap();
        assert!(!names.iter().any(|n| n == "halyard-thread"));
    }
}
