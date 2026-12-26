# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 10.7 den 26 december 2026

feature/feedback-inputs från master 8178f7a efter PR #73. Klar för PR till master. Senaste publicerade version är v0.1.0-early-access.2 och saknar de nya noderna.

Last Voice, Last Track och Last FX i Library, F4, projektfiler, VM, preview, stack och x87. Resonant String och Wood Body samt demos/songs/Soundboard.json och jämförelse i demos/audio/Soundboard.mp3. Oberoende granskning och efterkontroll av F12 vid patchbyte klara.

På slutlig kod godkändes cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (419 tester inklusive Win32). Soundboard gav identiska samplevärden i Rust och Win32 under fem sekunder. AGM och Crinkler gav 1911 byte utan returkabel, 2015 med Last Voice och 2068 med båda returer. Äldre song.json har samma ASM-hash som target/stereo-final.asm och packades till 2210 byte. MP3 från tre Win32-renderingar med +15 dB, avkodad i FFmpeg. Ingen manuell lyssning eller visuell kontroll.

Befintliga ospårade song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Nästa steg är fas 10.8 med samlad verifiering av ljud, kompatibilitet och packad storlek. Provspela även vid hög polyfoni eftersom en gemensam retur kan förstärkas av flera röster.
