pub(super) use crate::dsp::expand::expand;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        stack::Patch,
        vm::{Frame, Graph},
    };

    // SPEC.md §7 – ADSR och röstlivslängd i stackspelaren, Slump och OSC i stackspelaren
    #[test]
    fn nested_calls_evaluate_unused_and_repeated_arguments_once_in_order() {
        let source = "fn twice(x) { return x+x; }
            fn choose(a,b,c) { return twice(c)-a; }
            audioout l,r; gtin g,t;
            if (g) { l = random() - choose(random(),random(),twice(random())); }
            r = random();";
        let mut graph = Graph::default();
        graph.add(source).unwrap();
        let reference = graph.compile(48000).unwrap();
        let patch = Patch::compile(&[source], 48000).unwrap();
        let mut a = reference.voice_with_seed(47);
        let mut b = patch.voice_with_seed(47);
        for gate in [true, false, true, true] {
            let mut frame = Frame {
                gate,
                ..Frame::default()
            };
            assert_eq!(a.process(&mut frame).audio, b.process(&mut frame));
        }
    }

    // SPEC.md §7 – ADSR och röstlivslängd i stackspelaren
    #[test]
    fn excessive_depth_and_exponential_expansion_are_rejected() {
        use std::fmt::Write;
        for (count, double) in [(40, false), (18, true)] {
            let mut source = String::from("fn f0(){return 1;}");
            for i in 1..=count {
                let prev = i - 1;
                write!(source, "fn f{i}(){{return f{prev}()").unwrap();
                if double {
                    write!(source, "+f{prev}()").unwrap();
                }
                source.push_str(";}");
            }
            write!(source, "out y; y=f{count}();").unwrap();
            let mut ir = crate::dsp::compile(&source).unwrap();
            assert!(expand(&mut ir).is_err());
        }
    }
}
