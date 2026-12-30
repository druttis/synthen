param u8 feedback label "Feedback %" range 0, 100 default 98;
out value;
nin note;
gtin gate, trigger;
float ring[4096];
int period;
int pos;
int next;
int excite;

if gate && trigger {
    period = min(4096, max(2, int(SR / (440 * exp2((note - 58) / 12.0)) + 0.5)));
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
