mod artwork;
pub use artwork::Artwork;
mod legacy;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::HashSet, fs, io::Write, path::Path};
use synthen::{
    dsp::{self, Kind},
    live::Pool,
    project::{FxInput, fx_offset},
    vm::{Graph, Voice},
};
use tempfile::NamedTempFile;

pub(super) const PREVIEW_VOICES: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<Artwork>,
}
impl Metadata {
    pub fn empty(&self) -> bool {
        self.tags.is_empty() && self.artwork.is_none()
    }
    pub fn parse_tags(text: &str) -> Result<Vec<String>, String> {
        let mut seen = HashSet::new();
        let mut tags = Vec::new();
        for tag in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if tag.chars().count() > 24 || tag.chars().any(char::is_control) {
                return Err("Use up to 24 printable characters per tag".into());
            }
            if seen.insert(tag.to_lowercase()) {
                tags.push(tag.to_owned());
            }
            if tags.len() > 12 {
                return Err("Use up to 12 tags".into());
            }
        }
        Ok(tags)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Unit {
    Oscillator,
    Lfo,
    Envelope,
    Mul,
    Add,
    Filter,
    Output,
    Code,
    FxMono,
    #[serde(alias = "AudioInput")]
    FxStereo,
    TrackInput,
    TrackOutput,
    LastVoice,
    LastTrack,
    LastFx,
    Read,
    Accumulate,
    AudioOutput,
    Delay,
    Distortion,
    BitReducer,
    Decimator,
    Wavefolder,
    Saturator,
    DcBlocker,
    CombFilter,
    Eq,
    Compressor,
    Limiter,
    Constant,
    Mixer,
    Pan,
    StereoWidth,
    Crossfade,
    Clamp,
    Abs,
    Invert,
    Min,
    Max,
    Note,
    Velocity,
    Gate,
    WhiteNoise,
    PinkNoise,
    BrownNoise,
    FmOperator,
    Supersaw,
    KarplusStrong,
    Ad,
    Decay,
    PitchEnvelope,
    SampleHold,
    Slew,
}

const CORE_UNITS: [Unit; 10] = [
    Unit::Oscillator,
    Unit::Lfo,
    Unit::Envelope,
    Unit::Mul,
    Unit::Add,
    Unit::Filter,
    Unit::Output,
    Unit::Code,
    Unit::FxStereo,
    Unit::AudioOutput,
];

pub(super) const LIBRARY_FX: [Unit; 11] = [
    Unit::Delay,
    Unit::Distortion,
    Unit::BitReducer,
    Unit::Decimator,
    Unit::Wavefolder,
    Unit::Saturator,
    Unit::DcBlocker,
    Unit::CombFilter,
    Unit::Eq,
    Unit::Compressor,
    Unit::Limiter,
];

pub(super) const SYNTHESIS_UNITS: [Unit; 29] = [
    Unit::Read,
    Unit::Accumulate,
    Unit::LastVoice,
    Unit::LastTrack,
    Unit::LastFx,
    Unit::Constant,
    Unit::Mixer,
    Unit::Pan,
    Unit::StereoWidth,
    Unit::Crossfade,
    Unit::Clamp,
    Unit::Abs,
    Unit::Invert,
    Unit::Min,
    Unit::Max,
    Unit::Note,
    Unit::Velocity,
    Unit::Gate,
    Unit::WhiteNoise,
    Unit::PinkNoise,
    Unit::BrownNoise,
    Unit::FmOperator,
    Unit::Supersaw,
    Unit::KarplusStrong,
    Unit::Ad,
    Unit::Decay,
    Unit::PitchEnvelope,
    Unit::SampleHold,
    Unit::Slew,
];

pub(super) fn factory_units() -> impl Iterator<Item = Unit> {
    CORE_UNITS
        .into_iter()
        .chain(LIBRARY_FX)
        .chain(SYNTHESIS_UNITS)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: Cow<'static, str>,
    pub control: Option<dsp::Control>,
    legacy: legacy::Presentation,
    port_label: Option<String>,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    kind: Kind,
}

impl Input {
    pub(super) fn slider_value(&self, fraction: f32) -> f32 {
        let (lo, hi, t) = (
            f64::from(self.min),
            f64::from(self.max),
            f64::from(fraction),
        );
        if t <= 0. {
            return self.min;
        }
        if t >= 1. {
            return self.max;
        }
        let value = if self.log_scale() {
            (lo.log2() + t * (hi.log2() - lo.log2())).exp2()
        } else {
            lo * (1. - t) + hi * t
        };
        (value as f32).clamp(self.min, self.max)
    }

    fn log_scale(&self) -> bool {
        matches!(
            self.control.as_ref().map(|c| &c.kind),
            Some(dsp::ControlKind::Float { log: true, .. })
        ) || self.legacy == legacy::Presentation::Log
    }

    pub(super) fn legacy_choices(&self) -> Option<&'static [&'static str]> {
        match self.legacy {
            legacy::Presentation::Choices(items) => Some(items),
            _ => None,
        }
    }

    pub(super) fn control_value(&self, value: f32) -> f32 {
        if let Some(c) = &self.control {
            c.quantize(value)
        } else if matches!(
            self.legacy,
            legacy::Presentation::Whole | legacy::Presentation::Choices(_)
        ) {
            value.round()
        } else {
            value
        }
    }

    fn connectable(&self) -> bool {
        self.signal_only()
    }

    pub(super) fn signal_only(&self) -> bool {
        self.kind == Kind::Input
    }

    pub fn label(&self) -> &str {
        self.port_label
            .as_deref()
            .or_else(|| self.control.as_ref().map(|c| c.label.as_str()))
            .unwrap_or(&self.name)
    }

    pub fn fraction(&self, value: f32) -> f32 {
        // A finite Float32 interval may overflow on subtraction or
        // collapse to a single value after log2 in single precision.
        let (lo, hi, x) = (f64::from(self.min), f64::from(self.max), f64::from(value));
        if lo == hi {
            0.
        } else if self.log_scale() {
            ((x.log2() - lo.log2()) / (hi.log2() - lo.log2())) as f32
        } else {
            ((x - lo) / (hi - lo)) as f32
        }
    }
}

const fn parameter(name: &'static str, min: f32, max: f32, default: f32) -> Input {
    Input {
        name: Cow::Borrowed(name),
        control: None,
        legacy: legacy::Presentation::Plain,
        port_label: None,
        kind: Kind::Parameter,
        min,
        max,
        default,
    }
}

const fn signal(name: &'static str) -> Input {
    let mut port = parameter(name, 0., 0., 0.);
    port.kind = Kind::Input;
    port
}

impl Unit {
    pub fn title(self) -> &'static str {
        match self {
            Self::Oscillator => "Oscillator",
            Self::Lfo => "LFO",
            Self::Envelope => "Envelope",
            Self::Mul => "Mul",
            Self::Add => "Add",
            Self::Filter => "SVF",
            Self::Delay => "Delay",
            Self::Distortion => "Distortion",
            Self::BitReducer => "Bit Reducer",
            Self::Decimator => "Decimator",
            Self::Wavefolder => "Wavefolder",
            Self::Saturator => "Saturator",
            Self::DcBlocker => "DC Blocker",
            Self::CombFilter => "Comb Filter",
            Self::Eq => "EQ",
            Self::Compressor => "Compressor",
            Self::Limiter => "Limiter",
            Self::Constant => "Constant",
            Self::Mixer => "Mixer",
            Self::Pan => "Pan",
            Self::StereoWidth => "Stereo Width",
            Self::Crossfade => "Crossfade",
            Self::Clamp => "Clamp",
            Self::Abs => "Abs",
            Self::Invert => "Invert",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::Note => "Note",
            Self::Velocity => "Velocity",
            Self::Gate => "Gate",
            Self::WhiteNoise => "White Noise",
            Self::PinkNoise => "Pink Noise",
            Self::BrownNoise => "Brown Noise",
            Self::FmOperator => "FM Operator",
            Self::Supersaw => "Supersaw",
            Self::KarplusStrong => "Karplus-Strong",
            Self::Ad => "AD",
            Self::Decay => "Decay",
            Self::PitchEnvelope => "Pitch Envelope",
            Self::SampleHold => "Sample & Hold",
            Self::Slew => "Slew",
            Self::Output => "Mono Output",
            Self::FxMono => "Mono In",
            Self::FxStereo => "Stereo In",
            Self::TrackInput => "Track Input",
            Self::TrackOutput => "Track Output",
            Self::LastVoice => "Last Voice",
            Self::LastTrack => "Last Track",
            Self::LastFx => "Last FX",
            Self::Read => "READ",
            Self::Accumulate => "ACCUMULATE",
            Self::AudioOutput => "Audio Output",
            Self::Code => "Code",
        }
    }

    pub fn inputs(self) -> &'static [Input] {
        const SIGNAL: Input = signal("signal");
        // Fallback ranges for old patches and untyped custom declarations.
        // New OSC and SVF controls are parsed from their DSP templates.
        const OSC: &[Input] = &[
            parameter("ratio", 0., 16., 1.),
            parameter("level", 0.0, 1.0, 1.0),
            parameter("wave", 0.0, 1.0, 0.0),
            parameter("phasemod", -1., 1., 0.),
            parameter("semitones", -24., 24., 0.),
            parameter("cents", -100., 100., 0.),
            parameter("offset", 0., 1., 0.),
        ];
        const LFO: &[Input] = &[
            parameter("rate", 0.01, 20.0, 4.0),
            parameter("depth", 0.0, 12.0, 0.25),
        ];
        const ADSR: &[Input] = &[
            parameter("attack", 0.001, 2.0, 0.01),
            parameter("decay", 0.001, 4.0, 0.1),
            parameter("sustain", 0.0, 1.0, 0.7),
            parameter("release", 0.001, 4.0, 0.25),
        ];
        const BINARY: &[Input] = &[signal("a"), signal("b")];
        const FILTER: &[Input] = &[
            SIGNAL,
            parameter("cutoff", 20.0, 20000.0, 2400.0),
            parameter("q", 0.5, 20., std::f32::consts::FRAC_1_SQRT_2),
            parameter("mode", 0., 3., 0.),
        ];
        const OUTPUT: &[Input] = &[SIGNAL, parameter("level", 0.0, 1.0, 0.15)];
        const STEREO: &[Input] = &[signal("left"), signal("right")];
        const CODE: &[Input] = &[SIGNAL];
        const TRACK: &[Input] = &[signal("port")];
        match self {
            Self::TrackOutput => TRACK,
            Self::Oscillator => OSC,
            Self::Lfo => LFO,
            Self::Envelope => ADSR,
            Self::Mul | Self::Add => BINARY,
            Self::Filter => FILTER,
            Self::Output => OUTPUT,
            Self::AudioOutput => STEREO,
            Self::Code | Self::Accumulate => CODE,
            // Library templates declare their ports directly in DSP.
            _ => &[],
        }
    }

    fn accepts_setting(self, port: &Input, value: f32) -> bool {
        if let Some(control) = &port.control {
            return control.quantize(value) == value;
        }
        (port.min..=port.max).contains(&value)
            && (!(self == Self::Oscillator && port.name == "semitones") || value.fract() == 0.)
    }

    fn factory_control(self, name: &str) -> Option<Input> {
        match (self, name) {
            (Self::Code, _) => None,
            (Self::Oscillator, "pitch") => Some(parameter("pitch", -24., 24., 0.)),
            _ => self
                .inputs()
                .iter()
                .find(|p| !p.signal_only() && p.name == name)
                .cloned(),
        }
    }

    fn outputs(self) -> &'static [&'static str] {
        match self {
            Self::FxStereo
            | Self::LastVoice
            | Self::LastTrack
            | Self::LastFx
            | Self::Pan
            | Self::StereoWidth => &["left", "right"],
            Self::Gate => &["value", "pulse"],
            _ if LIBRARY_FX.contains(&self) => &["left", "right"],
            Self::TrackInput => &["port"],
            Self::Output | Self::AudioOutput | Self::Accumulate | Self::TrackOutput => &[],
            _ => &["value"],
        }
    }

    pub(super) fn source(self) -> String {
        let mut code = String::new();
        for port in self.inputs() {
            if port.signal_only() {
                code.push_str(&format!("in {};\n", port.name));
            } else {
                code.push_str(&format!("param {} = {};\n", port.name, port.default));
            }
        }
        for name in self.outputs() {
            code.push_str(&format!("out {name};\n"));
        }
        let body = match self {
            Self::Oscillator => return include_str!("model/osc.dsp").into(),
            Self::Lfo => {
                "float phase; phase = fract(phase + rate * DT);
                         value = sin(TAU * phase) * depth;"
            }
            Self::Envelope => return include_str!("model/adsr.dsp").into(),
            Self::Mul => "value = a * b;",
            Self::Add => "value = a + b;",
            Self::Filter => return include_str!("model/svf.dsp").into(),
            Self::Delay => return include_str!("model/delay.dsp").into(),
            Self::Distortion => return include_str!("model/distortion.dsp").into(),
            Self::BitReducer => return include_str!("model/bit_reducer.dsp").into(),
            Self::Decimator => return include_str!("model/decimator.dsp").into(),
            Self::Wavefolder => return include_str!("model/wavefolder.dsp").into(),
            Self::Saturator => return include_str!("model/saturator.dsp").into(),
            Self::DcBlocker => return include_str!("model/dc_blocker.dsp").into(),
            Self::CombFilter => return include_str!("model/comb_filter.dsp").into(),
            Self::Eq => return include_str!("model/eq.dsp").into(),
            Self::Compressor => return include_str!("model/compressor.dsp").into(),
            Self::Limiter => return include_str!("model/limiter.dsp").into(),
            Self::Constant => return include_str!("model/constant.dsp").into(),
            Self::Mixer => return include_str!("model/mixer.dsp").into(),
            Self::Pan => return include_str!("model/pan.dsp").into(),
            Self::StereoWidth => return include_str!("model/stereo_width.dsp").into(),
            Self::Crossfade => return include_str!("model/crossfade.dsp").into(),
            Self::Clamp => return include_str!("model/clamp.dsp").into(),
            Self::Abs => return include_str!("model/abs.dsp").into(),
            Self::Invert => return include_str!("model/invert.dsp").into(),
            Self::Min => return include_str!("model/min.dsp").into(),
            Self::Max => return include_str!("model/max.dsp").into(),
            Self::Note => return include_str!("model/note.dsp").into(),
            Self::Velocity => return include_str!("model/velocity.dsp").into(),
            Self::Gate => return include_str!("model/gate.dsp").into(),
            Self::WhiteNoise => return include_str!("model/white_noise.dsp").into(),
            Self::PinkNoise => return include_str!("model/pink_noise.dsp").into(),
            Self::BrownNoise => return include_str!("model/brown_noise.dsp").into(),
            Self::FmOperator => return include_str!("model/fm_operator.dsp").into(),
            Self::Supersaw => return include_str!("model/supersaw.dsp").into(),
            Self::KarplusStrong => return include_str!("model/karplus_strong.dsp").into(),
            Self::Ad => return include_str!("model/ad.dsp").into(),
            Self::Decay => return include_str!("model/decay.dsp").into(),
            Self::PitchEnvelope => return include_str!("model/pitch_envelope.dsp").into(),
            Self::SampleHold => return include_str!("model/sample_hold.dsp").into(),
            Self::Slew => return include_str!("model/slew.dsp").into(),
            Self::FxStereo => return include_str!("model/audio_input.dsp").into(),
            Self::FxMono => "audioin l,r; value=l;",
            Self::TrackInput => "port = 0;",
            Self::TrackOutput => "",
            Self::LastVoice => "lastvoice l,r; left=l; right=r;",
            Self::LastTrack => "lasttrack l,r; left=l; right=r;",
            // Unbound templates for the library thumbnail. Inserting a node binds it first.
            Self::Read => "value = 0;",
            Self::Accumulate => "",
            Self::LastFx => "lastfx l,r; left=l; right=r;",
            Self::AudioOutput => return include_str!("model/audio_output.dsp").into(),
            Self::Output => "audioout left, right; left = signal * level; right = left;",
            Self::Code => "value = signal;",
        };
        code.push_str(body);
        code
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeMode {
    #[default]
    Expanded,
    Compact,
    Minimal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub global: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// Editing identity only. Legacy nodes group by normalized DSP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) type_id: Option<String>,
    #[serde(default)]
    pub mode: NodeMode,
    #[serde(default, skip_serializing_if = "Metadata::empty")]
    pub metadata: Metadata,
    pub unit: Unit,
    pub x: f32,
    pub y: f32,
    pub values: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) project_variable: Option<String>,
    // Routing belongs to this instance, independent of shared DSP definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) fx_input: Option<FxInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) signal: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) signal_name: Option<String>,
    #[serde(skip)]
    ports: Option<Ports>,
}

#[derive(Clone, Debug, PartialEq)]
struct OutputPort {
    name: String,
    label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Ports {
    scope_template: Option<&'static str>,
    presets: std::sync::Arc<[dsp::Preset]>,
    conditional: Vec<(usize, dsp::Control)>,
    hidden: u16,
    inputs: Vec<Input>,
    outputs: Vec<OutputPort>,
}

impl Ports {
    fn for_node(project: &str, unit: Unit, source: Option<&str>) -> Result<Option<Self>, String> {
        match (unit, source) {
            (_, Some(code)) => Self::parse(project, unit, code).map(Some),
            (_, None)
                if matches!(unit, Unit::Oscillator | Unit::Envelope | Unit::Filter)
                    || LIBRARY_FX.contains(&unit)
                    || SYNTHESIS_UNITS.contains(&unit) =>
            {
                Self::parse(project, unit, &unit.source()).map(Some)
            }
            (Unit::Code, None) => Err("Missing Code source".into()),
            (_, None) => Ok(None),
        }
    }

    fn parse(project: &str, unit: Unit, source: &str) -> Result<Self, String> {
        if source.len() > 64 * 1024 {
            return Err("Code exceeds 64 KiB".into());
        }
        let program = dsp::compile_project(project, source).map_err(|e| e.to_string())?;
        // A renamed factory node or unchanged Apply keeps its scope bindings.
        // Compare compiled identity before adapting any explicit source.
        let templates: &[&'static str] = match unit {
            Unit::Oscillator => &[
                include_str!("model/osc.dsp"),
                include_str!("model/osc_voice_legacy.dsp"),
                include_str!("model/osc_float.dsp"),
            ],
            Unit::Delay => &[include_str!("model/delay.dsp")],
            _ => &[],
        };
        let mut scope_template = templates.iter().copied().find(|&t| source == t);
        if scope_template.is_none() && !templates.is_empty() {
            let identity = program.clone().into_node_identity();
            scope_template = templates
                .iter()
                .copied()
                .find(|t| dsp::node_identity_project(project, t).is_ok_and(|p| p == identity));
        }
        let mut inputs: Vec<Input> = vec![];
        let mut outputs = Vec::new();
        for binding in program.bindings {
            match binding.kind {
                Kind::Input | Kind::Parameter => {
                    if inputs.len() == 16
                        || (binding.kind != Kind::Parameter
                            && inputs.iter().filter(|p| p.connectable()).count() == 8)
                    {
                        return Err("At most eight cable inputs and sixteen rows in total".into());
                    }
                    if binding.kind == Kind::Input {
                        inputs.push(Input {
                            name: Cow::Owned(binding.name),
                            port_label: binding.port_label,
                            ..signal("")
                        });
                        continue;
                    }
                    if let Some(control) = binding.control {
                        let (min, max) = control.range();
                        // Slider endpoints describe the entire display range.
                        // Quantize only after interpolation, keeping zero centered.
                        inputs.push(Input {
                            name: Cow::Owned(binding.name),
                            port_label: binding.port_label,
                            kind: binding.kind,
                            min,
                            max: if matches!(control.kind, dsp::ControlKind::Normalized { .. }) {
                                1.
                            } else {
                                max
                            },
                            default: binding.initial,
                            control: Some(control),
                            legacy: legacy::Presentation::Plain,
                        });
                        continue;
                    }
                    if let Some(mut port) = unit.factory_control(&binding.name) {
                        if !unit.accepts_setting(&port, binding.initial) {
                            return Err(format!(
                                "Invalid {} default (range {}..{})",
                                binding.name, port.min, port.max
                            ));
                        }
                        port.kind = binding.kind;
                        port.legacy = legacy::presentation(unit, &binding.name);
                        port.default = binding.initial;
                        inputs.push(port);
                        continue;
                    }
                    inputs.push(Input {
                        name: Cow::Owned(binding.name),
                        port_label: binding.port_label,
                        control: None,
                        legacy: legacy::Presentation::Plain,
                        kind: binding.kind,
                        min: binding.initial.min(-1.0),
                        max: binding.initial.max(1.0),
                        default: binding.initial,
                    });
                }
                Kind::Output => outputs.push(OutputPort {
                    name: binding.name,
                    label: binding.port_label,
                }),
                _ => {}
            }
        }
        // Old edited oscillators had at most eight rows and could declare
        // their own hz. Preserve those ranges regardless of declaration order.
        if unit == Unit::Oscillator
            && inputs.len() > 8
            && let Some(hz) = inputs
                .iter_mut()
                .find(|p| p.name == "hz" && p.kind == Kind::Parameter && p.control.is_none())
            && (1. / 64. ..=16384.).contains(&hz.default)
        {
            *hz = parameter("hz", 1. / 64., 16384., hz.default);
            hz.legacy = legacy::Presentation::Log;
        }
        // Untyped factory parameters get their limits here, after the DSP
        // parser has validated the explicitly declared controls.
        if !program.presets.is_empty() {
            for (index, port) in inputs
                .iter()
                .filter(|p| p.kind == Kind::Parameter)
                .enumerate()
            {
                if port.control.is_none()
                    && (port.log_scale() || unit.factory_control(&port.name).is_some())
                    && let Some(preset) = program
                        .presets
                        .iter()
                        .find(|p| !unit.accepts_setting(port, p.values[index]))
                {
                    return Err(format!(
                        "Invalid {} value in preset '{}'",
                        port.name, preset.name
                    ));
                }
            }
        }
        Ok(Self {
            scope_template,
            presets: program.presets.into(),
            conditional: inputs
                .iter()
                .enumerate()
                .filter_map(|(i, input)| {
                    let c = input.control.as_ref()?;
                    c.base_default().map(|_| (i, c.clone()))
                })
                .collect(),
            hidden: 0,
            inputs,
            outputs,
        })
    }

    // Enum selectors are unconditional. Resolve from the original declarations,
    // never from the previous mode's overrides.
    fn resolve(&mut self, values: &mut [f32]) {
        if values.len() != self.inputs.len() {
            return; // validate() reports malformed files.
        }
        self.hidden = 0;
        for (i, base) in &self.conditional {
            let (active, default, visible) = base
                .resolve(|name| {
                    let index = self.inputs.iter().position(|p| p.name == name).unwrap();
                    values[index]
                })
                .unwrap_or((base, base.base_default().unwrap(), true));
            let port = &mut self.inputs[*i];
            (port.min, port.max) = active.range();
            port.default = default;
            port.control = Some(active.clone());
            if !visible {
                self.hidden |= 1 << *i;
            }
            // A mode change may invalidate an otherwise legal value. Leave
            // malformed data outside the base range for validate() to reject.
            if !(port.min..=port.max).contains(&values[*i])
                && base.quantize(values[*i]) == values[*i]
            {
                values[*i] = default;
            }
        }
    }

    fn include_values(&mut self, unit: Unit, values: &mut [f32]) {
        self.resolve(values);
        // A changed default can shrink a range past an existing user setting.
        for (port, &value) in self.inputs.iter_mut().zip(values.iter()) {
            if port.signal_only()
                || port.control.is_some()
                || port.log_scale()
                || unit.factory_control(&port.name).is_some()
            {
                continue;
            }
            port.min = port.min.min(value);
            port.max = port.max.max(value);
        }
    }
}

impl Node {
    pub(super) fn presets(&self) -> &[dsp::Preset] {
        self.ports.as_ref().map_or(&[], |ports| &ports.presets)
    }

    fn matches_preset(&self, preset: &dsp::Preset) -> bool {
        self.inputs()
            .iter()
            .zip(&self.values)
            .filter(|(p, _)| p.kind == Kind::Parameter)
            .map(|(_, v)| v.to_bits())
            .eq(preset.values.iter().map(|v| v.to_bits()))
    }

    pub(super) fn matching_preset(&self) -> Option<usize> {
        self.presets().iter().position(|p| self.matches_preset(p))
    }

    pub(super) fn preset_change(&self, id: usize, index: usize) -> Result<Self, String> {
        let preset = self.presets().get(index).ok_or("Unknown preset")?;
        let mut next = self.clone();
        let mut values = preset.values.iter();
        for (port, slot) in self.inputs().iter().zip(&mut next.values) {
            if port.kind == Kind::Parameter {
                *slot = *values.next().ok_or("Missing preset value")?;
            }
        }
        // Resolve only after all selectors have their final values. A stale
        // or invalid preset must never be silently corrected on application.
        let ports = next.ports.as_mut().ok_or("Missing preset controls")?;
        ports.include_values(self.unit, &mut next.values);
        if !next.matches_preset(preset) {
            return Err("Invalid preset values".into());
        }
        for (i, (port, &value)) in next.inputs().iter().zip(&next.values).enumerate() {
            if port.kind == Kind::Parameter {
                if !value.is_finite() || !self.unit.accepts_setting(port, value) {
                    return Err(format!("Invalid preset value for {}", port.name));
                }
                next.check_setting(id, i, value)?;
            }
        }
        Ok(next)
    }

    pub(super) fn hidden(&self, i: usize) -> bool {
        self.ports
            .as_ref()
            .is_some_and(|p| p.hidden & (1 << i) != 0)
    }

    pub(super) fn mode_change(&self, i: usize, value: f32) -> Option<Self> {
        if self.ports.as_ref()?.conditional.is_empty()
            || !matches!(
                self.inputs()[i].control.as_ref()?.kind,
                dsp::ControlKind::Choices(_)
            )
        {
            return None;
        }
        // Stage changes until all required audio queues have accepted them.
        let mut next = self.clone();
        next.values[i] = value;
        next.ports.as_mut()?.resolve(&mut next.values);
        Some(next)
    }

    pub(super) const OSC_MODE: usize = 8;

    pub(super) fn is_default_stereo(&self) -> bool {
        self.unit == Unit::FxStereo && self.fx_input.is_none()
    }

    pub(super) fn display_title(&self) -> &str {
        if self.unit == Unit::TrackOutput
            && let Some(name) = &self.signal_name
        {
            return name;
        }
        if self.is_default_stereo() {
            return Unit::FxStereo.title();
        }
        self.fx_input
            .as_ref()
            .map_or_else(|| self.type_title(), |input| &input.name)
    }

    pub fn inputs(&self) -> &[Input] {
        match &self.ports {
            Some(p) => &p.inputs,
            None => self.unit.inputs(),
        }
    }

    pub fn connectable(&self, i: usize) -> bool {
        self.inputs().get(i).is_some_and(Input::connectable)
    }

    pub fn output_at(&self, index: usize) -> Option<&str> {
        match &self.ports {
            Some(p) => p.outputs.get(index).map(|p| p.name.as_str()),
            None => self.unit.outputs().get(index).copied(),
        }
    }

    pub fn output_label(&self, index: usize) -> Option<&str> {
        match &self.ports {
            Some(p) => p
                .outputs
                .get(index)
                .map(|p| p.label.as_deref().unwrap_or(&p.name)),
            None => self.output_at(index),
        }
    }

    pub fn output_count(&self) -> usize {
        match &self.ports {
            Some(p) => p.outputs.len(),
            None => self.unit.outputs().len(),
        }
    }

    pub fn source(&self) -> String {
        if let Some(name) = &self.project_variable {
            // Local port identifiers shadow project variables in the DSP language.
            let port = if name == "port" { "port_" } else { "port" };
            return match self.unit {
                Unit::Read => format!(r#"out {port} "{name}"; {port} = {name};"#),
                Unit::Accumulate => format!(r#"in {port} "{name}"; {name} = {name} + {port};"#),
                _ => self.unit.source(),
            };
        }
        self.source.clone().unwrap_or_else(|| self.unit.source())
    }

    pub(super) fn bind_variable(&mut self, project: &str, name: String) -> Result<(), String> {
        self.project_variable = Some(name);
        self.ports = Some(Ports::parse(project, self.unit, &self.source())?);
        Ok(())
    }

    // Keep scope out of the editable source and project type identity. A rename
    // or an unchanged Apply can give a factory oscillator an explicit source.
    pub(super) fn global_osc(&self) -> bool {
        self.global
            && self.unit == Unit::Oscillator
            && self
                .ports
                .as_ref()
                .and_then(|ports| ports.scope_template)
                .is_some()
    }

    pub(super) fn check_setting(&self, id: usize, input: usize, value: f32) -> Result<(), String> {
        if input == Self::OSC_MODE && value == 0. && self.global_osc() {
            return Err(format!(
                "Node #{}: Global Osc requires Hz or Sync mode",
                id + 1
            ));
        }
        Ok(())
    }

    /// The project definition precedes any scope-dependent frame binding.
    pub(super) fn scope_definition(
        &self,
        project: &str,
        fx: bool,
    ) -> Result<Option<dsp::Program>, String> {
        if self.adapted_template(fx).is_some() {
            Ok(Some(dsp::node_identity_project(project, &self.source())?))
        } else {
            Ok(None)
        }
    }

    fn adapted_template(&self, fx: bool) -> Option<&'static str> {
        self.ports
            .as_ref()?
            .scope_template
            .filter(|_| self.global || (fx && self.unit == Unit::Delay))
    }

    fn add_to_graph(&self, graph: &mut Graph, project: &str, fx: bool) -> Result<usize, String> {
        if let Some(slot) = self.signal {
            return graph.add_signal_project(
                project,
                slot,
                self.unit == Unit::TrackOutput,
                self.type_title(),
            );
        }
        let Some(template) = self.adapted_template(fx) else {
            return graph.add_named_project(project, &self.source(), self.type_title());
        };
        // Preserve the voice program's binding order for shared definitions.
        if self.unit == Unit::Delay || template.contains("$note") {
            return graph.add_adapted_project(
                project,
                &self.source(),
                self.type_title(),
                self.global,
            );
        }
        // Older oscillator templates declared their frame inputs explicitly.
        let mut source = template
            .replace("nin note;", "float note;")
            .replace("gtin gate, trigger;", "float gate = 1; float trigger = 1;");
        source.push_str("\ntrigger = 0;");
        graph.add_named_project(project, &source, self.type_title())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Wire {
    pub from: usize,
    #[serde(default)]
    pub output: usize,
    pub to: usize,
    pub input: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    // Owned by the song. Clones keep the same immutable compiler context.
    #[serde(skip)]
    pub(crate) project_code: std::sync::Arc<str>,
    #[serde(deserialize_with = "legacy::nodes")]
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
}

impl Default for Model {
    fn default() -> Self {
        let mut model = Self {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let osc = model.add(Unit::Oscillator, 48.0, 6.0);
        let env = model.add(Unit::Envelope, 358.0, 266.0);
        let mul = model.add(Unit::Mul, 358.0, 135.0);
        let out = model.add(Unit::Output, 650.0, 135.0);
        model.connect(osc, mul, 0);
        model.connect(env, mul, 1);
        model.connect(mul, out, 0);
        model
    }
}

#[derive(Serialize, Deserialize)]
struct Document<T> {
    version: u32,
    patch: T,
}

const VERSION: u32 = 2;

impl Model {
    pub(super) fn new_value() -> Result<Self, String> {
        let mut model = Self {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let id = model.add(Unit::Code, 48., 56.);
        model.set_code(id, r#"label "Value"; out value; value = $value;"#)?;
        Ok(model)
    }

    pub(super) fn validate_track(&self, value: bool) -> Result<(), String> {
        self.graph()?.validate_track(value)
    }

    pub(super) fn new_fx() -> Result<Self, String> {
        let mut model = Self {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let input = model.add(Unit::FxStereo, 48., 56.);
        let output = model.add(Unit::AudioOutput, 358., 56.);
        for channel in 0..2 {
            if !model.connect_output(input, channel, output, channel) {
                return Err("Invalid stereo FX template".into());
            }
        }
        Ok(model)
    }

    pub(in crate::designer) fn fx_inputs(&self) -> Vec<FxInput> {
        let mut inputs: Vec<_> = self
            .nodes
            .iter()
            .filter_map(|n| n.fx_input.clone())
            .collect();
        inputs.sort_by_key(|input| input.id);
        inputs
    }

    /// The first Stereo In reads the implicit destination (ID 0). Copies
    /// and file imports use the same rule as factory insertions.
    pub(super) fn new_input(&self, unit: Unit) -> Option<FxInput> {
        match unit {
            Unit::FxMono => {}
            Unit::FxStereo if self.nodes.iter().any(Node::is_default_stereo) => {}
            _ => return None,
        }
        let inputs = self.fx_inputs();
        let id = inputs
            .iter()
            .zip(1..)
            .find_map(|(input, candidate)| (input.id != candidate).then_some(candidate))
            .unwrap_or(inputs.len() as u32 + 1);
        let name = (id..)
            .map(|n| format!("{} {n}", unit.title()))
            .find(|name| inputs.iter().all(|i| !i.name.eq_ignore_ascii_case(name)))
            .unwrap();
        Some(FxInput {
            id,
            name,
            mono: unit == Unit::FxMono,
        })
    }

    pub fn add(&mut self, unit: Unit, x: f32, y: f32) -> usize {
        // Keep the legacy Lfo variant for saved graphs only.
        if unit == Unit::Lfo {
            let id = self.add(Unit::Oscillator, x, y);
            let node = &mut self.nodes[id];
            node.values[1] = 0.25;
            node.values[Node::OSC_MODE] = 1.;
            if let Some(ports) = &mut node.ports {
                ports.resolve(&mut node.values);
            }
            return id;
        }
        let id = self.nodes.len();
        let source = (unit == Unit::Code).then(|| unit.source());
        let mut ports = Ports::for_node("", unit, source.as_deref())
            .expect("factory DSP template must compile");
        let inputs = ports
            .as_ref()
            .map_or_else(|| unit.inputs(), |p| p.inputs.as_slice());
        let mut values: Vec<_> = inputs.iter().map(|p| p.default).collect();
        if let Some(p) = &mut ports {
            p.resolve(&mut values);
        }
        self.nodes.push(Node {
            global: false,
            type_name: None,
            type_id: matches!(unit, Unit::FxMono | Unit::FxStereo)
                .then(|| format!("factory:{unit:?}")),
            mode: NodeMode::Compact,
            metadata: Metadata::default(),
            unit,
            x,
            y,
            values,
            source,
            project_variable: None,
            fx_input: self.new_input(unit),
            signal: None,
            signal_name: None,
            ports,
        });
        id
    }

    #[cfg(test)]
    pub fn set_mode(&mut self, id: usize, mode: NodeMode) {
        self.nodes[id].mode = mode;
    }

    pub fn remove(&mut self, id: usize) {
        if id >= self.nodes.len() {
            return;
        }
        self.nodes.remove(id);
        self.wires.retain_mut(|w| {
            if w.from == id || w.to == id {
                return false;
            }
            w.from -= usize::from(w.from > id);
            w.to -= usize::from(w.to > id);
            true
        });
    }

    fn ports(&self, wire: Wire) -> Option<(&str, &str)> {
        let output = self.nodes.get(wire.from)?.output_at(wire.output)?;
        let target = self.nodes.get(wire.to)?;
        if !target.connectable(wire.input) {
            return None;
        }
        let input = target.inputs().get(wire.input)?;
        Some((output, input.name.as_ref()))
    }

    pub fn set_code(&mut self, id: usize, source: &str) -> Result<(), String> {
        self.edit_source(id, source, false)
    }

    pub(super) fn edit_source(
        &mut self,
        id: usize,
        source: &str,
        keep_values: bool,
    ) -> Result<(), String> {
        let old = self.nodes.get(id).ok_or("Expected Code node")?;
        let mut ports = Ports::parse(&self.project_code, old.unit, source)?;
        // Remap both ends on a copy so a failed edit also leaves self-loops intact.
        let mut candidate = self.clone();
        let remap_output = |i: usize| {
            let name = old.output_at(i).ok_or("Invalid output")?;
            ports
                .outputs
                .iter()
                .position(|p| p.name == name)
                .ok_or_else(|| format!("Disconnect '{name}' before renaming or removing it"))
        };
        for wire in candidate.wires.iter_mut().filter(|w| w.from == id) {
            wire.output = remap_output(wire.output)?;
        }
        let node = &mut candidate.nodes[id];
        let remap = |i: usize| {
            let name = &old.inputs().get(i).ok_or("Invalid input")?.name;
            ports
                .inputs
                .iter()
                .position(|p| p.name == *name)
                .ok_or_else(|| format!("Disconnect '{name}' before removing it"))
        };
        for wire in candidate.wires.iter_mut().filter(|w| w.to == id) {
            wire.input = remap(wire.input)?;
        }
        let mut use_default = 0u16;
        node.values = ports
            .inputs
            .iter()
            .enumerate()
            .map(|(index, p)| {
                if p.signal_only() {
                    return 0.;
                }
                old.inputs()
                    .iter()
                    .zip(&old.values)
                    .find(|(prev, value)| {
                        prev.name == p.name
                            && !prev.signal_only()
                            && (keep_values || prev.default != **value)
                    })
                    .map_or_else(
                        || {
                            use_default |= 1 << index;
                            p.default
                        },
                        |(_, &v)| p.control.as_ref().map_or(v, |c| c.quantize(v)),
                    )
            })
            .collect();
        ports.include_values(node.unit, &mut node.values);
        // A retained selector may differ from its declaration's default.
        // Newly introduced fields must start in this instance's active mode.
        for &(i, _) in &ports.conditional {
            if use_default & (1 << i) != 0 {
                node.values[i] = ports.inputs[i].default;
            }
        }
        if node.project_variable.is_none() || source != old.source() {
            node.project_variable = None;
            node.source = Some(source.into());
        }
        node.ports = Some(ports);
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub fn connect(&mut self, from: usize, to: usize, input: usize) -> bool {
        self.connect_output(from, 0, to, input)
    }

    pub fn connect_output(&mut self, from: usize, output: usize, to: usize, input: usize) -> bool {
        let wire = Wire {
            from,
            output,
            to,
            input,
        };
        if self.ports(wire).is_none() || self.wires.contains(&wire) {
            return false;
        }
        self.wires.push(wire);
        true
    }

    fn validate(&self) -> Result<(), String> {
        if self.nodes.iter().any(|node| node.global) {
            // Validate scoped bindings even for standalone imports and group edits.
            self.graph().map(|_| ())
        } else {
            self.validate_layout()
        }
    }

    fn validate_layout(&self) -> Result<(), String> {
        let mut variables = None;
        let mut fx_ids = HashSet::new();
        for (i, node) in self.nodes.iter().enumerate() {
            if node.unit == Unit::TrackOutput && node.global {
                return Err("Track Output cannot be Global".into());
            }
            if matches!(node.unit, Unit::TrackInput | Unit::TrackOutput) {
                if node
                    .source
                    .as_ref()
                    .is_some_and(|s| *s != node.unit.source())
                {
                    return Err("Track signal ports use a fixed definition".into());
                }
            } else if node.signal.is_some() {
                return Err(format!("Invalid signal binding at node #{}", i + 1));
            }
            match (&node.fx_input, node.unit) {
                (None, Unit::FxStereo) if fx_ids.insert(0) => {}
                (Some(input), Unit::FxMono | Unit::FxStereo)
                    if input.mono == (node.unit == Unit::FxMono)
                        && input.id != 0
                        && fx_ids.insert(input.id)
                        && !input.name.trim().is_empty() => {}
                (Some(_), _) | (None, Unit::FxMono | Unit::FxStereo) => {
                    return Err(format!("Invalid FX input at node #{}", i + 1));
                }
                _ => {}
            }

            if let Some(name) = &node.project_variable {
                let names = match &variables {
                    Some(names) => names,
                    None => variables.insert(dsp::project_float_names(&self.project_code)?),
                };
                if !matches!(node.unit, Unit::Read | Unit::Accumulate)
                    || node.source.is_some()
                    || !names.contains(name)
                {
                    return Err(format!(
                        "Node #{} requires global float or accum float '{name}'",
                        i + 1
                    ));
                }
            }
            let inputs = node.inputs();
            if !node.x.is_finite()
                || !node.y.is_finite()
                || node.values.len() != inputs.len()
                || inputs.iter().zip(&node.values).any(|(input, v)| {
                    !input.min.is_finite()
                        || !input.max.is_finite()
                        || !node.unit.accepts_setting(input, *v)
                })
            {
                return Err(format!("Invalid {} node at index {i}", node.unit.title()));
            }
            if let Some(&mode) = node.values.get(Node::OSC_MODE) {
                node.check_setting(i, Node::OSC_MODE, mode)?;
            }
            let tags = &node.metadata.tags;
            if !tags.is_empty() && Metadata::parse_tags(&tags.join(","))? != *tags {
                return Err("Invalid node tags".into());
            }
        }
        let mut unique = HashSet::new();
        for &wire in &self.wires {
            if self.ports(wire).is_none() || !unique.insert(wire) {
                return Err(format!("Invalid or duplicate wire {wire:?}"));
            }
        }
        Ok(())
    }

    pub fn graph(&self) -> Result<Graph, String> {
        self.graph_in_scope(false)
    }

    pub(super) fn graph_for_fx(&self) -> Result<Graph, String> {
        self.graph_in_scope(true)
    }

    fn graph_in_scope(&self, fx: bool) -> Result<Graph, String> {
        self.validate_layout()?;
        let mut graph = Graph::default();
        let inputs = self.fx_inputs();
        for node in &self.nodes {
            let id = node.add_to_graph(&mut graph, &self.project_code, fx)?;
            if let Some(input) = &node.fx_input {
                let offset = fx_offset(&inputs, input.id).ok_or("Unknown FX input")?;
                graph.set_fx_input(id, offset, input.mono)?;
            }
            if node.global {
                graph.set_global(id, true)?;
            }
        }

        for &wire in &self.wires {
            let (output, input) = self.ports(wire).ok_or("Invalid wire")?;
            graph.connect(wire.from, output, wire.to, input)?;
        }
        Ok(graph)
    }

    pub fn build(&self, rate: u32) -> Result<Pool, String> {
        self.build_pools(rate, 1, PREVIEW_VOICES)?
            .pop()
            .ok_or("Missing preview pool".into())
    }

    pub(crate) fn editable_controls(&self) -> Vec<(usize, &str, f32)> {
        let mut controls = Vec::new();
        for (id, node) in self.nodes.iter().enumerate() {
            for (i, port) in node.inputs().iter().enumerate() {
                if !port.signal_only() {
                    controls.push((id, port.name.as_ref(), node.values[i]));
                }
            }
        }
        controls
    }

    pub(crate) fn build_fixed_stack(&self, rate: u32) -> Result<synthen::stack::Patch, String> {
        synthen::stack::Patch::compile_fixed_graph(self.graph()?, rate, &self.editable_controls())
    }

    pub(crate) fn build_stack(&self, rate: u32) -> Result<synthen::stack::Patch, String> {
        let mut patch = synthen::stack::Patch::compile_graph(self.graph()?, rate)?;
        for (node, name, value) in self.editable_controls() {
            patch.set_default(node, name, value)?;
        }
        Ok(patch)
    }

    pub(super) fn build_lanes(&self, rate: u32, count: usize) -> Result<Vec<Voice>, String> {
        let patch = self.graph_for_fx()?.compile_for_editor(rate, 16)?;
        let controls = self.editable_controls();
        (0..count)
            .map(|_| {
                let mut voice = patch.voice();
                for &(id, name, value) in &controls {
                    voice.set_input(id, name, value)?;
                }
                Ok(voice)
            })
            .collect()
    }

    pub(super) fn build_pools(
        &self,
        rate: u32,
        count: usize,
        voices: usize,
    ) -> Result<Vec<Pool>, String> {
        let patch = self.graph()?.compile_for_editor(rate, voices)?;
        let controls = self.editable_controls();
        (0..count)
            .map(|_| {
                let mut pool = Pool::new(&patch, voices).ok_or("Invalid voice capacity")?;
                for &(id, name, value) in &controls {
                    pool.set_input(id, name, value)?;
                }
                Ok(pool)
            })
            .collect()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(&Document {
            version: VERSION,
            patch: self,
        })
        .map_err(|e| e.to_string())?;
        Self::write_document(path, &bytes)
    }

    pub(super) fn write_document(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        file.write_all(bytes)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        file.persist(path).map_err(|e| e.error.to_string())?;
        Ok(())
    }

    #[cfg(test)]
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_in(path, Default::default())
    }

    pub(super) fn load_in(path: &Path, project_code: std::sync::Arc<str>) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let doc: Document<Self> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if !matches!(doc.version, 1 | VERSION) {
            return Err(format!("Unsupported patch version {}", doc.version));
        }
        let mut model = doc.patch;
        model.project_code = project_code;
        model.restore_version(doc.version == 1)
    }

    #[cfg(test)]
    fn restore(self) -> Result<Self, String> {
        self.restore_version(false)
    }

    pub(super) fn restore_version(mut self, legacy: bool) -> Result<Self, String> {
        self.upgrade_envelopes();
        self.upgrade_synth_nodes();
        self.upgrade_divisions()?;
        let mut depths = Vec::new();
        for (index, node) in self.nodes.iter_mut().enumerate() {
            let mods = if legacy {
                legacy::upgrade_ports(node)?
            } else {
                Vec::new()
            };
            // Match the project layout before comparing or installing the graph.
            if let Some(input) = &mut node.fx_input {
                input.name = input.name.trim().to_owned();
            }
            if matches!(node.unit, Unit::Read | Unit::Accumulate)
                && node.project_variable.is_none()
                && node.source.is_none()
            {
                return Err(format!(
                    "Missing project variable for {}",
                    node.unit.title()
                ));
            }
            let bound = node.project_variable.as_ref().map(|_| node.source());
            node.ports = Ports::for_node(
                &self.project_code,
                node.unit,
                bound.as_deref().or(node.source.as_deref()),
            )?;
            if node.unit == Unit::Oscillator && node.source.is_none() && node.values.len() == 8 {
                let defaults: Vec<_> = node.inputs()[8..].iter().map(|p| p.default).collect();
                node.values.extend(defaults);
            }
            for name in mods {
                depths.push(legacy::take_depth(index, node, &name)?);
            }
            if node.type_name.is_none()
                && let Some(src) = &node.source
            {
                node.type_name = dsp::compile_project(&self.project_code, src)
                    .map_err(|e| e.to_string())?
                    .label;
            }
            if let Some(ports) = &mut node.ports {
                ports.include_values(node.unit, &mut node.values);
            }
        }
        self.validate()?;
        if !depths.is_empty() {
            self.add_depth_nodes(depths)?;
            self.validate()?;
        }
        Ok(self)
    }
}

#[cfg(test)]
mod factory_bank;

// SPEC.md §31 – Tillfälligt borttaget demomaterial
#[cfg(test)]
fn demo_patch(relative: &str) -> Model {
    let root = std::env::var_os("SYNTHEN_DEMO_DIR")
        .filter(|s| !s.is_empty())
        .expect("Set SYNTHEN_DEMO_DIR to the archived demos directory");
    let path = Path::new(&root).join(relative);
    Model::load(&path).unwrap_or_else(|e| panic!("SYNTHEN_DEMO_DIR: {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use synthen::live::Event;

    // SPEC.md §77.2 – Linjer och modulation, §78.1 – Tid och tonhöjd
    #[test]
    fn delay_exposes_seven_cables_and_nine_typed_controls() {
        use dsp::Storage::{F32, U8, U16};
        let mut m = Model::default();
        let id = m.add(Unit::Delay, 0., 0.);
        let node = &m.nodes[id];
        let inputs = node.inputs();
        assert_eq!(inputs.len(), 16);
        assert_eq!(inputs[7].name, "mode");
        assert_eq!(inputs[8].name, "time");
        assert_eq!(inputs.iter().filter(|p| p.signal_only()).count(), 7);
        for (name, storage, min, max, default) in [
            ("mode", U8, 0., 2., 0.),
            ("time", U16, 1., 1000., 250.),
            ("count", U8, 1., 8., 1.),
            ("pregain", F32, 0., 1., 0.5),
            ("dry", F32, 0., 1., 1.),
            ("feedback", F32, -1., 1., 0.625),
            ("damp", F32, 0., 1., 0.375),
            ("rate", F32, 0., 1., 0.),
            ("depth", F32, 0., 1., 0.),
        ] {
            let i = inputs.iter().position(|p| p.name == name).unwrap();
            let control = inputs[i].control.as_ref().unwrap();
            assert_eq!(control.storage().unwrap(), storage);
            assert_eq!(control.range(), (min, max));
            assert_eq!(node.values[i], default);
            if storage == F32 && name != "dry" {
                let port = format!("{name}mod");
                assert!(inputs.iter().any(|p| p.name == port && p.signal_only()));
            }
        }
        for (i, name) in ["l", "r"].iter().enumerate() {
            assert_eq!(inputs[i].name, *name);
            assert!(node.connectable(i));
        }
        let source = node.source();
        let custom = m.add(Unit::Code, 0., 0.);
        m.set_code(custom, &source).unwrap();
        assert_eq!(m.nodes[custom].inputs(), m.nodes[id].inputs());
    }

    // SPEC.md §112 – Publicerade styrsignaler och Track Input
    #[test]
    fn track_output_names_and_connections_survive_round_trip() {
        let mut model = Model::new_value().unwrap();
        assert_eq!(model.nodes.len(), 1);
        for (slot, title) in [(2, "Cutoff"), (7, "Amount")] {
            let id = model.add(Unit::TrackOutput, 120., slot as f32);
            model.nodes[id].signal = Some(slot);
            model.nodes[id].signal_name = Some(title.into());
            assert!(model.connect(0, id, 0));
        }
        let json = serde_json::to_string(&model).unwrap();
        let mut loaded = serde_json::from_str::<Model>(&json)
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(loaded.wires, model.wires);
        assert_eq!(loaded.nodes[1].display_title(), "Cutoff");
        loaded.nodes[1].signal_name = Some("Filter".into());
        assert_eq!(loaded.nodes[1].display_title(), "Filter");
        assert_eq!(loaded.nodes[1].signal, Some(2));
        assert_eq!(loaded.nodes[2].signal, Some(7));
        loaded.graph().unwrap();
        loaded.nodes[1].global = true;
        assert!(loaded.graph().is_err());
    }

    // SPEC.md §112 – Publicerade styrsignaler och Track Input
    #[test]
    fn unbound_track_input_is_silent_and_can_be_rebound_in_fx() {
        let mut model = Model::new_fx().unwrap();
        let id = model.add(Unit::TrackInput, 0., 0.);
        assert!(model.connect(id, 1, 0));
        let mut voice = model
            .graph_for_fx()
            .unwrap()
            .compile(48000)
            .unwrap()
            .voice();
        voice.process(&mut Default::default());
        assert_eq!(voice.output(id, "port"), Some(0.));
        model.nodes[id].signal = Some(7);
        model.graph_for_fx().unwrap().validate_fx().unwrap();
    }

    // SPEC.md §111 – Note Track och Value Track
    #[test]
    fn value_template_exposes_a_normalized_control() {
        let model = Model::new_value().unwrap();
        model.validate_track(true).unwrap();
        assert!(model.validate_track(false).is_err());
        assert!(model.graph_for_fx().unwrap().validate_fx().is_err());
        let mut voice = model.graph().unwrap().compile(48000).unwrap().voice();
        let mut f = synthen::vm::Frame {
            velocity: 0.5,
            ..Default::default()
        };
        voice.process(&mut f);
        assert_eq!(voice.output(0, "value"), Some(0.5));
        assert!(Model::default().validate_track(true).is_err());
    }

    // SPEC.md §109 – Skrivskyddade DSP-variabler
    #[test]
    fn fx_delay_uses_key_without_exposing_voice_inputs_to_custom_code() {
        let mut m = Model::default();
        m.nodes.clear();
        m.wires.clear();
        let id = m.add(Unit::Delay, 0., 0.);
        assert!(!m.nodes[id].global);
        assert!(m.nodes[id].source().contains("$note"));
        m.graph_for_fx().unwrap().validate_fx().unwrap();
        assert!(m.nodes[id].scope_definition("", true).unwrap().is_some());
        assert!(m.nodes[id].scope_definition("", false).unwrap().is_none());

        m.set_code(id, "out value; value = $note;").unwrap();
        assert!(
            m.graph_for_fx()
                .and_then(|graph| graph.validate_fx())
                .is_err()
        );
    }

    // SPEC.md §78.1 – Tid och tonhöjd, §78.3 – Verifiering
    #[test]
    fn global_delay_uses_key_even_with_an_active_voice_after_rename_and_reload() {
        let mut m = Model::default();
        let source = m.add(Unit::Code, 0., 0.);
        m.set_code(
            source,
            "out impulse; float sent; impulse = 1 - sent; sent = 1;",
        )
        .unwrap();
        m.nodes[source].global = true;
        let id = m.add(Unit::Delay, 0., 0.);
        m.nodes[id].global = true;
        let named = dsp::with_label(&m.nodes[id].source(), "Echo").unwrap();
        m.set_code(id, &named).unwrap();
        m.nodes[id] = m.nodes[id].mode_change(7, 2.).unwrap();
        m.nodes[id].values[8] = 70.;
        let dry = m.nodes[id]
            .inputs()
            .iter()
            .position(|p| p.name == "dry")
            .unwrap();
        m.nodes[id].values[dry] = 0.;
        assert!(m.connect(source, id, 0));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("echo.json");
        m.save(&path).unwrap();
        let m = Model::load(&path).unwrap();
        assert_eq!(m.nodes[id].source(), named);
        assert!(!m.nodes[id].global_osc());
        let mut voice = m.build_lanes(44000, 1).unwrap().pop().unwrap();
        let mut frame = synthen::vm::Frame {
            note: 82,
            gate: true,
            ..Default::default()
        };
        // Key 70 on its own means 880 Hz, or 50 samples at 44 kHz.
        for i in 0..=50 {
            voice.process(&mut frame);
            assert_eq!(
                voice.output(id, "left"),
                Some(if i == 50 { 0.25 } else { 0. }),
                "sample {i}"
            );
            assert_eq!(voice.output(id, "right"), Some(0.));
        }
        assert!(m.graph().is_ok());
        let mut edited = m;
        assert!(
            edited
                .set_code(id, "nin note; in l; out left; left = l * note;")
                .is_err()
        );
    }

    // SPEC.md §10 – Exempel på fysisk modellering
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR"]
    fn string_loop_includes_the_voice_tap_and_filter_delay() {
        let string = demo_patch("Resonant-String.json");
        let body = demo_patch("Wood-Body.json");
        let mut vm = string.build(48000).unwrap();
        let mut random = synthen::random::PlayerState::new(1);
        let patch = string.build_fixed_stack(48000).unwrap();
        let mut stack = Pool::from_stack_with_seed(&patch, 16, 1).unwrap();
        let mut resonator = body.build_lanes(48000, 1).unwrap().pop().unwrap();
        let on = Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        };
        vm.event(on);
        stack.event(on);
        let mut last = [0.; 2];
        let mut samples = vec![];
        for _ in 0..4096 {
            vm.set_last_fx(last);
            stack.set_last_fx(last);
            let audio = vm.sample_with_random(&mut random);
            for (a, b) in audio.into_iter().zip(stack.sample()) {
                assert!(a.is_finite() && (a - b).abs() < 1e-5);
            }
            samples.push(audio[0]);
            last = resonator
                .process(&mut synthen::vm::Frame {
                    audio,
                    gate: true,
                    ..Default::default()
                })
                .audio;
        }
        // A4 at 48 kHz has a period of 109.09 samples.
        let correlation = |lag: usize| {
            (512..3900)
                .map(|i| samples[i] * samples[i + lag])
                .sum::<f32>()
        };
        let best = (100..120)
            .max_by(|&a, &b| correlation(a).total_cmp(&correlation(b)))
            .unwrap();
        assert_eq!(best, 109);
        assert!(correlation(best) > 0.01);
    }

    // SPEC.md §10 – Voice och Global, §5 – Oscillator och kompakt ADSR
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR"]
    fn shared_pwm_matches_fixed_stack_through_staggered_chord() {
        let m = demo_patch("Shared-Pulse.json");
        let mut vm = m.build(48000).unwrap();
        let patch = m.build_fixed_stack(48000).unwrap();
        assert!(patch.has_globals());
        let mut stack = Pool::from_stack(&patch, 16).unwrap();
        let mut audible = false;
        for i in 0..8192 {
            if let Some(key) = [35, 2029, 5041].iter().position(|&n| n == i) {
                let on = Event::On {
                    key: key as u16,
                    note: [49, 53, 56][key],
                    velocity: 100,
                };
                vm.event(on);
                stack.event(on);
            }
            let frame = vm.sample();
            assert_eq!(frame, stack.sample(), "sample {i}");
            audible |= frame[0] != 0.;
        }
        assert!(audible);
    }

    // SPEC.md §38.1 – FX-fliken och startgrafen
    #[test]
    fn new_fx_passes_stereo_directly() {
        let m = Model::new_fx().unwrap();
        let mut frame = synthen::vm::Frame {
            audio: [0.5, -0.75],
            gate: true,
            velocity: 1.,
            ..Default::default()
        };
        assert_eq!(m.nodes.len(), 2);
        assert_eq!(m.nodes[0].unit, Unit::FxStereo);
        assert!(m.nodes[0].fx_input.is_none());
        assert_eq!(m.nodes[0].type_title(), "Stereo In");
        assert_eq!(m.nodes[1].unit, Unit::AudioOutput);
        assert_eq!(m.wires.len(), 2);
        let mut voice = m.build_lanes(48000, 1).unwrap().pop().unwrap();
        assert_eq!(voice.process(&mut frame).audio, frame.audio);
    }

    // SPEC.md §80 – Gemensam Stereo In, §38.3 – Ljudväg och export
    #[test]
    fn stereo_in_restores_the_default_without_reassigning_named_inputs() {
        let mut m = Model::new_fx().unwrap();
        m.remove(0);
        let mono = m.add(Unit::FxMono, 0., 0.);
        assert!(m.nodes[mono].fx_input.as_ref().unwrap().mono);
        let default = m.add(Unit::FxStereo, 0., 0.);
        assert!(m.nodes[default].fx_input.is_none());
        let extra = m.add(Unit::FxStereo, 0., 0.);
        m.nodes[extra].fx_input.as_mut().unwrap().name = "Drums".into();
        let inputs = m.fx_inputs();
        assert_eq!(inputs.len(), 2);
        for channel in 0..2 {
            assert!(m.connect_output(extra, channel, 0, channel));
        }
        m.remove(default);
        assert_eq!(m.fx_inputs(), inputs);
        let restored = m.add(Unit::FxStereo, 0., 0.);
        assert!(m.nodes[restored].fx_input.is_none());
        assert_eq!(m.fx_inputs(), inputs);
        for channel in 0..2 {
            assert!(m.connect_output(restored, channel, 0, channel));
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fx.json");
        m.save(&path).unwrap();
        let loaded = Model::load(&path).unwrap();
        assert_eq!(loaded, m);
        let mut voice = loaded.build_lanes(48000, 1).unwrap().pop().unwrap();
        let mut state = synthen::random::PlayerState::new(1);
        state.set_fx_words(&[0.5, -0.75, 1., -0.125, 0.25]);
        let mut frame = synthen::vm::Frame {
            audio: [0.5, -0.75],
            ..Default::default()
        };
        assert_eq!(
            voice.process_with_random(&mut frame, &mut state).audio,
            [0.375, -0.5]
        );
    }

    // SPEC.md §80 – Gemensam Stereo In
    #[test]
    fn loading_rejects_two_default_stereo_inputs() {
        let mut m = Model::new_fx().unwrap();
        let extra = m.add(Unit::FxStereo, 0., 0.);
        m.nodes[extra].fx_input = None;
        assert!(m.restore().unwrap_err().contains("Invalid FX input"));
    }

    // SPEC.md §38.2 – Spårbindningar
    #[test]
    fn named_fx_inputs_keep_id_width_and_wiring_across_moves_and_save() {
        let mut m = Model::new_fx().unwrap();
        let mono = m.add(Unit::FxMono, 10., 10.);
        let stereo = m.add(Unit::FxStereo, 20., 10.);
        assert_eq!(m.nodes[mono].output_count(), 1);
        assert_eq!(m.nodes[stereo].output_count(), 2);
        let inputs = m.fx_inputs();
        assert_eq!(inputs.len(), 2);
        assert!(inputs[0].mono && !inputs[1].mono);
        assert_ne!(inputs[0].id, inputs[1].id);
        m.nodes[mono].x = 240.;
        m.nodes.swap(mono, stereo);
        assert!(m.connect(stereo, 1, 1));
        assert_eq!(m.fx_inputs(), inputs);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fx.json");
        m.save(&path).unwrap();
        let restored = Model::load(&path).unwrap();
        assert_eq!(restored, m);
        restored.graph().unwrap();
    }

    // SPEC.md §37.4 – Signalingångar med konstant standardvärde
    #[test]
    fn signal_default_survives_reload_and_last_disconnect() {
        let mut m = Model::new_fx().unwrap();
        m.wires.clear();
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(id, r#"in bias "Bias" = -0.25; out x; x=bias;"#)
            .unwrap();
        assert!(m.nodes[id].inputs()[0].signal_only());
        assert_eq!(m.nodes[id].inputs()[0].label(), "Bias");
        assert!(m.connect(id, 1, 0));
        assert!(m.connect_output(0, 0, id, 0));
        assert!(m.connect_output(0, 1, id, 0));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("signal.json");
        m.save(&path).unwrap();
        let mut m = Model::load(&path).unwrap();
        for left in [0., 0.5, -0.25] {
            let mut frame = synthen::vm::Frame {
                audio: [0.5, -0.5],
                ..Default::default()
            };
            let mut lane = m.build_lanes(48000, 1).unwrap().pop().unwrap();
            assert_eq!(lane.process(&mut frame).audio, [left, 0.]);
            assert_eq!(
                m.build_stack(48000).unwrap().voice().process(&mut frame),
                [left, 0.]
            );
            m.wires.pop();
        }
    }

    // SPEC.md §32 – Visningsnamn för DSP-portar
    #[test]
    fn port_labels_leave_identifiers_connections_and_sound_intact() {
        let mut m = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let src = m.add(Unit::FxStereo, 0., 0.);
        let fx = m.add(Unit::Code, 300., 0.);
        let dst = m.add(Unit::AudioOutput, 600., 0.);
        let plain = "in drySignal; in driveMod; out wetSignal; wetSignal=drySignal+driveMod;";
        m.set_code(fx, plain).unwrap();
        assert!(m.connect_output(src, 0, fx, 0));
        assert!(m.connect_output(src, 1, fx, 1));
        assert!(m.connect(fx, dst, 0));
        let wires = m.wires.clone();
        let labeled = r#"in drySignal "Dry sound"; in driveMod "Driver"; out wetSignal "Wet sound"; wetSignal=drySignal+driveMod;"#;
        for (code, labels) in [
            (labeled, ["Dry sound", "Driver", "Wet sound"]),
            (plain, ["drySignal", "driveMod", "wetSignal"]),
        ] {
            m.set_code(fx, code).unwrap();
            let node = &m.nodes[fx];
            assert_eq!(node.inputs()[0].label(), labels[0]);
            assert_eq!(node.inputs()[1].label(), labels[1]);
            assert_eq!(node.output_label(0), Some(labels[2]));
            assert_eq!(node.inputs()[0].name, "drySignal");
            assert_eq!(node.inputs()[1].name, "driveMod");
            assert_eq!(node.output_at(0), Some("wetSignal"));
            assert_eq!(m.wires, wires);
            let mut frame = synthen::vm::Frame {
                audio: [0.25, 0.5],
                ..Default::default()
            };
            let mut lane = m.build_lanes(48000, 1).unwrap().pop().unwrap();
            assert_eq!(lane.process(&mut frame).audio, [0.75, 0.]);
        }
    }

    // SPEC.md §8 – Verifieringsfall för första prototypen, §5 – Redigering av kodnoder
    #[test]
    fn stereo_connections_follow_output_names_across_edits_and_reload() {
        let check = |m: &Model, expected| {
            let mut frame = synthen::vm::Frame {
                audio: [0.25, -0.5],
                ..Default::default()
            };
            let mut lane = m.build_lanes(48000, 1).unwrap().pop().unwrap();
            assert_eq!(lane.process(&mut frame).audio, expected);
            assert_eq!(
                m.build_stack(48000).unwrap().voice().process(&mut frame),
                expected
            );
        };
        let mut m = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let source = m.add(Unit::FxStereo, 0., 0.);
        let target = m.add(Unit::AudioOutput, 320., 0.);
        assert_eq!(m.nodes[source].output_count(), 2);
        assert!(!m.connect_output(source, 2, target, 0));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stereo.json");
        for (swap, expected) in [(0, [0.25, -0.5]), (1, [-0.5, 0.25])] {
            let mut patch = m.clone();
            for i in 0..2 {
                assert!(patch.connect_output(source, i, target, i ^ swap));
                assert!(!patch.connect_output(source, i, target, i ^ swap));
            }
            check(&patch, expected);
            let before = patch.clone();
            assert!(patch.set_code(source, "out left;").is_err());
            assert_eq!(patch, before);
            patch
                .set_code(source, "audioin l,r; out right; out left; right=r; left=l;")
                .unwrap();
            assert_eq!(patch.nodes[source].output_at(0), Some("right"));
            check(&patch, expected);
            patch.save(&path).unwrap();
            let restored = Model::load(&path).unwrap();
            assert_eq!(patch, restored);
            check(&restored, expected);
        }
    }

    // SPEC.md §5 – Visuell patchning, Redigering av kodnoder
    #[test]
    fn distinct_outputs_can_share_a_destination_and_drop_an_unconnected_sibling() {
        let mut m = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let source = m.add(Unit::Code, 0., 0.);
        let target = m.add(Unit::AudioOutput, 320., 0.);
        m.set_code(source, "out a; out b; out c; a=0.25; b=0.5; c=-0.75;")
            .unwrap();
        assert!(m.connect_output(source, 0, target, 0));
        assert!(m.connect_output(source, 2, target, 0));
        assert!(m.connect_output(source, 2, target, 1));
        m.set_code(source, "out c; out a; a=0.25; c=-0.75;")
            .unwrap();
        assert_eq!(play(&m).sample(), [-0.5, -0.75]);
    }

    // SPEC.md §5 – Stereonoder för effect lanes, Moduler
    #[test]
    fn legacy_mono_wires_default_to_first_output_and_missing_ports_are_rejected() {
        let m = Model::default();
        let mut json = serde_json::to_value(&m).unwrap();
        for w in json["wires"].as_array_mut().unwrap() {
            w.as_object_mut().unwrap().remove("output");
        }
        let restored = serde_json::from_value::<Model>(json.clone())
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(m, restored);
        assert_eq!(play(&m).sample(), play(&restored).sample());
        json["wires"][0]["output"] = 1.into();
        assert!(
            serde_json::from_value::<Model>(json)
                .unwrap()
                .restore()
                .is_err()
        );
    }

    // SPEC.md §5 – Visuell patchning, Redigering av kodnoder
    #[test]
    fn self_feedback_keeps_both_named_ends_after_a_reorder() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(id, "in x; in y; out a; out b; b=x+1;").unwrap();
        assert!(m.connect_output(id, 1, id, 0));
        let original = m.clone();
        assert!(m.set_code(id, "in y; out b; out a;").is_err());
        assert_eq!(m, original);
        m.set_code(id, "in y; in x; out b; out a; b=x+1;").unwrap();
        let wire = m.wires.last().unwrap();
        assert_eq!((wire.output, wire.input), (0, 1));
        let mut voice = m.graph().unwrap().compile(48000).unwrap().voice();
        for expected in [1., 2., 3.] {
            voice.process(&mut Default::default());
            assert_eq!(voice.output(id, "b"), Some(expected));
        }
    }

    // SPEC.md §4 – Effect lanes och sends, §5 – Visuell patchning
    #[test]
    fn lanes_share_controls_but_keep_independent_state_and_respect_cables() {
        let mut m = Model::new_fx().unwrap();
        m.wires.clear();
        let gain = m.add(Unit::Code, 200., 0.);
        m.set_code(
            gain,
            "param level = 1; in l; in r; out left; out right; left=l*level; right=r*level;",
        )
        .unwrap();
        for channel in 0..2 {
            assert!(m.connect_output(0, channel, gain, channel + 1));
            assert!(m.connect_output(gain, channel, 1, channel));
        }
        let source = m.add(Unit::Code, 0., 0.);
        m.set_code(source, "param step = 0.1; out count; count += step;")
            .unwrap();
        m.nodes[source].values[0] = 0.25;
        assert!(!m.connect(source, gain, 0));
        m.set_code(
            gain,
            "in level; in l; in r; out left; out right; left=l*level; right=r*level;",
        )
        .unwrap();
        assert!(m.connect(source, gain, 0));
        let mut voices = m.build_lanes(48000, 2).unwrap();
        let mut frame = synthen::vm::Frame {
            audio: [1., -1.],
            gate: true,
            velocity: 1.,
            ..Default::default()
        };
        assert_eq!(voices[0].process(&mut frame).audio, [0.25, -0.25]);
        assert_eq!(voices[0].process(&mut frame).audio, [0.5, -0.5]);
        assert_eq!(voices[1].process(&mut frame).audio, [0.25, -0.25]);
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn code_edits_follow_port_names_and_survive_save() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(
            id,
            "in signal; param x = 2; param y = 0.5; out z; z = signal + x + y;",
        )
        .unwrap();
        m.nodes[id].values[1] = 1.5;
        assert!(m.connect(0, id, 0));
        assert!(m.connect(id, 3, 0));
        let source = "param x; param y = -2; in signal; out z; z = signal * x + y;";
        m.set_code(id, source).unwrap();
        assert_eq!(m.nodes[id].values, [1.5, -2., 0.]);
        assert!(m.wires.contains(&Wire {
            from: 0,
            output: 0,
            to: id,
            input: 2
        }));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.json");
        m.save(&path).unwrap();
        let restored = Model::load(&path).unwrap();
        assert_eq!(restored, m);
        assert_eq!(restored.nodes[id].source(), source);
        assert_eq!(play(&restored).sample(), play(&m).sample());
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn broken_code_and_lost_connections_leave_patch_intact() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(id, "in a; in b; out y; y = a + b;").unwrap();
        assert!(m.connect(0, id, 0));
        assert!(m.connect(id, 3, 0));
        let before = m.clone();
        for bad in [
            "in a; in b; out y; y = ;",
            "in b; out y;",
            "in a; in b; out z;",
            "in a; in b; in c; in d; in e; in f; in g; in h; in i; out y;",
        ] {
            assert!(m.set_code(id, bad).is_err(), "{bad}");
            assert_eq!(m, before);
        }
    }

    // SPEC.md §5 – Redigering av kodnoder, §6 – Referens-VM
    #[test]
    fn implicit_stereo_is_independent_of_visible_ports() {
        let mut m = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(id, "audioout l, r; l = 0.5; r = -0.5;").unwrap();
        assert!(m.nodes[id].inputs().is_empty());
        assert_eq!(m.nodes[id].output_count(), 0);
        assert_eq!(play(&m).sample(), [0.5, -0.5]);
    }

    // SPEC.md §5 – Redigering av kodnoder, §6 – Referens-VM
    #[test]
    fn dsp_help_examples_build_and_envelope_matches_factory() {
        let manual = include_str!("../../docs/dsp.md").replace("\r\n", "\n");
        let mut compared = false;
        for topic in manual.split("\n## ").skip(1) {
            for block in topic.split("~~~rust\n").skip(1) {
                let (code, _) = block.split_once("\n~~~").unwrap();
                let mut m = Model::default();
                let id = m.add(Unit::Code, 0., 0.);
                m.set_code(id, code)
                    .unwrap_or_else(|e| panic!("{code}\n{e}"));
                m.build(48000).unwrap();
                if topic.starts_with("Envelope\n") {
                    let mut reference = play(&Model::default());
                    let env = m
                        .nodes
                        .iter()
                        .position(|n| n.unit == Unit::Envelope)
                        .unwrap();
                    m.nodes.swap(env, id);
                    m.nodes.pop();
                    let mut example = play(&m);
                    for i in 0..14000 {
                        if i == 960 {
                            reference.event(Event::Off { key: 1 });
                            example.event(Event::Off { key: 1 });
                        }
                        assert_eq!(example.sample(), reference.sample());
                        assert_eq!(example.active(), reference.active());
                    }
                    assert_eq!(example.active(), 0);
                    compared = true;
                }
            }
        }
        assert!(compared);
    }

    // SPEC.md §79.1 – Deklaration och värden, §5 – Oscillator och kompakt ADSR
    #[test]
    fn presets_respect_implicit_factory_limits_before_installation() {
        let mut m = Model::default();
        let before = m.clone();
        for source in [
            r#"param semitones = 0; preset "X" { semitones = 0.5; } out value;"#,
            r#"param ratio = 1; preset "X" { ratio = 32; } out value;"#,
            r#"param u8 a; in signal; param ratio = 1; preset "X" {} preset "Y" { ratio = 32; } out value;"#,
        ] {
            let error = m.set_code(0, source).unwrap_err();
            assert!(error.contains("preset"), "{error}");
            assert_eq!(m, before);
        }
        m.set_code(0, r#"param u8 a; in signal; param ratio = 1; preset "X" { a = 32; ratio = 16; } out value;"#).unwrap();
        assert_eq!(m.nodes[0].presets()[0].values, [32., 16.]);
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn factory_control_limits_survive_edits_and_restore() {
        let mut m = Model::default();
        for code in [
            "param ratio = 32; out value;",
            "param semitones = 48; out value;",
            "param semitones = 0.5; out value;",
        ] {
            assert!(m.set_code(0, code).is_err());
        }
        m.set_code(0, "param ratio = 1; out value; value = ratio;")
            .unwrap();
        let mut fractional = Model::default();
        fractional.nodes[0].values[4] = 0.5;
        assert!(fractional.restore().is_err());
        m.nodes[0].values[0] = 32.;
        assert!(m.restore().is_err());
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn factory_sources_edit_locally_and_reload_with_controls() {
        let mut m = Model::default();
        for unit in factory_units() {
            let id = m.add(unit, 0., 0.);
            let original = m.nodes[id].source();
            let code = format!("float extra;\n{original}\nextra = 1;");
            let expected = m.nodes[id].inputs().to_vec();
            m.set_code(id, &code).unwrap();
            assert_eq!(m.nodes[id].source(), code);
            assert_eq!(m.nodes[id].inputs(), expected);
        }
        assert_eq!(m.nodes[1].source(), Unit::Envelope.source());
        for i in [0, 1, 2, 4, 5, 6] {
            assert!(!m.connect(1, 0, i));
        }
        assert!(m.connect(1, 0, 3));
        assert!(m.connect(1, 0, 7));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.json");
        m.save(&path).unwrap();
        let restored = Model::load(&path).unwrap();
        assert_eq!(restored, m);
        restored.build(48000).unwrap();
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    // SPEC.md §6 – DSP-språk
    #[test]
    fn ratio_tuning_and_phase_modulation_do_not_accumulate_modulation() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Oscillator.source()).unwrap();
        let source = g.add("audioin a,b; out x; out y; x=a; y=b;").unwrap();
        g.connect(source, "x", id, "phasemod").unwrap();
        g.connect(source, "y", id, "ratiomod").unwrap();
        let mut v = g.compile(48000).unwrap().voice_with_seed(1);
        let mut f = synthen::vm::Frame {
            gate: true,
            trigger: false,
            note: 58,
            ..Default::default()
        };
        for (port, value) in [
            ("wave", 1.),
            ("ratio", 2. / 16.),
            ("semitones", -12.),
            ("cents", 50.),
        ] {
            v.set_input(id, port, value).unwrap();
        }
        let step = 440. * 2f32.powf(0.5 / 12.) / 48000.;
        let mut accumulated = 0.;
        for (pm, octaves) in [(-0.25, 0f32), (0., 1.), (1., -1.), (0., 0.)] {
            f.audio = [pm, octaves];
            v.process(&mut f);
            accumulated += step * octaves.exp2();
            let phase = (accumulated + pm).rem_euclid(1.);
            assert!((v.output(id, "value").unwrap() - (2. * phase - 1.)).abs() < 1e-6);
        }
        v.set_input(id, "ratio", 0.).unwrap();
        v.set_input(id, "offset", 0.5).unwrap();
        let mut starts = Vec::new();
        // Signed upper words of the first eight draws from seed 1.
        for word in [
            16_662, -14_348, -23_983, 16_832, 6_852, 4_548, -21_302, 24_259,
        ] {
            f.trigger = true;
            v.process(&mut f);
            let sample = v.output(id, "value").unwrap();
            let phase = (0.5 * (word as f32 / 32_768.0)).rem_euclid(1.);
            assert!((sample - (2. * phase - 1.)).abs() < 1e-6);
            starts.push(sample);
            v.process(&mut f);
            assert_eq!(v.output(id, "value"), Some(sample));
        }
        assert!(starts.windows(2).any(|p| p[0] != p[1]));
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn factory_port_layout_and_signals_survive_reload_without_edit() {
        let mut m = Model::default();
        let svf = m.add(Unit::Filter, 0., 0.);
        assert_eq!(
            m.nodes[0].values,
            [1. / 16., 1., 0., 0., 0., 0., 0., 0., 0., 4., 0.5, 0., 0.]
        );
        assert_eq!(m.nodes[svf].values, [0., 2400., 0.09375, 0., 0., 0.]);
        assert_eq!(m.nodes[svf].inputs()[2].label(), "Resonance");
        for (node, cable_ports) in [(0, &[3, 7, 11][..]), (svf, &[0, 4, 5][..])] {
            for i in 0..m.nodes[node].values.len() {
                assert_eq!(m.nodes[node].connectable(i), cable_ports.contains(&i));
            }
            for &port in cable_ports {
                assert!(m.nodes[node].inputs()[port].signal_only());
                assert!(m.connect(1, node, port));
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("factory.json");
        m.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), m);
        for (node, count) in [(0, 7), (svf, 4)] {
            let mut invalid = m.clone();
            invalid.wires.clear();
            invalid.nodes[node].values.truncate(count);
            assert!(invalid.restore().is_err());
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn svf_modulation_matches_one_octave_and_24_resonance_steps() {
        let mut graph = Graph::default();
        let id = graph.add(&Unit::Filter.source()).unwrap();
        let audio = graph.add(&Unit::FxStereo.source()).unwrap();
        graph.connect(audio, "left", id, "signal").unwrap();
        let lfo = graph
            .add("param f; param r; out x; out y; x=f; y=r;")
            .unwrap();
        graph.connect(lfo, "x", id, "fm").unwrap();
        graph.connect(lfo, "y", id, "rm").unwrap();
        let patch = graph.compile(48000).unwrap();
        let mut reference = patch.voice();
        let mut shifted = patch.voice();
        shifted.set_input(lfo, "f", -0.25).unwrap();
        shifted.set_input(lfo, "r", 0.1875).unwrap();
        reference.set_input(id, "cutoff", 1200.).unwrap();
        reference.set_input(id, "q", 0.09375 + 24. / 128.).unwrap();
        for i in 0..256 {
            for v in [&mut shifted, &mut reference] {
                v.process(&mut synthen::vm::Frame {
                    audio: [if i == 0 { 1. } else { 0. }, 0.],
                    ..Default::default()
                });
            }
            assert_eq!(reference.output(id, "value"), shifted.output(id, "value"));
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn svf_modes_share_integrators_and_notch_sums_low_and_high() {
        let mut graph = Graph::default();
        let id = graph.add(&Unit::Filter.source()).unwrap();
        let audio = graph.add(&Unit::FxStereo.source()).unwrap();
        graph.connect(audio, "left", id, "signal").unwrap();
        let source = graph.add("out x; x=0.5;").unwrap();
        graph.connect(source, "x", id, "rm").unwrap();
        let patch = graph.compile(32000).unwrap();
        let mut voices = [0., 1., 2., 3., 0.].map(|mode| {
            let mut voice = patch.voice();
            voice.set_input(id, "mode", mode).unwrap();
            voice.set_input(id, "cutoff", 20000.).unwrap();
            voice.set_input(id, "q", 0.75).unwrap();
            voice
        });
        for i in 0..1024 {
            let mode = i % 4;
            voices[4].set_input(id, "mode", mode as f32).unwrap();
            let [lp, hp, bp, notch, selected] = voices.each_mut().map(|v| {
                v.process(&mut synthen::vm::Frame {
                    audio: [if i == 0 { 1. } else { 0. }, 0.],
                    ..Default::default()
                });
                v.output(id, "value").unwrap()
            });
            assert_eq!(selected, [lp, hp, bp, notch][mode]);
            assert!((notch - lp - hp).abs() < 1e-5);
            assert!((lp + hp + bp / 20. - if i == 0 { 1. } else { 0. }).abs() < 1e-4);
            if i == 0 {
                assert!(lp > 0.9 && hp > 0. && bp > 0.);
            }
        }
    }

    // SPEC.md §115 – Floatfas i hela DSP-språket
    #[test]
    fn fm_readout_and_supersaw_wrap_without_changing_pitch() {
        let mut graph = Graph::default();
        let source = graph.add("audioin a,b; out x; x=a;").unwrap();
        let fm = graph.add(&Unit::FmOperator.source()).unwrap();
        graph.connect(source, "x", fm, "fm").unwrap();
        let saw = graph.add(&Unit::Supersaw.source()).unwrap();
        let mut voice = graph.compile(1760).unwrap().voice();
        voice.set_input(fm, "ratio", 1.).unwrap();
        voice.set_input(fm, "index", 1.).unwrap();
        voice.set_input(saw, "spread", 0.).unwrap();
        let mut frame = synthen::vm::Frame {
            note: 58,
            gate: true,
            trigger: true,
            ..Default::default()
        };
        for i in 1..=16 {
            let offset = if i % 3 == 1 { -0.5f32 } else { 0. };
            frame.audio[0] = offset;
            voice.process(&mut frame);
            let phase = (i % 4) as f32 * 0.25;
            let expected = ((phase + offset) * std::f32::consts::TAU).sin();
            let actual = voice.output(fm, "value").unwrap();
            assert!(
                (actual - expected).abs() < 1e-6,
                "sample {i}, offset {offset}, expected {expected}, got {actual}"
            );
            assert_eq!(voice.output(saw, "value"), Some(phase * 2. - 1.));
        }
    }

    // SPEC.md §101 – Floatfas i fabriksoscillatorn
    #[test]
    fn oscillator_accumulates_float_turns_across_repeated_wraps() {
        let mut graph = Graph::default();
        let osc = graph.add(&Unit::Oscillator.source()).unwrap();
        let mut voice = graph.compile(48000).unwrap().voice();
        voice.set_input(osc, "wave", 1.).unwrap();
        let mut frame = synthen::vm::Frame {
            note: 58,
            gate: true,
            trigger: true,
            ..Default::default()
        };
        let step = 440f32 * (1. / 48000.);
        let mut phase = 0f32;
        for sample in 1..=4800 {
            voice.process(&mut frame);
            phase = (phase + step).fract();
            assert_eq!(
                voice.output(osc, "value").unwrap(),
                2. * phase - 1.,
                "sample {sample}"
            );
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn oscillator_switches_shape_without_resetting_phase() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Oscillator.source()).unwrap();
        let mut voice = g.compile(48000).unwrap().voice();
        let mut frame = synthen::vm::Frame {
            note: 58,
            gate: true,
            ..Default::default()
        };
        voice.set_input(id, "level", 0.5).unwrap();
        for (i, wave) in [0., 0.5, 1., 1., 0.49].into_iter().enumerate() {
            let phase = (i + 1) as f32 * 440. / 48000.;
            let expected = if wave < 0.5 {
                (phase * std::f32::consts::TAU).sin() * 0.5
            } else {
                phase - 0.5
            };
            voice.set_input(id, "wave", wave).unwrap();
            voice.process(&mut frame);
            assert!((voice.output(id, "value").unwrap() - expected).abs() < 1e-6);
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn adsr_releases_from_each_stage_and_retriggers() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Envelope.source()).unwrap();
        let mut voice = g.compile(1024).unwrap().voice();
        for (name, value) in [
            ("attack", 4. / 1024.),
            ("decay", 2. / 1024.),
            ("sustain", 0.5),
            ("release", 2. / 1024.),
        ] {
            voice.set_input(id, name, value).unwrap();
        }
        let mut frame = synthen::vm::Frame {
            velocity: 0.5,
            ..Default::default()
        };
        for duration in [2, 5, 8] {
            let levels = [0.25, 0.5, 0.75, 1., 0.75, 0.5, 0.5, 0.5];
            frame.gate = true;
            frame.trigger = true;
            for &level in &levels[..duration] {
                assert!(voice.process(&mut frame).active);
                assert_eq!(voice.output(id, "value"), Some(level * 0.5));
            }
            frame.gate = false;
            frame.trigger = true;
            assert!(voice.process(&mut frame).active);
            assert_eq!(voice.output(id, "value"), Some(levels[duration - 1] * 0.25));
            if duration != 2 {
                assert!(!voice.process(&mut frame).active);
                assert_eq!(voice.output(id, "value"), Some(0.));
            }
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    #[ignore = "renders 400 seconds of audio"]
    fn long_release_ends_at_the_requested_sample() {
        let mut g = Graph::default();
        // SPEC.md §70.2 – Deklarativ presentation
        // Extend the editor range for this long-duration DSP test.
        let code = Unit::Envelope.source().replace(
            "release label \"Release\" range 0.001, 4",
            "release label \"Release\" range 0.001, 400",
        );
        let id = g.add(&code).unwrap();
        let mut voice = g.compile(48000).unwrap().voice();
        let mut frame = synthen::vm::Frame {
            velocity: 1.,
            gate: true,
            trigger: true,
            ..Default::default()
        };
        voice.set_input(id, "release", 400.).unwrap();
        voice.process(&mut frame);
        frame.gate = false;
        frame.trigger = true;
        for _ in 1..19_200_000 {
            assert!(voice.process(&mut frame).active);
        }
        assert!(!voice.process(&mut frame).active);
    }

    fn play(model: &Model) -> Pool {
        let mut pool = model.build(48000).unwrap();
        pool.event(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        pool
    }

    // SPEC.md §5 – Platt patchdesigner, Moduler
    #[test]
    fn initial_patch_plays_and_visual_edits_preserve_audio() {
        let mut model = Model::default();
        let mut before = play(&model);
        model.nodes[0].x += 50.0;
        model.set_mode(1, NodeMode::Compact);
        let mut after = play(&model);
        let mut audible = false;
        for _ in 0..256 {
            let frame = before.sample();
            assert_eq!(frame, after.sample());
            audible |= frame[0].abs() > 0.0;
        }
        assert!(audible);
        for unit in factory_units() {
            model.add(unit, 0.0, 0.0);
        }
        model.build(48000).unwrap();
    }

    // SPEC.md §5 – Signalportar och Mul
    #[test]
    fn mul_uses_only_signals_and_drops_old_control_values() {
        let mut m = Model::default();
        assert_eq!(m.nodes[2].unit, Unit::Mul);
        assert!(m.nodes[2].inputs().iter().all(Input::signal_only));
        m.set_code(0, "out value; value = 0.25;").unwrap();
        m.set_code(1, "out value; value = -0.5;").unwrap();
        m.nodes[3].values[1] = 1.;
        assert_eq!(play(&m).sample(), [-0.125; 2]);
        m.wires.retain(|wire| wire.from != 1);
        assert_eq!(play(&m).sample(), [0.; 2]);
        let original = m.nodes[2].source();
        m.set_code(2, "in a; param b; out value; value=a*b;")
            .unwrap();
        m.nodes[2].values[1] = 0.5;
        assert_eq!(play(&m).sample(), [0.125; 2]);
        m.set_code(2, &original).unwrap();
        assert_eq!(play(&m).sample(), [0.; 2]);
    }

    // SPEC.md §5 – Visuell patchning, Moduler
    #[test]
    fn cables_sum_and_return_to_zero_after_disconnect() {
        let mut model = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let a = model.add(Unit::Code, 0.0, 0.0);
        let b = model.add(Unit::Code, 0.0, 0.0);
        let out = model.add(Unit::Output, 0.0, 0.0);
        model.set_code(a, "out value; value = 0.25;").unwrap();
        model.set_code(b, "out value; value = 0.5;").unwrap();
        model.nodes[out].values[1] = 1.;
        assert_eq!(play(&model).sample(), [0.; 2]);
        assert!(model.connect(a, out, 0));
        assert!(!model.connect(a, out, 0));
        assert!(model.connect(b, out, 0));
        assert_eq!(play(&model).sample(), [0.75; 2]);
        model.remove(a);
        assert_eq!(play(&model).sample(), [0.5; 2]);
        model.wires.clear();
        assert_eq!(play(&model).sample(), [0.; 2]);
        model.nodes[1].values[0] = 0.5;
        assert!(model.validate().is_err());
    }

    // SPEC.md §5 – Platt patchdesigner, Moduler
    #[test]
    fn patch_files_validate_nodes_and_connections_and_ignore_old_layouts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("patch.json");
        let mut model = Model::default();
        model.nodes[0].values[0] = 12. / 16.;
        model.nodes[1].metadata.tags = vec!["envelope".into()];
        model.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), model);
        let original = model.clone();
        let mut a = play(&model);
        model.nodes[0].x = f32::NAN;
        assert!(model.save(&path).is_err());
        let valid: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut legacy = valid.clone();
        legacy["patch"]["groups"] = serde_json::json!([{"x":0,"y":0,"inputs":[],"outputs":[0,1]}]);
        for i in [0, 1] {
            let node = &mut legacy["patch"]["nodes"][i];
            node["group"] = 0.into();
            node["panel"] = serde_json::json!([23., 90.]);
            node["panel_hidden"] = true.into();
            node["controls"] = serde_json::json!([{"input":0, "kind":"Knob","pos":[56.,80.]}]);
            node["layouts"] = serde_json::json!({"0":{"panel_hidden": true}});
        }
        fs::write(&path, legacy.to_string()).unwrap();
        let loaded = Model::load(&path).unwrap();
        assert_eq!(loaded, original);
        let mut b = play(&loaded);
        for _ in 0..128 {
            assert_eq!(a.sample(), b.sample());
        }
        for (field, invalid) in [
            ("/version", 99),
            ("/patch/nodes/0/values/0", 999),
            ("/patch/wires/0/input", 99),
            ("/patch/wires/0/from", 99),
        ] {
            let mut data = valid.clone();
            *data.pointer_mut(field).unwrap() = invalid.into();
            fs::write(&path, data.to_string()).unwrap();
            assert!(Model::load(&path).is_err(), "{field}");
        }
    }
}
