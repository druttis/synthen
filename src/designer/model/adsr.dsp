fn samples(t) { return min(2147483647, max(1, floor(t * SR + 0.5))); }
param attack = 0.01;
param decay = 0.1;
param sustain = 0.7;
param release = 0.25;
out value;
gtin gate, trigger; vin velocity; aout active;
float level; float start; int n; int falling; int len;
if trigger { n = 0; start = level; falling = 0; }
if n < 2147483647 { n += 1; }
if gate {
    if !falling {
        len = int(samples(attack)); level = min(1, n / float(len));
        if n >= len { falling = 1; n = 0; }
    } else {
        if sustain >= 1 { level = 1; }
        else { level = 1 - (1 - min(1, max(0, sustain))) * min(1, n / samples(decay)); }
    }
} else { len = int(samples(release)); level = start * (max(0, len - n) / float(len)); }
value = level * velocity; active = gate || level > 0;
