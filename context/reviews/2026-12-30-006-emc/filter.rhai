// needs: ngspice
// E01. CISPR 16-1-2 context only. This fixture checks transfer.
// Synthetic single-ended transfer to a receiver. All values are illustrative.
// The DC feed is AC ground behind a choke. No common-mode path or CISPR detector.
fn response(variant, density) {
    let c = circuit();
    c.voltage("noise", ["source", "GND"], 0);
    c.resistor("sourceR", ["source", "in"], 1);
    if variant == "reference" {
        c.resistor("link", ["in", "port"], "1mΩ");
    } else {
        c.inductor("filter", ["in", "port"], #{ value: "2.2uH", resistance: "50mΩ" });
        c.capacitor("shunt", ["port", "GND"], #{ value: "100nF", esr: "10mΩ", esl: "1nH" });
        if variant == "damped" {
            c.capacitor("rc", ["port", "GND"], #{ value: "470nF", esr: "4.7Ω", esl: "1nH" });
        }
    }
    c.inductor("feed", ["port", "GND"], #{ value: "50uH", resistance: "0.1Ω" });
    c.capacitor("coupling", ["port", "rx"], #{ value: "100nF", esr: "20mΩ", esl: "1nH" });
    c.resistor("receiver", ["rx", "GND"], 50);
    c.gain("noise", "rx", #{ from: "100kHz", to: "10MHz", points: density }).points
}

let results = [];
for density in [100, 400] {
    let base = response("reference", density);
    for variant in ["LC", "damped"] {
        let own = response(variant, density);
        let worst = #{ db: -999.0 };
        let at1MHz = ();
        for (p, i) in own {
            if p.hz != base[i].hz { throw "frequency grids differ"; }
            let delta = p.db - base[i].db;
            if delta > worst.db { worst = #{ db: delta, hz: p.hz }; }
            if abs(p.hz - 1.0e6) < 1 { at1MHz = delta; }
        }
        results.push(#{ pointsPerDecade: density, variant: variant,
                        largestDelta: worst, deltaAt1MHzDb: at1MHz });
    }
}
results
