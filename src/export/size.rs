//! Optional second pass over one exported player. Never change the reference.
use super::SongAsm;
use std::collections::BTreeSet;

const SMALL: &str = "; synthen-host: small\n";

/// Produce a deterministic shortlist. The packer measures every candidate
/// it uses and refuses even a single differing PCM byte.
pub fn size_variants(source: &str) -> Result<Vec<(String, String)>, String> {
    let source = source.replace("\r\n", "\n");
    if !source
        .lines()
        .any(|l| l.starts_with("%define SONG_SAMPLES "))
        || !source.contains("_synthen_render:")
    {
        return Err("Expected exported Synthen NASM".into());
    }
    let base = SongAsm {
        source,
        voices: 0,
        stolen: false,
        dsp: 0..0,
        facts: Default::default(),
    };
    let mut variants = vec![];
    let mut seen = BTreeSet::from([base.source.clone()]);
    let mut add = |name: &str, song: &SongAsm, small: bool| {
        let text = if small && !song.source.starts_with(SMALL) {
            format!("{SMALL}{}", song.source)
        } else {
            song.source.clone()
        };
        if seen.insert(text.clone()) {
            variants.push((name.to_owned(), text));
        }
    };
    // Put the independently useful paths first, before their combinations.
    add("host", &base, true);
    let player = base.specialized_player();
    let direct = base.direct();
    if let Some(song) = &player {
        add("player-host", song, true);
    }
    if let Some(song) = &direct {
        add("direct-registers-host", song, true);
    }
    let direct_player = direct.as_ref().and_then(SongAsm::specialized_player);
    let families = [
        ("direct", direct.as_ref()),
        ("player", player.as_ref()),
        ("direct-player", direct_player.as_ref()),
        ("dispatch", Some(&base)),
    ];
    for (name, song) in families {
        if let Some(song) = song {
            for (key, trial) in song.layouts() {
                if key == "literal-value" || key == "tables" {
                    add(&format!("{name}-{key}-host"), &trial, true);
                }
            }
        }
    }
    if let Some(song) = &direct_player {
        add("direct-player-host", song, true);
    }
    if let Some(song) = base.direct_plain() {
        add("plain-host", &song, true);
        add("plain", &song, false);
    }
    for (name, song) in families {
        let Some(song) = song else { continue };
        add(name, song, false);
        for (key, trial) in [("stack", song.stack()), ("math", song.math())] {
            if let Some(trial) = trial {
                add(&format!("{name}-{key}-host"), &trial, true);
            }
        }
        for (key, trial) in song.layouts() {
            add(&format!("{name}-{key}-host"), &trial, true);
        }
    }
    for (name, trial) in base.pattern_trials() {
        add(name, &trial, true);
    }
    Ok(variants)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §20.11 – Jämförelse, verifiering och urval
    #[test]
    fn reject_non_exports() {
        assert!(size_variants("section .text\n").is_err());
    }
}
