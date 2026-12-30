param u16 decay label "Decay ms" range 1, 5000 default 200;
param i8 amount label "Amount" range -48, 48 default 12;
gtin gate, trigger;
out value;
float level;
int n;
int len;

// Split SR to round half samples exactly without overflowing ms * SR.
fn samples(ms) {
    return max(1, int(ms) * (int(SR) / 1000)
        + (int(ms) * (int(SR) - int(SR) / 1000 * 1000) + 500) / 1000);
}

if gate && trigger { level = 1; n = 0; }
else {
    if level > 0 {
        len = int(samples(decay));
        n += 1;
        level = max(0, len - n) / float(len);
    }
}
value = level * amount / 12.0;
