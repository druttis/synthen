use crate::project::Project;

/// Read-only taps, separate from the delayed sends that break routing cycles.
/// A source has one stereo slot regardless of the number of readers.
pub struct Returns {
    globals: Vec<Option<usize>>,
    tracks: Vec<Option<usize>>,
    lanes: Vec<Option<usize>>,
    writers: Vec<Option<usize>>,
    previous: Vec<[f32; 2]>,
    next: Vec<[f32; 2]>,
}

impl Returns {
    pub fn new(project: &Project) -> Self {
        let mut writers = vec![None; project.lanes().len()];
        let mut count = 0;
        let mut slot = |source: usize| {
            *writers[source].get_or_insert_with(|| {
                count += 1;
                count - 1
            })
        };
        let tracks = (0..project.tracks().len())
            .map(|i| project.track_return(i).map(&mut slot))
            .collect();
        let lanes = (0..project.lanes().len())
            .map(|i| project.lane_return(i).map(&mut slot))
            .collect();
        Self {
            globals: (0..project.globals().len())
                .map(|i| project.global_return(i).map(&mut slot))
                .collect(),
            tracks,
            lanes,
            writers,
            previous: vec![[0.; 2]; count],
            next: vec![[0.; 2]; count],
        }
    }

    pub fn track(&self, index: usize) -> [f32; 2] {
        self.tracks
            .get(index)
            .copied()
            .flatten()
            .map_or([0.; 2], |slot| self.previous[slot])
    }

    pub fn global(&self, index: usize) -> [f32; 2] {
        self.globals[index].map_or([0.; 2], |slot| self.previous[slot])
    }

    pub fn lane(&self, index: usize) -> [f32; 2] {
        self.lanes[index].map_or([0.; 2], |slot| self.previous[slot])
    }

    pub fn record(&mut self, index: usize, output: [f32; 2]) {
        if let Some(slot) = self.writers[index] {
            self.next[slot] = crate::vm::history(output);
        }
    }

    // Every lane, including an empty lane and Master, is visited once per sample.
    pub fn publish(&mut self) {
        std::mem::swap(&mut self.previous, &mut self.next);
    }

    pub fn clear(&mut self) {
        self.previous.fill([0.; 2]);
        self.next.fill([0.; 2]);
    }
}

// Each lane has at most one destination. Reaching a lane seen during this
// walk identifies exactly the cycle suffix, excluding all incoming branches.
pub fn delayed_lanes(project: &Project) -> Vec<bool> {
    let lanes = project.lanes();
    let mut delayed = vec![false; lanes.len()];
    let mut seen = vec![0; lanes.len()];
    for start in 1..lanes.len() {
        let mut lane = start;
        while lane != 0 && seen[lane] == 0 {
            seen[lane] = start;
            lane = lanes[lane].destination.unwrap().index();
        }
        if seen[lane] == start {
            let mut highest = lane;
            let mut next = lanes[lane].destination.unwrap().index();
            while next != lane {
                highest = highest.max(next);
                next = lanes[next].destination.unwrap().index();
            }
            delayed[highest] = true;
        }
    }
    delayed
}

pub fn lane_order(project: &Project) -> (Vec<usize>, Vec<bool>) {
    let lanes = project.lanes();
    let delayed = delayed_lanes(project);

    let mut order = Vec::new();
    let mut incoming = vec![0usize; lanes.len()];
    for (from, lane) in lanes.iter().enumerate().skip(1) {
        let to = lane.destination.unwrap().index();
        if !delayed[from] {
            incoming[to] += 1;
        }
    }
    let mut ready: Vec<_> = (1..lanes.len()).filter(|&i| incoming[i] == 0).collect();
    while let Some(from) = ready.pop() {
        if !delayed[from] {
            let to = lanes[from].destination.unwrap().index();
            order.push(from);
            incoming[to] -= 1;
            if to != 0 && incoming[to] == 0 {
                ready.push(to);
            }
        }
    }

    order.extend((1..lanes.len()).filter(|&i| delayed[i]));
    order.push(0);
    (order, delayed)
}
