# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 13 den 26 december 2026

feature/phase-13-dsp från master 208aaac efter PR #77. Inga öppna PR:er vid baskontrollen. Nästa steg är PR och merge till master.

Tidig konstantvikning i compact för Float32 samt färre röstplatser i båda precisionslägena. Extra compact-original vid ändrad källa. tools/measure-compact.ps1 och docs/export-optimization.md beskriver mätningen. F6 är fortsatt specialized. Oberoende granskning utan blockerande fynd.

Verifierat med cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (461 godkända). tests/pack-song.ps1 passerade med PowerShell 7. Två mätserier med AGM och Crinkler. Fast modulation gick från 2206 till 2139 byte och dynamisk modulation stannade på 2173 byte via compact-original. Bitidentiska stereoramar för båda testlåtarna mot respektive referens före packning. Ingen manuell lyssning. Vid osäker avrundning behålls sen ersättning av konstanter.

Ospårade demos/audio/Shared-Motion.mp3 och Tidvatten.mp3 samt song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Ingen ny release. Ett öppet verifieringssteg är fas 8.8, mätning med och utan AGM.
