param u8 feedback label "Feedback %" range 0, 100 default 98;
out value;
float ring[4096];
int period;
int pos;
int next;
int excite;

if $gate && $trigger {
    period = min(4096, max(2, int(SR / $frequency + 0.5)));
    pos = 0;
    excite = 1;
}
if period > 0 {
    next = pos + 1;
    if next >= period { next = 0; }
    if excite {
        value = random();
        if next == 0 { excite = 0; }
    } else {
        value = (ring[pos] + ring[next]) * (feedback / 200.0);
    }
    ring[pos] = value;
    pos = next;
}
