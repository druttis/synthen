/// One tracker cell. The default is an empty row.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(try_from = "StoredCell")]
pub struct Cell {
    code: u8,
    velocity: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    value: bool,
}

#[derive(serde::Deserialize)]
struct StoredCell {
    code: u8,
    velocity: u8,
    #[serde(default)]
    value: bool,
}

impl TryFrom<StoredCell> for Cell {
    type Error = &'static str;

    fn try_from(cell: StoredCell) -> Result<Self, Self::Error> {
        if cell.value {
            return match (cell.code, cell.velocity) {
                (1..=129, 0) => Ok(Self {
                    code: cell.code,
                    velocity: 0,
                    value: true,
                }),
                _ => Err("invalid stored value"),
            };
        }
        match (cell.code, cell.velocity) {
            (0, 0) => Ok(Self::default()),
            (Self::OFF_CODE, 0) => Ok(Self::OFF),
            (1..=120, 0..=127) => Ok(Self {
                code: cell.code,
                velocity: cell.velocity,
                value: false,
            }),
            _ => Err("invalid stored note or velocity"),
        }
    }
}

impl Cell {
    pub const OFF_CODE: u8 = 255;
    pub const OFF: Self = Self {
        code: Self::OFF_CODE,
        velocity: 0,
        value: false,
    };

    pub fn value(value: u8) -> Option<Self> {
        (value <= 128).then(|| Self {
            code: value + 1,
            velocity: 0,
            value: true,
        })
    }

    /// Empty and reset cells can be pasted into either kind of track.
    pub fn matches_track(self, value: bool) -> bool {
        self.value == value || matches!(self.code, 0 | Self::OFF_CODE)
    }

    pub fn note(code: u8, velocity: u8) -> Option<Self> {
        if !(1..=120).contains(&code) || velocity > 128 {
            return None;
        }
        Some(Self {
            code,
            velocity: if velocity == 128 { 0 } else { velocity },
            value: false,
        })
    }

    pub fn code(self) -> u8 {
        self.code
    }

    pub fn velocity(self) -> u8 {
        self.velocity
    }

    pub fn runtime_velocity(self) -> u8 {
        match self {
            Self {
                code: 1..=120,
                velocity: 0,
                value: false,
            } => 128,
            _ => self.velocity,
        }
    }

    /// Returns true for accepted digits, including an unchanged value.
    pub fn edit_nibble(&mut self, high: bool, digit: u8) -> bool {
        if self.value || digit > 0xf {
            return false;
        }
        let value = if high {
            (digit << 4) | (self.velocity & 0x0f)
        } else {
            (self.velocity & 0xf0) | digit
        };
        let Some(updated) = Self::note(self.code, value) else {
            return false;
        };
        *self = updated;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §108 – Cellformat med OFF 255
    #[test]
    fn stored_off_is_distinct_from_empty_and_reserved_codes() {
        let decode = |code: u8, velocity: u8| {
            serde_json::from_value::<Cell>(serde_json::json!({"code":code,"velocity":velocity}))
        };
        assert_eq!(decode(0, 0).unwrap(), Cell::default());
        assert_eq!(decode(255, 0).unwrap(), Cell::OFF);
        assert!(decode(255, 1).is_err());
        for code in 121..=254 {
            assert!(decode(code, 0).is_err());
            assert!(Cell::note(code, 128).is_none());
        }
    }

    // SPEC.md §2 – Noter och velocity
    #[test]
    fn only_notes_decode_zero_as_full_velocity() {
        for (cell, code) in [(Cell::default(), 0), (Cell::OFF, 255)] {
            assert_eq!(cell.code(), code);
            assert_eq!(cell.velocity(), 0);
            assert_eq!(cell.runtime_velocity(), 0);
        }
        for code in 1..=120 {
            for input in 0..=128 {
                let cell = Cell::note(code, input).unwrap();
                assert_eq!(cell.code(), code);
                assert_eq!(cell.velocity(), input % 128);
                assert_eq!(
                    cell.runtime_velocity(),
                    if input == 0 { 128 } else { input }
                );
            }
        }
    }

    // SPEC.md §2 – Velocity i patterneditorn
    #[test]
    fn edits_one_hex_digit_at_a_time() {
        let mut cell = Cell::note(1, 0x2f).unwrap();
        assert!(cell.edit_nibble(true, 4));
        assert_eq!(cell.velocity(), 0x4f);
        assert!(cell.edit_nibble(false, 0xa));
        assert_eq!(cell.velocity(), 0x4a);
    }

    // SPEC.md §8 – Verifiering av gränssnittet
    #[test]
    fn validates_both_digits_before_normalizing() {
        let mut cell = Cell::note(1, 0x7f).unwrap();
        assert!(!cell.edit_nibble(true, 8));
        assert_eq!(cell.velocity(), 0x7f);
        assert!(cell.edit_nibble(false, 0));
        assert!(cell.edit_nibble(true, 8));
        assert_eq!(cell.velocity(), 0);
        assert_eq!(cell.runtime_velocity(), 128);
    }
}
