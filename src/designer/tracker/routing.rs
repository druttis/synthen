use super::*;
use crate::{designer::draw::button, screen::*};

#[derive(Default)]
pub(super) struct Routing {
    pub(super) open: bool,
    pub(super) first: usize,
    pub(super) global: bool,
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
const RETURN_Y: i32 = 28;
const BUTTONS_END: i32 = 48;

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
            first: t.routing.first.min(t.routing_count().saturating_sub(count)),
            count,
            tracks: start..(start + count).min(t.project.tracks().len()),
        }
    }
    fn track_at(&self, y: i32) -> Option<usize> {
        if y < TOP || (y - TOP) % ROW >= BUTTONS_END {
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
        if y < TOP || !(left..left + 120).contains(&x) || (y - TOP) % ROW >= BUTTONS_END {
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
        let layout = Layout::new(t, self.canvas.width as i32, bottom);
        if !t.routing.open || !(LEFT..layout.end).contains(&x) || !(64..bottom).contains(&y) {
            return false;
        }
        if !click && !right {
            return true;
        }
        t.rename = None;
        t.search = None;
        t.label_click = None;
        t.last_patch_click = None;
        self.message.clear();
        let n = t.routing_count();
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
        let action = self.change_route(&layout, x, y, right);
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
    fn routing_count(&self) -> usize {
        if self.routing.global {
            self.project.globals().len()
        } else {
            self.project.lanes().len()
        }
    }
}

impl Designer {
    fn new_routing_patch(&mut self) -> Result<synthen::project::PatchId, String> {
        let (kind, mut fx) = if self.tracker.routing.global {
            ("Global", Model::new_global()?)
        } else {
            ("FX", Model::new_fx()?)
        };
        fx.project_code = self.model.project_code.clone();
        self.resolve_factory_model(&mut fx)?;
        let patch = self.tracker.project.add_patch(format!(
            "{kind} patch {:02}",
            self.tracker.instruments.len() + 1
        ));

        self.tracker.instruments.push(Some(fx));
        Ok(patch)
    }

    fn change_route(
        &mut self,
        layout: &Layout,
        x: i32,
        y: i32,
        right: bool,
    ) -> Result<Change, String> {
        let n = self.tracker.routing_count();
        let global = self.tracker.routing.global;
        let local = x - layout.split;
        if !right
            && (layout.bottom - 50..layout.bottom - 18).contains(&y)
            && (18..150).contains(&local)
        {
            let patch = self.new_routing_patch()?;
            if global {
                self.tracker.project.add_global(patch).unwrap();
            } else {
                let lane = self.tracker.project.add_lane();
                self.tracker
                    .project
                    .configure_lane(lane, Some(patch), Some(MASTER))
                    .unwrap();
            }
            self.tracker.routing.first = (n + 1).saturating_sub(layout.count);
            return Ok(Change::Changed);
        }
        if y >= TOP && (14..212).contains(&local) {
            let row = ((y - TOP) / ROW) as usize;
            let index = layout.first + row;
            if row >= layout.count || index >= n {
                return Ok(Change::Unchanged);
            }
            let dy = (y - TOP) % ROW;
            let current = if global {
                Some(self.tracker.project.globals()[index])
            } else {
                self.tracker.project.lanes()[index].patch
            };
            let patch = if (21..45).contains(&dy) {
                // Only FX lanes can be empty (THRU).
                let offset = usize::from(!global);
                let count = self.tracker.project.patches().len() + offset;
                let slot = current.map_or(0, |p| p.index() + offset);
                let next = (slot + if right { count - 1 } else { 1 }) % count;
                next.checked_sub(offset)
                    .and_then(|i| self.tracker.project.patch_id(i))
            } else if !right && dy < 19 && (70..114).contains(&local) {
                Some(self.new_routing_patch()?)
            } else if !right
                && dy < 19
                && (118..168).contains(&local)
                && let Some(id) = current
            {
                return Ok(Change::Edit(id.index()));
            } else if !right && dy < 19 && local >= 172 && (global || index != 0) {
                if global {
                    self.tracker.project.remove_global(index).unwrap();
                } else {
                    let lane = self.tracker.project.lane_id(index).unwrap();
                    self.tracker.project.remove_lane(lane).unwrap();
                }
                self.tracker.routing.first = layout.first.min((n - 1).saturating_sub(layout.count));
                return Ok(Change::Changed);
            } else {
                return Ok(Change::Unchanged);
            };
            if global {
                self.tracker
                    .project
                    .set_global_patch(index, patch.unwrap())
                    .unwrap();
            } else {
                let lane = self.tracker.project.lane_id(index).unwrap();
                let dest = self.tracker.project.lanes()[index].destination;
                self.tracker
                    .project
                    .configure_lane(lane, patch, dest)
                    .unwrap();
            }
            return Ok(Change::Changed);
        }
        self.tracker.change_destination(layout, x, y, right)
    }
}

impl Tracker {
    fn change_destination(
        &mut self,
        layout: &Layout,
        x: i32,
        y: i32,
        right: bool,
    ) -> Result<Change, String> {
        let n = self.routing_count();
        let global = self.routing.global;
        if let Some((track, i)) = layout.hit(x, y) {
            if !track && i >= n {
                return Ok(Change::Unchanged);
            }
            let n = self.project.lanes().len();
            if (y - TOP) % ROW >= RETURN_Y {
                let old = if track {
                    self.project.track_return(i)
                } else if global {
                    self.project.global_return(i)
                } else {
                    self.project.lane_return(i)
                };
                // Slot zero means disconnected, slot one is Master.
                let slot = old.map_or(0, |source| source + 1);
                let next = (slot + if right { n } else { 1 }) % (n + 1);
                let source = next.checked_sub(1);
                if track {
                    self.project.set_track_return(i, source).unwrap();
                } else if global {
                    self.project.set_global_return(i, source).unwrap();
                } else {
                    self.project.set_lane_return(i, source).unwrap();
                }
                return Ok(Change::Changed);
            }
            let old = if track {
                Some(self.project.tracks()[i].destination)
            } else if global {
                None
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
        if self.routing.global {
            return Some(format!(
                "Global patch #{:02}   /   Runs before all tracks   /   F2 routing",
                self.active + 1
            ));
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
        let global = self.routing.global;
        for (left, end) in [(LEFT, l.split), (l.split, l.end)] {
            s.rect(left, 65, end - left - 3, l.bottom - 66, PANEL);
            s.rect(left, 65, end - left - 3, 40, 0x293950);
            let header = if left == l.split && global {
                "BUS / LAST FX"
            } else {
                "SEND / LAST FX"
            };
            s.text(end - 136, 81, header, 1, DIM);
        }
        s.text(LEFT + 18, 81, "TRACKS", 1, TEXT);
        s.text(
            l.split + 18,
            81,
            if global { "GLOBAL LANES" } else { "FX LANES" },
            1,
            TEXT,
        );
        let destination = |s: &mut Screen,
                           track: bool,
                           y: i32,
                           id: Option<synthen::project::LaneId>,
                           source: Option<usize>,
                           feedback: bool| {
            let x = l.dest(track);
            let lost = id.is_some_and(|dest| !self.reaches_master(dest, &delayed));
            let color = if lost { GOLD } else { GREEN };
            s.text(x - 26, y + 9, "->", 1, color);
            s.rect(
                x,
                y,
                120,
                RETURN_Y - 2,
                if id.is_some() { 0x293950 } else { BG },
            );
            let text = id.map_or_else(
                || {
                    if global && !track {
                        "GLOBAL OUT".into()
                    } else {
                        "AUDIO L/R".into()
                    }
                },
                |id| name(id.index()),
            );
            s.text(x + 12, y + if lost { 3 } else { 9 }, &text, 1, color);
            if lost {
                s.text(
                    x + 8,
                    y + 15,
                    if feedback {
                        "NO OUT +1 SMP"
                    } else {
                        "NO OUTPUT"
                    },
                    1,
                    GOLD,
                );
            }
            let color = if source.is_some() { GREEN } else { DIM };
            let label = source.map_or_else(|| "OFF".into(), name);
            s.text(x - 26, y + RETURN_Y + 6, "<-", 1, color);
            s.rect(x, y + RETURN_Y, 120, BUTTONS_END - RETURN_Y, BG);
            s.text(x + 8, y + RETURN_Y + 6, &format!("LAST: {label}"), 1, color);
        };
        for (row, i) in l.tracks.clone().enumerate() {
            let t = &self.project.tracks()[i];
            let [r, g, b] = t.label.rgb;
            let color = u32::from_be_bytes([0, r, g, b]);
            let y = TOP + row as i32 * ROW;
            if i == self.col / 3 {
                s.rect(
                    LEFT + 14,
                    y,
                    l.dest(true) - LEFT - 44,
                    BUTTONS_END,
                    0x293950,
                );
            }
            s.rect(LEFT + 18, y, 4, BUTTONS_END, color);
            s.text(
                LEFT + 32,
                y + 20,
                &format!("{:02} {:.14}", i + 1, t.label.name),
                1,
                color,
            );
            destination(
                s,
                true,
                y,
                Some(t.destination),
                self.project.track_return(i),
                false,
            );
        }
        for (row, i) in (l.first..self.routing_count()).take(l.count).enumerate() {
            let y = TOP + row as i32 * ROW;
            let x = l.split;
            let (title, patch, dest, source, feedback) = if global {
                (
                    format!("G {:02}", i + 1),
                    Some(self.project.globals()[i]),
                    None,
                    self.project.global_return(i),
                    false,
                )
            } else {
                let lane = &self.project.lanes()[i];
                (
                    name(i),
                    lane.patch,
                    lane.destination,
                    self.project.lane_return(i),
                    delayed[i],
                )
            };
            s.text(x + 14, y + 6, &title, 1, TEXT);
            for (dx, w, label, enabled) in [
                (70, 44, "NEW", true),
                (118, 50, "EDIT", patch.is_some()),
                (172, 40, "DEL", global || i != 0),
            ] {
                if !enabled && label == "DEL" {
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
            let label = patch.map_or_else(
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
                if patch.is_some() { TEXT } else { DIM },
            );
            destination(s, false, y, dest, source, feedback);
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
                    if global {
                        "Global lanes run first, top to bottom."
                    } else {
                        "New FX passes audio at level 1. Edit it."
                    },
                    1,
                    DIM,
                );
            }
            s.text(
                LEFT + 18,
                bottom - 39,
                if global {
                    "Match Global Input and Output names."
                } else if self.playing.is_some() {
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
            if global { "+ GLOBAL" } else { "+ FX" },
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

    // SPEC.md §11 – Globala signaler, §4 – Routing i trackern
    #[test]
    fn global_lanes_edit_and_reload_in_order_without_changing_fx() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        let l = Layout::new(&d.tracker, d.canvas.width as i32, d.canvas.bottom as i32);
        let x = l.split;
        d.mouse = [630., 16.];
        d.tracker_click(&bus, 48000, &mut Keyboard::default())
            .unwrap();
        for _ in 0..2 {
            click(&mut d, &bus, x + 40, l.bottom - 34, false);
        }
        let ids = d.tracker.project.globals().to_vec();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        assert!(d.tracker.project.needs_preview_routing());
        click(&mut d, &bus, x + 30, TOP + 30, false);
        assert_eq!(d.tracker.project.globals(), &[ids[1], ids[1]]);
        assert_eq!(
            d.tracker
                .build_replacement(ids[1].index(), &d.model, 48000)
                .unwrap()
                .1
                .len(),
            2
        );
        click(&mut d, &bus, x + 30, TOP + 30, true);
        click(
            &mut d,
            &bus,
            l.dest(false) + 10,
            TOP + ROW + RETURN_Y + 4,
            false,
        );
        click(&mut d, &bus, x + 130, TOP + 8, false);
        assert!(!d.tracking());
        assert_eq!(d.tracker.active, ids[0].index());
        key(&mut d, &bus, Key::F2);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("global.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (p, _) = Tracker::load(&path).unwrap();
        assert_eq!(p.globals(), ids);
        assert_eq!(p.global_return(1), Some(0));
        assert_eq!(p.lanes().len(), 1);
        assert_eq!(p.lanes()[0].patch, None);
        click(&mut d, &bus, x + 180, TOP + 8, false);
        assert_eq!(d.tracker.project.globals(), &[ids[1]]);
        assert_eq!(d.tracker.project.global_return(0), Some(0));
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        click(&mut d, &bus, x + 180, TOP + 8, false);
        assert_eq!(d.tracker.project.globals(), &[ids[1]]);
    }

    // SPEC.md §10 – Audio Input och föregående utgång, §4 – Routing i trackern
    #[test]
    fn held_preview_uses_selected_tracks_return_even_from_an_empty_master() {
        let mut d = Designer::default();
        d.model.wires.clear();
        d.model.nodes.truncate(1);
        d.model
            .set_code(0, "lastfx a,b; audioout l,r; l=0.25+a*0.5; r=-0.125+b*0.5;")
            .unwrap();
        let bus = Bus::new();
        let mut pool = d.model.build(48000).unwrap();
        let mut transport = crate::preview::Transport::default();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        let layout = Layout::new(&d.tracker, d.canvas.width as i32, d.canvas.bottom as i32);
        click(
            &mut d,
            &bus,
            layout.dest(true) + 10,
            TOP + RETURN_Y + 10,
            false,
        );
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        let mut next = || {
            let mut frame = [0f32; 2];
            bus.render_with_transport(&mut pool, &mut frame, 2, &mut transport);
            frame
        };
        assert_eq!(next(), [0.25, -0.125]);
        assert_eq!(next(), [0.375, -0.1875]);
        click(&mut d, &bus, LEFT + 40, TOP + ROW + 10, false);
        assert_eq!(next(), [0.25, -0.125]);
        click(&mut d, &bus, LEFT + 40, TOP + 10, false);
        assert_eq!(next(), [0.375, -0.1875]);
    }

    // SPEC.md §10 – Audio Input och föregående utgång, §4 – Routing i trackern
    #[test]
    fn last_fx_selects_master_and_self_independently_of_send_and_locks_during_playback() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        key(&mut d, &bus, Key::F4);
        let layout = Layout::new(&d.tracker, d.canvas.width as i32, d.canvas.bottom as i32);
        let x = layout.dest(true) + 10;
        let fx = layout.dest(false) + 10;
        let y = TOP + RETURN_Y + 10;
        click(&mut d, &bus, x, y + ROW, false);
        assert_eq!(d.tracker.col / 3, 1);
        assert_eq!(d.tracker.project.track_return(1), Some(0));
        assert!(d.tracker.project.needs_preview_routing());
        click(&mut d, &bus, x, y + ROW, false);
        assert_eq!(d.tracker.project.track_return(1), None);
        click(&mut d, &bus, layout.split + 40, layout.bottom - 34, false);
        click(&mut d, &bus, x, y, true);
        click(&mut d, &bus, fx, y, true);
        click(&mut d, &bus, fx, y + ROW, true);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        click(&mut d, &bus, x, y, false);
        click(&mut d, &bus, fx, y, false);
        click(&mut d, &bus, fx, y + ROW, false);
        let p = &d.tracker.project;
        assert_eq!(p.track_return(0), Some(1));
        assert_eq!(p.lane_return(0), Some(1));
        assert_eq!(p.lane_return(1), Some(1));
        assert_eq!(p.tracks()[0].destination, MASTER);
        assert_eq!(p.lanes()[1].destination, Some(MASTER));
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
        d.mouse = [734., 16.];
        d.tracker_click(&bus, 48000, &mut Keyboard::default())
            .unwrap();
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
