param attack "Attack" [float 0.001, 2] [display 1000, 0, " ms"] = 0.01;
param decay "Decay" [float 0.001, 4] [display 1000, 0, " ms"] = 0.1;
param sustain "Sustain" [float 0, 1] [display 100, 1, "%"] = 0.7;
param release "Release" [float 0.001, 4] [display 1000, 0, " ms"] = 0.25;
out value;
gtin gate, trigger; vin velocity; aout active;
float level; float start; int n; int falling; int len;
if trigger { n = 0; start = level; falling = 0; }
if n < 2147483647 { n += 1; }
// Keep times in the expressions so export can fold them to sample counts.
if gate {
    active = 1;
    if !falling {
        len = max(1, int(attack * SR + 0.5));
        if n >= len { level = 1; falling = 1; n = 0; }
        else { level = n / float(len); }
    } else {
        if sustain >= 1 { level = 1; }
        else {
            level = 1 - (1 - max(0, sustain)) * min(1, n / float(max(1, int(decay * SR + 0.5))));
        }
    }
} else {
    len = max(1, int(release * SR + 0.5));
    level = start * (max(0, len - n) / float(len));
    active = level > 0;
}
value = level * velocity;
