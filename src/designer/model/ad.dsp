param attack "Attack ms" [1, 5000] = 10;
param decay "Decay ms" [1, 5000] = 200;
gtin gate, trigger;
out value;
aout active;
int rising;
int n;
int len;

// Split SR to round half samples exactly without overflowing ms * SR.
fn samples(ms) {
    return max(1, int(ms) * (int(SR) / 1000)
        + (int(ms) * (int(SR) - int(SR) / 1000 * 1000) + 500) / 1000);
}

if gate && trigger { rising = 1; n = 0; }
if rising {
    len = int(samples(attack));
    n += 1;
    if n >= len { value = 1; rising = 0; n = 0; }
    else { value = n / float(len); }
} else {
    if value > 0 {
        len = int(samples(decay));
        n += 1;
        value = max(0, len - n) / float(len);
    }
}
active = value > 0;
