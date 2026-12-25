use super::*;
use crate::{designer::draw::button, screen::*};

#[derive(Default)]
pub(super) struct Routing {
    pub(super) open: bool,
    first: usize,
}

pub(super) fn name(index: usize) -> String {
    if index == 0 {
        "MASTER".into()
    } else {
        format!("LANE {index:02}")
    }
}

const LEFT: i32 = 160;
const TOP: i32 = 124;
const ROW: i32 = 54;

struct Layout {
    split: i32,
    end: i32,
    bottom: i32,
    first: usize,
    count: usize,
}

impl Layout {
    fn new(t: &Tracker, width: i32, bottom: i32) -> Self {
        let end = width - SIDE;
        let count = ((bottom - 62 - TOP) / ROW).max(1) as usize;
        Self {
            split: LEFT + (end - LEFT) / 2,
            end,
            bottom,
            first: t
                .routing
                .first
                .min(t.project.lanes().len().saturating_sub(count)),
            count,
        }
    }
    fn dest(&self, track: bool) -> i32 {
        (if track { self.split } else { self.end }) - 152
    }
    fn hit(&self, x: i32, y: i32) -> Option<(bool, usize)> {
        let track = x < self.split;
        let left = self.dest(track);
        if y < TOP || !(left..left + 132).contains(&x) || (y - TOP) % ROW >= 36 {
            return None;
        }
        let row = ((y - TOP) / ROW) as usize;
        if track {
            (row < 4).then_some((true, row))
        } else {
            (row < self.count).then_some((false, self.first + row))
        }
    }
}

impl Designer {
    pub(super) fn toggle_routing(&mut self) {
        self.cancel_mix_drag();
        self.tracker.routing.open = !self.tracker.routing.open;
        self.message.clear();
    }
    pub(in crate::designer) fn routing_input(
        &mut self,
        click: bool,
        right: bool,
        bus: &Bus,
    ) -> bool {
        let [x, y] = self.mouse.map(|v| v as i32);
        let bottom = self.canvas.bottom as i32;
        let t = &mut self.tracker;
        let tab = (160..298).contains(&x) && (bottom + 2..bottom + 26).contains(&y);
        let layout = Layout::new(t, self.canvas.width as i32, bottom);
        if !tab
            && (!t.routing.open || !(LEFT..layout.end).contains(&x) || !(64..bottom).contains(&y))
        {
            return false;
        }
        if !click && !right {
            return !tab;
        }
        t.rename = None;
        t.search = None;
        t.label_click = None;
        t.last_patch_click = None;
        self.message.clear();
        if tab {
            if click {
                self.toggle_routing();
            }
            return true;
        }
        let n = t.project.lanes().len();
        let max = n.saturating_sub(layout.count);
        let footer = (bottom - 50..bottom - 18).contains(&y);
        if click && footer && (layout.end - 124..layout.end - 20).contains(&x) {
            t.routing.first = if x < layout.end - 72 {
                layout.first.saturating_sub(layout.count)
            } else {
                (layout.first + layout.count).min(max)
            };
            return true;
        }
        if bus.playing_row().is_some() {
            return true;
        }
        if click && footer && (layout.split + 18..layout.split + 150).contains(&x) {
            t.project.add_lane();
            t.routing.first = (n + 1).saturating_sub(layout.count);
            return true;
        }
        if let Some((track, i)) = layout.hit(x, y) {
            let old = if track {
                Some(t.project.tracks()[i].destination)
            } else {
                t.project.lanes().get(i).and_then(|l| l.destination)
            };
            if let Some(id) = old {
                let next = (id.index() + if right { n - 1 } else { 1 }) % n;
                let dest = t.project.lane_id(next).unwrap();
                if track {
                    t.project.set_track_destination(i, dest).unwrap();
                } else {
                    let lane = t.project.lane_id(i).unwrap();
                    t.project.configure_lane(lane, None, Some(dest)).unwrap();
                }
            }
        }
        true
    }
}

impl Tracker {
    pub(super) fn draw_routing(&self, s: &mut Screen, bottom: i32) {
        let l = Layout::new(self, s.width as i32, bottom);
        let delayed = crate::preview::delayed_lanes(&self.project);
        for (left, end, title) in [(LEFT, l.split, "TRACKS"), (l.split, l.end, "EFFECT LANES")] {
            s.rect(left, 65, end - left - 3, l.bottom - 66, PANEL);
            s.rect(left, 65, end - left - 3, 40, 0x293950);
            s.text(left + 18, 81, title, 1, TEXT);
            s.text(end - 136, 81, "DESTINATION", 1, DIM);
        }
        let destination = |s: &mut Screen,
                           track: bool,
                           y: i32,
                           id: Option<synthen::project::LaneId>,
                           feedback: bool| {
            let x = l.dest(track);
            let color = if feedback { GOLD } else { GREEN };
            s.text(x - 26, y + 14, "->", 1, color);
            s.rect(x, y, 132, 36, if id.is_some() { 0x293950 } else { BG });
            let text = id.map_or_else(|| "AUDIO L/R".into(), |id| name(id.index()));
            s.text(x + 16, y + 14, &text, 1, color);
        };
        for (i, t) in self.project.tracks().iter().enumerate() {
            let [r, g, b] = t.label.rgb;
            let color = u32::from_be_bytes([0, r, g, b]);
            let y = TOP + i as i32 * ROW;
            s.rect(LEFT + 18, y, 4, 36, color);
            s.text(
                LEFT + 32,
                y + 14,
                &format!("{:02} {:.14}", i + 1, t.label.name),
                1,
                color,
            );
            destination(s, true, y, Some(t.destination), false);
        }
        for (row, (i, lane)) in self
            .project
            .lanes()
            .iter()
            .enumerate()
            .skip(l.first)
            .take(l.count)
            .enumerate()
        {
            let y = TOP + row as i32 * ROW;
            s.text(l.split + 18, y + 14, &name(i), 1, TEXT);
            if delayed[i] {
                s.text(l.split + 105, y + 14, "+1 SMP", 1, GOLD);
            }
            destination(s, false, y, lane.destination, delayed[i]);
        }
        s.text(
            LEFT + 18,
            bottom - 39,
            if self.playing.is_some() {
                "PLAYING  /  ROUTING LOCKED"
            } else {
                "STEREO  /  POST-FADER"
            },
            1,
            DIM,
        );
        button(
            s,
            l.split + 18,
            bottom - 50,
            132,
            "+ ADD LANE",
            self.playing.is_none(),
        );
        button(s, l.end - 124, bottom - 50, 48, "<", false);
        button(s, l.end - 68, bottom - 50, 48, ">", false);
    }
}
