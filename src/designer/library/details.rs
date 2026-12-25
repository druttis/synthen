use super::*;
use crate::{designer::draw::button, screen::*};
use model::{Artwork, Metadata};

pub(super) struct Details {
    pub(super) index: usize,
    text: Vec<char>,
    cursor: usize,
    artwork: Option<Artwork>,
    error: String,
}

impl Library {
    pub(in crate::designer) fn begin_details(&mut self, mouse: Point) -> bool {
        if self.quick || self.details.is_some() {
            return false;
        }
        let Some(hit) = self.hit(mouse) else {
            return false;
        };
        let index = self.hits[hit];
        let data = &self.entries[index].metadata;
        let text: Vec<char> = data.tags.join(", ").chars().collect();
        self.details = Some(Details {
            index,
            cursor: text.len(),
            text,
            artwork: data.artwork.clone(),
            error: String::new(),
        });
        self.cursor = hit;
        true
    }
}

impl Details {
    pub(super) fn draw(&self, s: &mut Screen, e: &Entry) {
        s.text(40, 32, "LIBRARY  /  EDIT MODULE", 1, GREEN);
        s.text(40, 62, &format!("{:.56}", e.name), 2, TEXT);
        button(s, 812, 24, 120, "ESC CANCEL", false);
        button(s, 944, 24, 132, "ENTER APPLY", true);
        s.rect(40, 110, 368, 288, PANEL);
        s.text(
            58,
            128,
            if self.artwork.is_some() {
                "CUSTOM THUMBNAIL"
            } else {
                "AUTO THUMBNAIL"
            },
            1,
            GREEN,
        );
        s.rect(58, 152, 332, 222, BG);
        if let Some(art) = &self.artwork {
            thumbnail::draw_art(s, art, 64, 160, 320, 206);
        } else {
            e.thumbnail().draw(s, 64, 160, 320, 206);
        }
        button(s, 40, 414, 200, "CHOOSE PNG / JPEG", false);
        button(s, 250, 414, 158, "AUTO", false);
        s.text(446, 124, "TAGS   /   COMMA SEPARATED", 1, GREEN);
        s.text(446, 147, "12 tags max, 24 characters each", 1, DIM);
        s.rect(446, 174, 630, 142, PANEL);
        for (i, line) in self.text.chunks(74).enumerate() {
            s.text(
                462,
                190 + i as i32 * 24,
                &line.iter().collect::<String>(),
                1,
                TEXT,
            );
        }
        s.rect(
            461 + (self.cursor % 74) as i32 * 8,
            187 + (self.cursor / 74) as i32 * 24,
            2,
            14,
            GREEN,
        );
        button(s, 446, 330, 132, "CLEAR TAGS", false);
        s.text(
            446,
            406,
            match e.source {
                Source::Project(_) => "Stored with the patch and shared by linked instances.",
                Source::File(_) => {
                    "Session only. Insert to copy into the patch. Source file unchanged."
                }
                Source::Factory(_) => "Session only. Factory defaults remain unchanged.",
            },
            1,
            DIM,
        );
        s.text(40, 474, &format!("{:.128}", self.error), 1, GOLD);
    }

    fn import(&mut self, path: &Path) {
        match Artwork::load(path) {
            Ok(art) => {
                self.artwork = Some(art);
                self.error.clear();
            }
            Err(err) => self.error = err,
        }
    }
}

impl Designer {
    pub(super) fn edit_details(
        &mut self,
        keys: &mut Keyboard,
        clicked: bool,
        bus: &Bus,
    ) -> Result<(), String> {
        let mut d = self.library.details.take().unwrap();
        let mut apply = false;
        for event in keys.library_events() {
            match event {
                Input::Key(Key::Escape, true) => return Ok(()),
                Input::Key(Key::Enter, true) => {
                    apply = true;
                    break;
                }
                Input::Key(Key::Home, true) => d.cursor = 0,
                Input::Key(Key::End, true) => d.cursor = d.text.len(),
                Input::Key(Key::Left, true) => d.cursor = d.cursor.saturating_sub(1),
                Input::Key(Key::Right, true) => d.cursor = (d.cursor + 1).min(d.text.len()),
                Input::Key(Key::Backspace, true) if d.cursor > 0 => {
                    d.cursor -= 1;
                    d.text.remove(d.cursor);
                }
                Input::Key(Key::Delete, true) if d.cursor < d.text.len() => {
                    d.text.remove(d.cursor);
                }
                Input::Character(ch) if !ch.is_control() => {
                    if d.text.len() < 360 {
                        d.text.insert(d.cursor, ch);
                        d.cursor += 1;
                    } else {
                        d.error = "Tag editor is full".into();
                    }
                }
                _ => {}
            }
        }
        if clicked && !apply {
            match (self.mouse[0] as i32, self.mouse[1] as i32) {
                (812..932, 24..56) => return Ok(()),
                (944..1076, 24..56) => apply = true,
                (40..240, 414..446) => {
                    bus.send(Event::ReleaseKeyboard);
                    keys.reset();
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Image", &["png", "jpg", "jpeg"])
                        .pick_file()
                    {
                        d.import(&path);
                    }
                    self.left = false;
                }
                (250..408, 414..446) => {
                    d.artwork = None;
                    d.error.clear();
                }
                (446..578, 330..362) => {
                    d.text.clear();
                    d.cursor = 0;
                    d.error.clear();
                }
                (x @ 446..1076, y @ 174..316) => {
                    let row = (y - 182).max(0) / 24;
                    let col = ((x - 458) / 8).clamp(0, 73);
                    d.cursor = ((row * 74 + col) as usize).min(d.text.len());
                }
                _ => {}
            }
        }
        if apply {
            match Metadata::parse_tags(&d.text.iter().collect::<String>()) {
                Ok(tags) => {
                    let data = Metadata {
                        tags,
                        artwork: d.artwork,
                    };
                    let e = &mut self.library.entries[d.index];
                    match e.source {
                        Source::Project(id) => {
                            self.model.set_metadata(id, data);
                            self.library.refresh(&self.model);
                        }
                        _ => {
                            if let Some(g) = e.model.groups.first_mut() {
                                g.metadata = data.clone();
                            }
                            e.metadata = data;
                            self.library.search();
                        }
                    }
                    self.library.notice.clear();
                    return Ok(());
                }
                Err(err) => d.error = err,
            }
        }
        self.library.details = Some(d);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn input(d: &mut Designer, text: &str, key: Key) {
        let mut keys = Keyboard::default();
        let mut events: Vec<_> = text.chars().map(Input::Character).collect();
        events.push(Input::Key(key, true));
        keys.inject(&events);
        d.library_input(&mut keys, false, 0., &Bus::new(), 48000)
            .unwrap();
    }

    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn embedded_art_and_tags_follow_nested_shared_groups_across_files() {
        let mut d = Designer::default();
        let child = d.model.group(&[0, 2], &[]).unwrap();
        let root = d.model.group(&[1], &[child]).unwrap();
        let peer = d.model.instance(root, 240., 0.).unwrap();
        let sibling = d.model.members(peer).1[0];
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("art.png");
        RgbImage::from_pixel(100, 50, Rgb([255, 0, 255]))
            .save(&path)
            .unwrap();
        d.open_library(false);
        d.library.filter = 3;
        d.library.search();
        assert!(d.library.begin_details([60., 144.]));
        let draft = d.library.details.as_mut().unwrap();
        draft.import(&path);
        std::fs::remove_file(&path).unwrap();
        draft.import(&path);
        assert!(draft.artwork.is_some() && !draft.error.is_empty());
        input(&mut d, "  Mörk , bas ,, MÖRK, ", Key::Enter);
        let data = &d.model.groups[child].metadata;
        assert_eq!(data.tags, ["Mörk", "bas"]);
        assert_eq!(d.model.groups[sibling].metadata, *data);
        assert!(d.model.groups[root].metadata == Metadata::default());
        d.library.query = "MÖRK".into();
        d.library.search();
        assert_eq!(d.library.hits.len(), 2);
        let mut screen = Screen::new(vec![0.; 640]);
        d.draw(&mut screen);
        assert_eq!(screen.pixels[170 * W + 120], 0xff00ff);
        assert!(
            !screen
                .pixels
                .as_chunks::<W>()
                .0
                .iter()
                .any(|row| row[750..].contains(&0xff00ff))
        );
        d.model.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), d.model);
        let module = d.model.module(child).unwrap();
        module.save(&path).unwrap();
        let mut target = Model::default();
        let id = target
            .insert_module(&Model::load(&path).unwrap(), None, 0., 0.)
            .unwrap();
        assert_eq!(target.groups[id].metadata, *data);
        assert!(d.library.begin_details([60., 144.]));
        d.mouse = [280., 430.];
        d.library_input(&mut Keyboard::default(), true, 0., &Bus::new(), 48000)
            .unwrap();
        input(&mut d, "", Key::Enter);
        assert!(d.model.groups[child].metadata.artwork.is_none());
        assert!(d.model.groups[sibling].metadata.artwork.is_none());
    }

    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn cancel_and_limits_preserve_factory_settings() {
        let mut d = Designer::default();
        d.open_library(false);
        d.library.list = true;
        assert!(d.library.begin_details([44., 122.]));
        input(&mut d, &"x".repeat(25), Key::Enter);
        assert!(d.library.details.is_some());
        input(&mut d, "", Key::Escape);
        assert!(d.library.open);
        assert!(d.library.entries[0].metadata.tags.is_empty());
        assert!(Metadata::parse_tags("a,b,c,d,e,f,g,h,i,j,k,l,m").is_err());
        assert!(d.library.begin_details([44., 122.]));
        input(&mut d, "rund", Key::Enter);
        d.open_library(true);
        d.library.query = "RUND".into();
        d.library.search();
        assert_eq!(d.library.hits, [0]);
    }

    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn session_edits_transfer_to_inserted_module_without_overwriting_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("my.json");
        let mut m = Model::default();
        let id = m.group(&[0, 2], &[]).unwrap();
        let original = m.module(id).unwrap();
        original.save(&path).unwrap();
        let mut d = Designer::default();
        d.open_library(false);
        d.library.add_file(&path).unwrap();
        d.library.filter = 4;
        d.library.search();
        assert!(d.library.begin_details([44., 122.]));
        input(&mut d, "custom", Key::Enter);
        input(&mut d, "", Key::Enter);
        assert_eq!(d.model.groups[0].metadata.tags, ["custom"]);
        assert_eq!(Model::load(&path).unwrap(), original);
    }
}
