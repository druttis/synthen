nparam ratio "Ratio" [0, 16] = 1;
param level "Level" [float 0, 1] = 1;
param wave "Wave" ["Sine", "Saw", "Square", "Triangle", "Pulse", "Noise", "S&H"];
in phasemod "Phase Mod";
param semitones "Semitones" [-48, 48];
param cents "Cents" [-100, 100];
nparam offset "Offset" [0, 1];
in ratiomod "Ratio Mod";
param mode "Mode" ["Note", "Hz", "Sync"];
param hz "Frequency" [float 0.015625, 16384] [log] [display 1, 3, " Hz"] = 4;
nparam width "Pulse Width" [0, 1] = 0.5;
in pwm "PWM";
nparam start "Start Phase" [0, 1];
out value;
nin note;
gtin gate, trigger;
int phase;
int previous;
float freq;
float held;

if gate && trigger {
    phase = phaseadd(0, offset * random());
    if start != 0 { phase = phaseadd(phase, start); }
}
if mode == 0 {
    freq = 440 * (ratio * 16) * exp2((note - 58 + semitones + cents / 100.0) / 12.0 + min(32, max(-32, ratiomod)));
} else {
    if mode == 1 { freq = hz; }
    else { freq = BPM / 60.0 * exp2((semitones + cents / 100.0) / 12.0); }
    freq = freq * exp2(min(32, max(-32, ratiomod)));
}
if wave == 6 { previous = phase; }
phase = phaseadd(phase, freq * DT);
if wave == 0 { value = phasesin(phaseadd(phase, phasemod)) * level; }
if wave == 1 { value = phasesaw(phaseadd(phase, phasemod)) * level; }
if wave == 2 { value = phasesquare(phaseadd(phase, phasemod)) * level; }
if wave == 3 { value = phasetri(phaseadd(phase, phasemod)) * level; }
if wave == 4 {
    if phasefloat(phaseadd(phase, phasemod)) < min(1.0, max(0.0, width + pwm)) { value = level; }
    else { value = -level; }
}
if wave == 5 { value = random() * level; }
if wave == 6 {
    if (gate && trigger) || phasefloat(phase) < phasefloat(previous) || freq * DT >= 1.0 {
        held = random();
    }
    value = held * level;
}
