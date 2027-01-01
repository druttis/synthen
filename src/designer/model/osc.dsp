enum Wave { Sine, Saw, Square, Triangle, Pulse, Noise, Hold label "S&H" };
enum Mode { Note, Hz, Sync };

param f32 ratio label "Ratio" default 0.0625 format "{val * 16:.3}" {
    when mode != Mode.Note { visible false }
};
param f32 level label "Level" default 1;
param Wave wave label "Wave";
in phasemod "Phase Mod";
param i8 semitones label "Semitones" range -48, 48 {
    when mode == Mode.Hz { visible false }
};
param i8 cents label "Cents" range -100, 100 {
    when mode == Mode.Hz { visible false }
};
uparam offset label "Offset" format "{val * 100:.1}%";
in ratiomod "Ratio Mod";
param Mode mode label "Mode";
param f32 hz label "Frequency" range 0.015625, 16384 log default 4 format "{val:.3} Hz" {
    when mode != Mode.Hz { visible false }
};
uparam width label "Pulse Width" default 64 format "{val * 100:.1}%" {
    when wave != Wave.Pulse { visible false }
};
in pwm "PWM";
uparam start label "Start Phase" format "{val * 100:.1}%";
out value;
nin note;
gtin gate, trigger;
float phase;
float previous;
float readout;
float freq;
float held;

if gate && trigger {
    phase = fract(offset * random());
    if start != 0 { phase = fract(phase + start); }
}
if mode == Mode.Note {
    freq = 440 * (ratio * 16) * exp2((note - 58 + semitones + cents / 100.0) / 12.0 + min(32, max(-32, ratiomod)));
} else {
    if mode == Mode.Hz { freq = hz; }
    else { freq = BPM / 60.0 * exp2((semitones + cents / 100.0) / 12.0); }
    freq = freq * exp2(min(32, max(-32, ratiomod)));
}
if wave == Wave.Hold { previous = phase; }
phase = fract(phase + freq * DT);
readout = phase;
if phasemod != 0 {
    readout = phase + phasemod;
    if wave != Wave.Sine { readout = fract(readout); }
}
switch wave {
    case Wave.Sine { value = sin(TAU * readout) * level; }
    case Wave.Saw { value = (2 * readout - 1) * level; }
    case Wave.Square {
        if readout < 0.5 { value = level; }
        else { value = -level; }
    }
    case Wave.Triangle { value = (1 - abs(4 * readout - 2)) * level; }
    case Wave.Pulse {
        if readout < min(1.0, max(0.0, width + pwm)) { value = level; }
        else { value = -level; }
    }
    case Wave.Noise { value = random() * level; }
    case Wave.Hold {
        if (gate && trigger) || phase < previous || freq * DT >= 1.0 {
            held = random();
        }
        value = held * level;
    }
}
