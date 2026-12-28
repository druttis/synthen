use cpal::{
    SampleFormat,
    traits::{DeviceTrait, HostTrait},
};
use std::fmt;

const OFFLINE: [u32; 5] = [22050, 32000, 44100, 48000, 96000];

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputRates {
    pub name: String,
    pub default_rate: Option<u32>,
    pub ranges: Vec<(u32, u32)>,
}

impl OutputRates {
    pub fn offline(&self) -> bool {
        self.name.is_empty() && self.ranges.is_empty()
    }
    pub fn supports(&self, rate: u32) -> bool {
        self.ranges
            .iter()
            .any(|&(lo, hi)| (lo..=hi).contains(&rate))
    }
    pub fn preferred(&self) -> u32 {
        if self.supports(48000) {
            48000
        } else {
            self.default_rate
                .or_else(|| self.ranges.first().map(|r| r.0))
                .unwrap_or(48000)
        }
    }
    pub fn choices(&self) -> Vec<u32> {
        if self.offline() {
            return OFFLINE.to_vec();
        }
        let mut rates: Vec<_> = self.ranges.iter().flat_map(|&(lo, hi)| [lo, hi]).collect();
        rates.extend(
            [
                8000, 11025, 16000, 22050, 24000, 32000, 44100, 48000, 88200, 96000, 176400,
                192000, 352800, 384000,
            ]
            .into_iter()
            .filter(|&r| self.supports(r)),
        );
        rates.extend(self.default_rate);
        rates.sort_unstable();
        rates.dedup();
        rates
    }
}

impl fmt::Display for OutputRates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ranges.is_empty() {
            return f.write_str("No supported output rates");
        }
        write!(f, "{} / supported shared stream rates (Hz): ", self.name)?;
        for (i, &(lo, hi)) in self.ranges.iter().enumerate() {
            if i != 0 {
                f.write_str(", ")?;
            }
            write!(f, "{lo}")?;
            if hi != lo {
                write!(f, "–{hi}")?;
            }
        }
        Ok(())
    }
}

pub(crate) fn output_rates() -> OutputRates {
    let Some(device) = cpal::default_host().default_output_device() else {
        return OutputRates::default();
    };
    let usable = |fmt| {
        matches!(
            fmt,
            SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16 | SampleFormat::I32
        )
    };
    let default_rate = device
        .default_output_config()
        .ok()
        .filter(|c| usable(c.sample_format()))
        .map(|c| c.sample_rate().0);
    let mut ranges: Vec<_> = device
        .supported_output_configs()
        .into_iter()
        .flatten()
        .filter(|c| c.channels() > 0 && usable(c.sample_format()))
        .map(|c| (c.min_sample_rate().0, c.max_sample_rate().0))
        .filter(|&(lo, hi)| lo > 0 && lo <= hi)
        .collect();
    if let Some(rate) = default_rate
        && !ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&rate))
    {
        ranges.push((rate, rate));
    }
    ranges.sort_unstable();
    ranges.dedup();
    OutputRates {
        name: device
            .name()
            .ok()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Default output".into()),
        default_rate,
        ranges,
    }
}

// SPEC.md §39.1 – Inställningar per låt
#[test]
fn shared_output_rates_exclude_unsupported_values_and_keep_unusual_defaults() {
    let mut d = OutputRates::default();
    assert_eq!(d.preferred(), 48000);
    assert_eq!(d.choices(), OFFLINE);
    d.name = "Device without formats".into();
    assert!(d.choices().is_empty());
    d.default_rate = Some(44100);
    d.ranges = vec![(32000, 44100), (88200, 88200)];
    assert_eq!(d.choices(), [32000, 44100, 88200]);
    assert_eq!(d.preferred(), 44100);
    assert!(!d.supports(48000));
    d.ranges.push((48000, 48000));
    assert_eq!(d.preferred(), 48000);
    assert!(d.to_string().contains("32000–44100"));
}

// SPEC.md §39.3 – Matchande ljudström utan omsampling
#[test]
#[ignore = "requires a default audio device"]
fn default_output_opens_at_exact_reported_rate() {
    let rates = output_rates();
    let rate = rates.default_rate.unwrap();
    let bus = crate::preview::Bus::new();
    bus.set_song_rate(rate);
    let (_stream, actual) = crate::preview::audio(bus.clone(), rate).unwrap();
    assert_eq!(actual, rate);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert!(!bus.failed.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!bus.scope.is_empty());
}
