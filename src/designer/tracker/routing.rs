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
        format!("FX {index:02}")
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
    tracks: std::ops::Range<usize>,
}

impl Layout {
    fn new(t: &Tracker, width: i32, bottom: i32) -> Self {
        let end = width - SIDE;
        let count = ((bottom - 62 - TOP) / ROW).max(1) as usize;
        // Derive the page from the selection so keyboard navigation, track
        // edits and resizing cannot leave the selected track off-screen.
        let start = (t.col / 3) / count * count;
        Self {
            split: LEFT + (end - LEFT) / 2,
            end,
            bottom,
            first: t
                .routing
                .first
                .min(t.project.lanes().len().saturating_sub(count)),
            count,
            tracks: start..(start + count).min(t.project.tracks().len()),
        }
    }
    fn track_at(&self, y: i32) -> Option<usize> {
        if y < TOP || (y - TOP) % ROW >= 36 {
            return None;
        }
        self.tracks.clone().nth(((y - TOP) / ROW) as usize)
    }
    fn track_pages(&self, total: usize) -> [(i32, &'static str, Option<usize>); 2] {
        [
            (
                self.split - 124,
                "<",
                self.tracks.start.checked_sub(self.count),
            ),
            (
                self.split - 68,
                ">",
                (self.tracks.end < total).then_some(self.tracks.end),
            ),
        ]
    }
    fn dest(&self, track: bool) -> i32 {
        (if track { self.split } else { self.end }) - 140
    }
    fn hit(&self, x: i32, y: i32) -> Option<(bool, usize)> {
        let track = x < self.split;
        let left = self.dest(track);
        if y < TOP || !(left..left + 120).contains(&x) || (y - TOP) % ROW >= 36 {
            return None;
        }
        if track {
            self.track_at(y).map(|i| (true, i))
        } else {
            let row = ((y - TOP) / ROW) as usize;
            (row < self.count).then_some((false, self.first + row))
        }
    }
}

impl Designer {
    pub(super) fn toggle_routing(&mut self) {
        self.tracker.routing.open = !self.tracker.routing.open;
        self.message.clear();
    }
    pub(in crate::designer) fn routing_input(
        &mut self,
        click: bool,
        right: bool,
        bus: &Bus,
        rate: u32,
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
        if click && footer && t.project.tracks().len() > layout.count {
            for (left, _, next) in layout.track_pages(t.project.tracks().len()) {
                if (left..left + 48).contains(&x) {
                    if let Some(track) = next
                        && let Err(error) = self.select_column(track * 3, bus, rate)
                    {
                        self.message = error;
                    }
                    return true;
                }
            }
        }
        if click && footer && (layout.end - 124..layout.end - 20).contains(&x) {
            t.routing.first = if x < layout.end - 72 {
                layout.first.saturating_sub(layout.count)
            } else {
                (layout.first + layout.count).min(max)
            };
            return true;
        }
        let playing = bus.playing_row().is_some();
        let local = x - layout.split;
        let editing = (118..168).contains(&local)
            && (TOP..TOP + layout.count as i32 * ROW).contains(&y)
            && (y - TOP) % ROW < 19;
        if playing && !editing {
            return true;
        }
        if x < layout.split
            && let Some(track) = layout.track_at(y)
            && track != t.col / 3
            && let Err(error) = self.select_column(track * 3, bus, rate)
        {
            self.message = error;
            return true;
        }
        let action = self.tracker.change_route(&layout, x, y, right);
        match action {
            Ok(Change::Unchanged) => {}
            Ok(Change::Edit(index)) => match self.edit_fx_patch(index) {
                Ok(()) => self.toggle_tracker(bus),
                Err(error) => self.message = error,
            },
            Ok(Change::Changed) => {
                self.sync_node_names();
                if let Err(error) = self.refresh_preview_fx(bus, rate) {
                    self.message = error;
                }
            }
            Err(error) => self.message = error,
        }
        true
    }
}

enum Change {
    Unchanged,
    Edit(usize),
    Changed,
}

impl Tracker {
    fn new_fx_patch(&mut self) -> Result<synthen::project::PatchId, String> {
        let fx = Model::new_fx()?;
        let patch = self
            .project
            .add_patch(format!("FX patch {:02}", self.instruments.len() + 1));
        self.instruments.push(Some(fx));
        Ok(patch)
    }

    fn change_route(
        &mut self,
        layout: &Layout,
        x: i32,
        y: i32,
        right: bool,
    ) -> Result<Change, String> {
        let n = self.project.lanes().len();
        let local = x - layout.split;
        if !right
            && (layout.bottom - 50..layout.bottom - 18).contains(&y)
            && (18..150).contains(&local)
        {
            let patch = self.new_fx_patch()?;
            let lane = self.project.add_lane();
            self.project
                .configure_lane(lane, Some(patch), Some(MASTER))
                .unwrap();
            self.routing.first = (n + 1).saturating_sub(layout.count);
            return Ok(Change::Changed);
        }
        if y >= TOP && (14..212).contains(&local) {
            let row = ((y - TOP) / ROW) as usize;
            let index = layout.first + row;
            if row >= layout.count || index >= n {
                return Ok(Change::Unchanged);
            }
            let dy = (y - TOP) % ROW;
            let lane = self.project.lane_id(index).unwrap();
            let current = self.project.lanes()[index].patch;
            let dest = self.project.lanes()[index].destination;
            if (21..45).contains(&dy) {
                let count = self.project.patches().len() + 1;
                let slot = current.map_or(0, |p| p.index() + 1);
                let next = (slot + if right { count - 1 } else { 1 }) % count;
                let patch = next.checked_sub(1).and_then(|i| self.project.patch_id(i));
                self.project.configure_lane(lane, patch, dest).unwrap();
            } else if !right && dy < 19 && (70..114).contains(&local) {
                let patch = self.new_fx_patch()?;
                self.project
                    .configure_lane(lane, Some(patch), dest)
                    .unwrap();
            } else if !right
                && dy < 19
                && (118..168).contains(&local)
                && let Some(id) = current
            {
                return Ok(Change::Edit(id.index()));
            } else if !right && dy < 19 && local >= 172 && lane != MASTER {
                self.project.remove_lane(lane).unwrap();
                self.routing.first = layout.first.min((n - 1).saturating_sub(layout.count));
            } else {
                return Ok(Change::Unchanged);
            }
            return Ok(Change::Changed);
        }
        if let Some((track, i)) = layout.hit(x, y) {
            let old = if track {
                Some(self.project.tracks()[i].destination)
            } else {
                self.project.lanes().get(i).and_then(|l| l.destination)
            };
            if let Some(id) = old {
                let next = (id.index() + if right { n - 1 } else { 1 }) % n;
                let dest = self.project.lane_id(next).unwrap();
                if track {
                    self.project.set_track_destination(i, dest).unwrap();
                } else {
                    let lane = self.project.lane_id(i).unwrap();
                    let patch = self.project.lanes()[i].patch;
                    self.project
                        .configure_lane(lane, patch, Some(dest))
                        .unwrap();
                }
                return Ok(Change::Changed);
            }
        }
        Ok(Change::Unchanged)
    }

    pub(in crate::designer) fn fx_preview_hint(&self) -> Option<String> {
        if !self.editing_fx {
            return None;
        }
        let track = self.col / 3;
        let mut dest = self.project.tracks()[track].destination;
        let mut through = false;
        let prefix = format!(
            "FX patch #{:02}   /   Track {:02}",
            self.active + 1,
            track + 1
        );
        for _ in self.project.lanes() {
            let lane = &self.project.lanes()[dest.index()];
            through |= lane.patch.is_some_and(|id| id.index() == self.active);
            let Some(next) = lane.destination else {
                return Some(if through {
                    format!("{prefix} through this patch to Master   /   F2 routing")
                } else {
                    format!(
                        "{prefix} bypasses this patch   /   F2 to route the track through this FX"
                    )
                });
            };
            dest = next;
        }
        Some(format!(
            "{prefix} cannot reach Master   /   F2 to change routing"
        ))
    }

    fn reaches_master(&self, mut dest: synthen::project::LaneId, delayed: &[bool]) -> bool {
        while dest != MASTER {
            if delayed[dest.index()] {
                return false;
            }
            dest = self.project.lanes()[dest.index()].destination.unwrap();
        }
        true
    }

    pub(super) fn draw_routing(&self, s: &mut Screen, bottom: i32) {
        let l = Layout::new(self, s.width as i32, bottom);
        let delayed = crate::preview::delayed_lanes(&self.project);
        for (left, end, title) in [(LEFT, l.split, "TRACKS"), (l.split, l.end, "FX LANES")] {
            s.rect(left, 65, end - left - 3, l.bottom - 66, PANEL);
            s.rect(left, 65, end - left - 3, 40, 0x293950);
            s.text(left + 18, 81, title, 1, TEXT);
            s.text(end - 124, 81, "DESTINATION", 1, DIM);
        }
        let destination = |s: &mut Screen,
                           track: bool,
                           y: i32,
                           id: Option<synthen::project::LaneId>,
                           feedback: bool| {
            let x = l.dest(track);
            let lost = id.is_some_and(|dest| !self.reaches_master(dest, &delayed));
            let color = if lost { GOLD } else { GREEN };
            s.text(x - 26, y + 14, "->", 1, color);
            s.rect(x, y, 120, 36, if id.is_some() { 0x293950 } else { BG });
            let text = id.map_or_else(|| "AUDIO L/R".into(), |id| name(id.index()));
            s.text(x + 12, y + if lost { 6 } else { 14 }, &text, 1, color);
            if lost {
                s.text(
                    x + 8,
                    y + 22,
                    if feedback {
                        "NO OUT +1 SMP"
                    } else {
                        "NO OUTPUT"
                    },
                    1,
                    GOLD,
                );
            }
        };
        for (row, i) in l.tracks.clone().enumerate() {
            let t = &self.project.tracks()[i];
            let [r, g, b] = t.label.rgb;
            let color = u32::from_be_bytes([0, r, g, b]);
            let y = TOP + row as i32 * ROW;
            if i == self.col / 3 {
                s.rect(LEFT + 14, y, l.dest(true) - LEFT - 44, 36, 0x293950);
            }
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
            let x = l.split;
            s.text(x + 14, y + 6, &name(i), 1, TEXT);
            for (dx, w, label, enabled) in [
                (70, 44, "NEW", true),
                (118, 50, "EDIT", lane.patch.is_some()),
                (172, 40, "DEL", i != 0),
            ] {
                if i == 0 && label == "DEL" {
                    continue;
                }
                s.rect(x + dx, y, w, 19, 0x293950);
                s.text(
                    x + dx + (w - label.len() as i32 * 8) / 2,
                    y + 6,
                    label,
                    1,
                    if enabled && (label == "EDIT" || self.playing.is_none()) {
                        GREEN
                    } else {
                        DIM
                    },
                );
            }
            let label = lane.patch.map_or_else(
                || "THRU".into(),
                |id| {
                    format!(
                        "#{:02} {:.17}",
                        id.index() + 1,
                        self.project.patch(id).unwrap().name
                    )
                },
            );
            s.rect(x + 14, y + 21, 198, 24, BG);
            s.text(
                x + 22,
                y + 29,
                &label,
                1,
                if lane.patch.is_some() { TEXT } else { DIM },
            );
            destination(s, false, y, lane.destination, delayed[i]);
        }
        if self.project.tracks().len() > l.count {
            let total = self.project.tracks().len();
            let range = format!("TRACKS {}-{} / {total}", l.tracks.start + 1, l.tracks.end);
            if self.playing.is_some() {
                s.text(LEFT + 18, bottom - 61, "PLAYING  /  ROUTING LOCKED", 1, DIM);
            }
            s.text(LEFT + 18, bottom - 39, &range, 1, TEXT);
            for (x, label, next) in l.track_pages(total) {
                button(s, x, bottom - 50, 48, label, next.is_some());
            }
        } else {
            if self.playing.is_none() {
                s.text(
                    LEFT + 18,
                    bottom - 61,
                    "New FX passes audio at level 1. Edit it.",
                    1,
                    DIM,
                );
            }
            s.text(
                LEFT + 18,
                bottom - 39,
                if self.playing.is_some() {
                    "PLAYING  /  EDIT FX  /  ROUTING LOCKED"
                } else {
                    "Click track destination to send to FX"
                },
                1,
                DIM,
            );
        }
        button(
            s,
            l.split + 18,
            bottom - 50,
            132,
            "+ FX",
            self.playing.is_none(),
        );
        button(s, l.end - 124, bottom - 50, 48, "<", false);
        button(s, l.end - 68, bottom - 50, 48, ">", false);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Input;

    fn key(d: &mut Designer, bus: &Bus, key: Key) {
        let mut keys = Keyboard::default();
        keys.inject(&[Input::Key(key, true), Input::Key(key, false)]);
        d.tracker_keys(&mut keys, true, bus, 48000);
    }

    fn click(d: &mut Designer, bus: &Bus, x: i32, y: i32, right: bool) {
        d.mouse = [x as f32, y as f32];
        assert!(d.routing_input(!right, right, bus, 48000));
        assert!(d.message.is_empty(), "{}", d.message);
    }

    // SPEC.md §2 – Lägg till och ta bort tracks, §4 – Routing i trackern
    #[test]
    fn track_pages_route_the_visible_track_and_ignore_empty_rows() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        let bottom = d.canvas.bottom as i32;
        let layout = Layout::new(&d.tracker, d.canvas.width as i32, bottom);
        let track = d.tracker.project.tracks()[0].clone();
        let last = layout.count * 2;
        while d.tracker.project.tracks().len() <= last {
            d.tracker.project.add_track(track.clone()).unwrap();
        }
        let lane = d.tracker.project.add_lane();
        for expected in [layout.count, last] {
            click(&mut d, &bus, layout.split - 44, bottom - 34, false);
            assert_eq!(d.tracker.col / 3, expected);
        }
        let dest = layout.dest(true) + 10;
        click(&mut d, &bus, dest, TOP + ROW + 8, false);
        assert_eq!(d.tracker.col / 3, last);
        click(&mut d, &bus, dest, TOP + 8, false);
        assert_eq!(d.tracker.project.tracks()[last].destination, lane);
        assert!(
            d.tracker.project.tracks()[..last]
                .iter()
                .all(|t| t.destination == MASTER)
        );
        click(&mut d, &bus, layout.split - 100, bottom - 34, false);
        click(&mut d, &bus, LEFT + 40, TOP + ROW + 8, false);
        assert_eq!(d.tracker.col / 3, layout.count + 1);
        click(&mut d, &bus, dest, TOP + ROW + 8, true);
        assert_eq!(
            d.tracker.project.tracks()[layout.count + 1].destination,
            lane
        );
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        click(&mut d, &bus, layout.split - 44, bottom - 34, false);
        assert_eq!(d.tracker.col / 3, last);
        click(&mut d, &bus, dest, TOP + 8, false);
        assert_eq!(d.tracker.project.tracks()[last].destination, lane);
        assert_eq!(bus.playing_row(), Some(0));
    }

    // SPEC.md §4 – Routing i trackern och Renderingsordning per sample
    #[test]
    fn fx_edit_returns_to_track_and_plays_the_edited_master() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        let instrument = d.tracker.project.tracks()[0].patch;
        click(&mut d, &bus, 630, 132, false);
        let fx = d.tracker.project.lanes()[0].patch.unwrap();
        assert_ne!(fx, instrument);
        click(&mut d, &bus, 680, 132, false);
        assert!(!d.tracking());
        assert_eq!(d.tracker.active, fx.index());
        d.model
            .set_code(
                0,
                "in l; in r; out left; out right; left=0.25; right=-0.125;",
            )
            .unwrap();
        key(&mut d, &bus, Key::F2);
        assert!(d.tracking() && d.tracker.routing.open);
        assert_eq!(d.tracker.active, instrument.index());
        assert_eq!(d.tracker.project.tracks()[0].patch, instrument);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        click(&mut d, &bus, 575, 155, false);
        assert_eq!(d.tracker.project.lanes()[0].patch, Some(fx));
        let mut audio = [0f32; 4];
        bus.render(&mut d.model.build(48000).unwrap(), &mut audio, 2);
        assert_eq!(audio, [0.25, -0.125, 0.25, -0.125]);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn held_preview_note_follows_track_routing_and_live_fx_edits() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut transport = crate::preview::Transport::default();
        let mut pool = d.model.build(48000).unwrap();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        click(&mut d, &bus, 590, 440, false);
        click(&mut d, &bus, 420, 190, false);
        assert_eq!(d.tracker.col / 3, 1);
        let mut audible = || {
            let mut audio = [0f32; 256];
            bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
            audio.iter().any(|&v| v != 0.)
        };
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        assert!(audible());
        click(&mut d, &bus, 680, 190, false);
        assert!(!d.tracking());
        assert!(audible());
        assert!(
            d.tracker
                .fx_preview_hint()
                .unwrap()
                .contains("through this patch")
        );
        d.set_value(0, 0, 0., &bus).unwrap();
        assert!(!audible());
        d.set_value(0, 0, 0.5, &bus).unwrap();
        assert!(audible());
        d.set_value(0, 0, 0., &bus).unwrap();
        key(&mut d, &bus, Key::F2);
        assert!(!audible());
        click(&mut d, &bus, 420, 190, false);
        assert!(audible());
        click(&mut d, &bus, 680, 190, false);
        assert!(d.tracker.fx_preview_hint().unwrap().contains("bypasses"));
        assert!(audible());
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn fx_destinations_wrap_and_lock_during_playback() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        for _ in 0..2 {
            click(&mut d, &bus, 590, 440, false);
        }
        click(&mut d, &bus, 420, 140, true);
        assert_eq!(d.tracker.project.tracks()[0].destination.index(), 2);
        click(&mut d, &bus, 420, 140, false);
        assert_eq!(d.tracker.project.tracks()[0].destination, MASTER);
        click(&mut d, &bus, 800, 245, false);
        assert_eq!(d.tracker.project.lanes()[2].destination.unwrap().index(), 1);
        click(&mut d, &bus, 800, 140, true);
        assert_eq!(d.tracker.project.lanes()[0].destination, None);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        click(&mut d, &bus, 590, 440, false);
        click(&mut d, &bus, 420, 140, false);
        click(&mut d, &bus, 730, 190, false);
        click(&mut d, &bus, 670, 450, false);
        assert_eq!(d.tracker.project.lanes().len(), 3);
        assert_eq!(d.tracker.project.tracks()[0].destination, MASTER);
        click(&mut d, &bus, 680, 190, false);
        assert!(!d.tracking());
        assert_eq!(bus.playing_row(), Some(0));
        key(&mut d, &bus, Key::F2);
        key(&mut d, &bus, Key::F4);
        assert!(!d.tracker.routing.open);
        assert_eq!(bus.playing_row(), Some(0));
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn fx_tab_adds_patched_lanes_and_removes_only_the_selected_lane() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        click(&mut d, &bus, 202, 492, false);
        for _ in 0..6 {
            click(&mut d, &bus, 590, 440, false);
        }
        let patch = d.tracker.project.lanes()[6].patch.unwrap();
        assert_eq!(d.tracker.project.lanes()[6].destination, Some(MASTER));
        click(&mut d, &bus, 575, 370, false);
        assert_eq!(d.tracker.project.lanes()[6].patch, None);
        click(&mut d, &bus, 575, 370, true);
        assert_eq!(d.tracker.project.lanes()[6].patch, Some(patch));
        click(&mut d, &bus, 420, 140, true);
        click(&mut d, &bus, 800, 356, false);
        assert_eq!(d.tracker.project.lanes()[6].destination.unwrap().index(), 1);
        click(&mut d, &bus, 730, 356, false);
        assert_eq!(d.tracker.project.lanes().len(), 6);
        assert!(d.tracker.project.patch(patch).is_some());
        assert_eq!(d.tracker.project.tracks()[0].destination, MASTER);
        click(&mut d, &bus, 810, 440, false);
        click(&mut d, &bus, 730, 132, false);
        assert_eq!(d.tracker.project.lanes().len(), 6);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn indicate_routes_cut_off_from_master_even_upstream_of_a_cycle() {
        let mut t = Tracker::default();
        let a = t.project.add_lane();
        let b = t.project.add_lane();
        let c = t.project.add_lane();
        t.project.configure_lane(a, None, Some(b)).unwrap();
        t.project.configure_lane(b, None, Some(c)).unwrap();
        t.project.configure_lane(c, None, Some(b)).unwrap();
        let delayed = crate::preview::delayed_lanes(&t.project);
        assert!(!t.reaches_master(a, &delayed));
        assert!(!t.reaches_master(b, &delayed));
        assert!(!t.reaches_master(c, &delayed));
        assert!(t.reaches_master(MASTER, &delayed));
    }
}
