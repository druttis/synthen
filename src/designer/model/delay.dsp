// One stereo echo or a bank of parallel combs. Modulate the read position.
in l;
in r;
in pregainmod "Pre Gain Mod";
in feedbackmod "Feedback Mod";
in dampmod "Damp Mod";
in ratemod "Rate Mod";
in depthmod "Depth Mod";
out left;
out right;
enum Mode { Ms, Sync, Note };
param Mode mode label "Mode";
param u16 time label "Time ms" range 1, 1000 default 250 {
    when mode == Mode.Sync { label "Division" range 1, 64 default 8 format "1/{raw}" }
    when mode == Mode.Note { label "Key" range 1, 120 default 58 }
};
param u8 count label "Count" range 1, 8 default 1;
param f32 pregain label "Pre Gain" range 0, 1 default 0.5;
param f32 dry label "Dry" range 0, 1 default 1;
param f32 feedback label "Feedback" range -1, 1 default 0.625;
param f32 damp label "Damp" range 0, 1 default 0.375;
param f32 rate label "Rate" range 0, 1;
param f32 depth label "Depth" range 0, 1;

// Unspecified parameters use the defaults of the selected mode.
preset "Echo" {}
preset "Chorus" {
    time = 20;
    pregain = 0.65;
    feedback = 0.1;
    damp = 0.2;
    rate = 0.32;
    depth = 0.6;
}
preset "Flanger" {
    time = 3;
    pregain = 0.6;
    feedback = -0.65;
    damp = 0.1;
    rate = 0.25;
    depth = 0.45;
}
preset "Reverb" {
    count = 8;
    pregain = 0.25;
    feedback = 0.85;
    damp = 0.4;
    rate = 0.1;
    depth = 0.15;
}

float buf[96000];
int cursor[16];
float memory[16];
float phase;
float subphase;
float prevL;
float prevR;
float pre;
float direct;
float fb;
float tone;
float speed;
float amount;
float sumL;
float sumR;
float feed;
float tap;
float filtered;
int shift;
int ticks;
int whole;
int rest;
int scale;
int nominal;
int k;
int ch;
int division;
int calculated;
float key;
float period;
int length;
int line;
int base;
int pos;
int read;

pre = min(1, max(0, pregain + pregainmod));
pre = pre * pre;
direct = dry;
fb = min(0.984375, max(-0.984375, feedback + feedbackmod));
tone = min(0.984375, max(0, damp + dampmod));
speed = min(1, max(0, rate + ratemod));
amount = min(1, max(0, depth + depthmod));
speed = speed * speed;
amount = amount * amount;
// Carry whole 1/1024 turns separately so a slow sweep still moves near half a turn.
subphase += speed * speed;
phase = fract(phase + floor(subphase) / 1024);
subphase = fract(subphase);
shift = round((1 + sin(TAU * (phase + subphase / 1024))) * (amount * amount * 1024));

// A voice follows the played note. Without one, Key sets the pitch.
if mode == Mode.Note {
    key = 58;
    if $note >= 1 && $note <= 120 { key = $note; }
    period = SR / (440.0 * exp2((key + min(time, 120) - 116) / 12.0));
} else {
    // Split the room scale before multiplying to keep ties exact in i32.
    if mode == Mode.Sync {
        division = int(BPM) * min(time, 64);
        // Twice the scale preserves half samples even for odd divisions.
        ticks = int(SR) * 32;
        whole = ticks / 735;
        rest = ticks - whole * 735;
    } else {
        ticks = min(int(SR), 60000000 / time) * time;
        whole = ticks / 11025;
        rest = ticks - whole * 11025;
    }
}
sumL = 0;
sumR = 0;
for i in 0..16 {
    if i < count * 2 {
        k = i / 2;
        ch = i - k * 2;
        line = ch * 8 + k;
        base = line * 6000;
        // Interleave channels so each active pair uses adjacent table entries.
        nominal = 1116;
        if k == 1 { nominal = 1188; }
        if k == 2 { nominal = 1276; }
        if k == 3 { nominal = 1356; }
        if k == 4 { nominal = 1422; }
        if k == 5 { nominal = 1492; }
        if k == 6 { nominal = 1556; }
        if k == 7 { nominal = 1618; }
        scale = nominal + ch * 24;
        if mode != Mode.Note {
            if mode == Mode.Sync {
                if count == 1 {
                    calculated = min(48000, (int(SR) * 240 + division / 2) / division);
                } else {
                    calculated = min(6000, (whole * scale + rest * scale / 735 + division) / (division * 2));
                }
            } else {
                if count == 1 {
                    calculated = min(48000, (ticks + 500) / 1000);
                } else {
                    calculated = min(6000, (whole * scale + rest * scale / 11025 + 500) / 1000);
                }
            }
            length = max(1, calculated);
        } else {
            if count == 1 {
                length = max(1, int(min(48000, period) + 0.5));
            } else {
                length = max(1, int(min(6000, period * scale / 11025.0) + 0.5));
            }
        }
        pos = cursor[line];
        if pos >= length { pos = 0; }
        read = pos + min(shift, length - 1);
        if read >= length { read -= length; }
        tap = buf[base + read];
        if ch == 0 {
            sumL += tap;
            feed = l;
        } else {
            sumR += tap;
            feed = r;
        }
        filtered = tap + tone * (memory[line] - tap);
        memory[line] = filtered;
        buf[base + pos] = feed * pre + fb * filtered;
        cursor[line] = pos + 1;
    }
}

// Block DC after the dry signal and unscaled comb outputs have been summed.
sumL += l * direct;
sumR += r * direct;
left = sumL - prevL + 0.99609375 * left;
right = sumR - prevR + 0.99609375 * right;
prevL = sumL;
prevR = sumR;
