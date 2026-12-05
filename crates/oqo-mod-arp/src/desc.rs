use oqo_module::{ActionDesc, Curve, Kind, ModuleDesc, PageDesc, ParamDesc, Unit};

pub const RATES: [&str; 6] = ["1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32"];
/// Length of each rate in beats (quarter notes).
pub const RATE_BEATS: [f64; 6] = [1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];
pub const PATTERNS: [&str; 4] = ["UP", "DOWN", "UPDN", "RAND"];

static PARAMS: [ParamDesc; 4] = [
    ParamDesc::stepped("rate", "RATE", &RATES, 3),
    ParamDesc::stepped("pattern", "PATTERN", &PATTERNS, 0),
    ParamDesc::continuous("gate", "GATE", 0.05, 1.0, Curve::Linear, Unit::Percent, 0.6),
    ParamDesc::stepped("octs", "OCTS", &["1", "2", "3", "4"], 0),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "ARP",
    params: &[0, 1, 2, 3],
}];

static TELEMETRY: [&str; 24] = [
    "steps", "held", "latched", "playhead", "pool_len", "sounding", "", "", "p0", "p1", "p2", "p3",
    "p4", "p5", "p6", "p7", "p8", "p9", "p10", "p11", "p12", "p13", "p14", "p15",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "Held notes become a pattern on the beat grid",
    id: "arp",
    name: "ARP",
    kind: Kind::Sequencer,
    params: &PARAMS,
    pages: &PAGES,
    action: Some(ActionDesc { name: "LATCH" }),
    presets: &[],
    telemetry: &TELEMETRY,
};

#[cfg(test)]
mod tests {
    #[test]
    fn declaration_is_valid() {
        super::DESC.validate().unwrap();
    }
}
