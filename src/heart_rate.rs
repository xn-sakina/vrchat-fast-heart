use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};

pub const HEART_RATE_STALE_AFTER: Duration = Duration::from_secs(3);
pub const HEART_RATE_STOP_AFTER: Duration = Duration::from_secs(10);
const BPM_HISTORY_LENGTH: usize = 16;

#[derive(Debug, Clone)]
pub struct HeartRateSnapshot {
    pub bpm: u16,
    pub received_at: Instant,
    history: [u16; BPM_HISTORY_LENGTH],
}

impl HeartRateSnapshot {
    pub fn new(bpm: u16) -> Self {
        Self::with_previous(bpm, None)
    }

    pub(crate) fn with_previous(bpm: u16, previous: Option<&Self>) -> Self {
        let mut history = [0; BPM_HISTORY_LENGTH];
        if bpm != 0 {
            if let Some(previous) = previous.filter(|sample| sample.is_fresh()) {
                history[..BPM_HISTORY_LENGTH - 1].copy_from_slice(&previous.history[1..]);
            }
            history[BPM_HISTORY_LENGTH - 1] = bpm;
        }
        Self {
            bpm,
            received_at: Instant::now(),
            history,
        }
    }

    pub(crate) fn bpm_history(&self) -> &[u16] {
        let start = self
            .history
            .iter()
            .position(|&bpm| bpm != 0)
            .unwrap_or(BPM_HISTORY_LENGTH);
        &self.history[start..]
    }

    pub fn is_fresh(&self) -> bool {
        self.received_at.elapsed() <= HEART_RATE_STALE_AFTER
    }
}

pub fn parse_heart_rate_measurement(bytes: &[u8]) -> Result<u16> {
    if bytes.is_empty() {
        bail!("Heart Rate Measurement notification is empty");
    }

    let flags = bytes[0];
    let mut offset = 1usize;

    let bpm = if flags & 0b0000_0001 == 0 {
        let value = *bytes
            .get(offset)
            .ok_or_else(|| anyhow!("Heart Rate Measurement missing u8 heart rate value"))?;
        offset += 1;
        u16::from(value)
    } else {
        let lo = *bytes
            .get(offset)
            .ok_or_else(|| anyhow!("Heart Rate Measurement missing u16 heart rate low byte"))?;
        let hi = *bytes
            .get(offset + 1)
            .ok_or_else(|| anyhow!("Heart Rate Measurement missing u16 heart rate high byte"))?;
        offset += 2;
        u16::from_le_bytes([lo, hi])
    };

    if flags & 0b0000_1000 != 0 {
        ensure_available(bytes, offset, 2, "energy expended")?;
        offset += 2;
    }

    if flags & 0b0001_0000 != 0 {
        let remaining = bytes.len().saturating_sub(offset);
        if remaining % 2 != 0 {
            bail!("Heart Rate Measurement has truncated RR interval data");
        }
        offset += remaining;
    }

    if offset > bytes.len() {
        bail!("Heart Rate Measurement offset exceeded payload length");
    }

    Ok(bpm)
}

fn ensure_available(bytes: &[u8], offset: usize, len: usize, field: &str) -> Result<()> {
    if bytes.len().saturating_sub(offset) < len {
        bail!("Heart Rate Measurement missing {field} field");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_u8_heart_rate() {
        assert_eq!(parse_heart_rate_measurement(&[0x00, 72]).unwrap(), 72);
    }

    #[test]
    fn parses_u16_heart_rate() {
        assert_eq!(
            parse_heart_rate_measurement(&[0x01, 0x2c, 0x01]).unwrap(),
            300
        );
    }

    #[test]
    fn rejects_truncated_rr_interval() {
        assert!(parse_heart_rate_measurement(&[0x10, 72, 0x01]).is_err());
    }

    #[test]
    fn snapshot_history_is_bounded_and_resets_after_invalid_or_stale_samples() {
        let mut snapshot = HeartRateSnapshot::new(60);
        for bpm in 61..=10_080 {
            snapshot = HeartRateSnapshot::with_previous(bpm, Some(&snapshot));
        }
        assert_eq!(
            snapshot.bpm_history(),
            (10_065..=10_080).collect::<Vec<_>>()
        );

        let zero = HeartRateSnapshot::with_previous(0, Some(&snapshot));
        assert!(zero.bpm_history().is_empty());
        let resumed = HeartRateSnapshot::with_previous(80, Some(&zero));
        assert_eq!(resumed.bpm_history(), &[80]);

        snapshot.received_at -= HEART_RATE_STALE_AFTER;
        let after_gap = HeartRateSnapshot::with_previous(81, Some(&snapshot));
        assert_eq!(after_gap.bpm_history(), &[81]);
    }
}
