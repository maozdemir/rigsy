use super::*;
use crate::engine::output::{Direction, Restored, ROLE_COUNT};
use std::fs;

impl<L: Launcher> Worker<L> {
    /// Remembers the microphone currently in use.
    pub(super) fn take_microphone(&mut self) {
        if self.status.output_warning == Some(MIC_WARNING) {
            self.status.output_warning = None;
        }
        if std::mem::replace(&mut self.mic_taken, true) {
            return;
        }
        if let (Some(path), Ok(audio)) =
            (self.launcher.audio_journal(), self.launcher.default_audio())
        {
            // On failure the microphones saved at the start still apply.
            let _ = output::refresh_inputs(&path, audio);
        }
    }

    /// The engine keeps its own microphone as the default after clean-up is turned off.
    pub(super) fn release_microphone(&mut self) {
        let Some(path) = self.launcher.audio_journal() else {
            return;
        };
        let restored = self
            .launcher
            .default_audio()
            .is_ok_and(|audio| output::restore_inputs(&path, audio));
        self.status.output_warning = (!restored).then_some(MIC_WARNING);
        self.mic_taken = !restored;
        // Assign the microphone again if clean-up is turned back on.
        self.settings
            .remove(&Request::Input(String::new()).action());
    }

    pub(super) fn stop(&mut self) -> bool {
        if let Some(mut transport) = self.transport.take() {
            let shutting_down = check_shutdown(&self.shutdown).is_err();
            let timeout = if shutting_down {
                Duration::from_millis(500)
            } else {
                STOP_TIMEOUT
            };
            let mut check = || {
                if shutting_down {
                    Ok(())
                } else {
                    check_shutdown(&self.shutdown)
                }
            };
            let _ = transport.call(
                Request::Stop,
                Wait {
                    timeout,
                    check: &mut check,
                },
            );
        }
        if let Some(mut child) = self.child.take() {
            child.finish(&self.shutdown);
        }
        let waiting_for_engine = self.recover_defaults().is_none();
        self.settings.clear();
        self.mic_taken = false;
        self.status.rejected_settings.clear();
        self.status.mic_waiting = false;
        self.healthy_since = None;
        self.stop_at = None;
        self.ownership_at = None;
        self.publish();
        waiting_for_engine
    }

    // Keep the journal while an engine might still own the Windows defaults.
    // A successful role can be refreshed at the next start. None means wait for ownership.
    pub(super) fn recover_defaults(&mut self) -> Option<Restored> {
        self.restore_at = None;
        let journal = self.launcher.audio_journal();
        if self.migrate_journal {
            if let Some(path) = &journal {
                // While Halyard runs its engine, it still needs the file itself.
                if self.legacy_journal(path).is_some()
                    && !matches!(self.launcher.in_use(), Ok(false))
                {
                    self.restore_at = Some((self.clock)() + OWNERSHIP_POLL);
                    return None;
                }
                if self.move_legacy_journal(path).is_err() {
                    self.restore_at = Some((self.clock)() + OWNERSHIP_POLL);
                    self.status.output_warning =
                        Some("Can't move the saved Windows sound defaults.");
                    self.publish();
                    return None;
                }
                self.status.output_warning = None;
            }
            self.migrate_journal = false;
        }
        let recovered = match journal {
            Some(path) if !matches!(path.try_exists(), Ok(false)) => {
                self.restore_at = Some((self.clock)() + OWNERSHIP_POLL);
                if matches!(self.launcher.in_use(), Ok(false)) {
                    let (restored, warning) = match self.launcher.default_audio() {
                        Ok(audio) => {
                            let restored = output::restore(&path, audio);
                            let [render, capture] = Direction::ALL.map(|direction| {
                                restored[direction as usize].contains(&false)
                                    && !output::no_virtual_defaults(audio, direction)
                            });
                            let warning = match (render, capture) {
                                (true, true) => Some(AUDIO_WARNING),
                                (true, false) => Some(OUTPUT_WARNING),
                                (false, true) => Some(MIC_WARNING),
                                (false, false) => None,
                            };
                            (restored, warning)
                        }
                        Err(_) => (
                            [[false; ROLE_COUNT]; Direction::ALL.len()],
                            Some(AUDIO_WARNING),
                        ),
                    };
                    let removed = restored.iter().flatten().all(|&ok| ok)
                        && match fs::remove_file(path) {
                            Ok(()) => true,
                            Err(e) => e.kind() == io::ErrorKind::NotFound,
                        };
                    if removed {
                        self.restore_at = None;
                    }
                    self.status.output_warning = warning;
                    Some(restored)
                } else {
                    None
                }
            }
            _ => {
                self.status.output_warning = None;
                Some([[true; ROLE_COUNT]; Direction::ALL.len()])
            }
        };
        self.publish();
        recovered
    }

    /// The file an earlier Halyard left behind, unless there is a newer one.
    fn legacy_journal(&self, path: &std::path::Path) -> Option<PathBuf> {
        self.launcher
            .legacy_audio_journal()
            .filter(|old| !path.exists() && old.exists())
    }

    fn move_legacy_journal(&self, path: &std::path::Path) -> io::Result<()> {
        let Some(old) = self.launcher.legacy_audio_journal() else {
            return Ok(());
        };
        if !path.try_exists()? && old.try_exists()? {
            fs::create_dir_all(path.parent().expect("journal has a parent directory"))?;
            if let Err(e) = fs::rename(&old, path) {
                // A second worker may have moved the same journal first.
                if old.try_exists()? {
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}
