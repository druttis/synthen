use crate::project::Project;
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
