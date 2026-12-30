use super::*;
use crate::protocol::universal::CheckedAudio;

impl Worker {
    pub(super) fn apply_audio_setting(&mut self, setting: Setting, explicit: bool) {
        if self.audio_reply_unconfirmed {
            self.audio_warning("An earlier audio request went unanswered. Audio changes are disabled.", true);
            return;
        }
        let before = match self.fresh_audio() {
            Ok(Some(block)) => block,
            _ => {
                self.audio_warning("Could not read safe audio settings. No change was sent.", false);
                return;
            }
        };
        let Some(report) = before.change(setting, explicit) else { return };
        let verified = self.io.send(&report).is_ok()
            && self.fresh_audio().is_ok_and(|reply| {
                reply.is_some_and(|after| before.verified(setting, &after))
            });
        if verified {
            self.status.write().unwrap().audio_warning = None;
        } else {
            self.audio_warning("Audio settings did not verify. Changes are disabled for this session.", true);
        }
    }

    fn audio_warning(&self, message: &'static str, lock: bool) {
        let mut status = self.status.write().unwrap();
        status.audio_warning = Some(message);
        status.audio_write_locked |= lock;
    }

    pub(super) fn update_audio(&mut self) -> Result<(), TransportError> {
        self.fresh_audio().map(|_| ())
    }

    fn fresh_audio(&mut self) -> Result<Option<CheckedAudio>, TransportError> {
        // Discard queued replies before asking. This protocol has no request
        // number. The worker keeps at most one audio request in flight.
        let mut clear = false;
        for _ in 0..32 {
            let Some(bytes) = self.io.poll()? else { clear = true; break };
            if !bytes.starts_with(&[0x61, 2]) {
                self.note_audio_input(&bytes);
            }
        }
        if !clear {
            return Ok(None);
        }
        self.io.send(&universal::ask_audio())?;
        let until = Instant::now() + Duration::from_millis(160);
        while Instant::now() < until {
            if let Some(bytes) = self.io.poll()? {
                self.note_audio_input(&bytes);
                if bytes.starts_with(&[0x61, 2]) {
                    return Ok(CheckedAudio::parse(&bytes));
                }
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        // A reply may still arrive late. It cannot be matched to a later write.
        self.audio_reply_unconfirmed = true;
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
