use serde::Deserialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::VecDeque;

use super::{hex, parse_color, Color};

#[derive(Clone, Default, Deserialize)]
pub struct Hue {
    pub ok: bool,
    #[serde(default)]
    pub error: String,
    pub rooms: Vec<Room>,
}

#[derive(Clone, Deserialize)]
pub struct Room {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub on: bool,
    pub brightness: Option<f32>,
    pub color: Option<String>,
    pub kelvin: Option<u32>,
    pub can_color: bool,
    pub kelvin_range: Option<[u32; 2]>,
    pub follow: bool,
    pub off_with_pc: bool,
    pub lights: Vec<Light>,
    pub scenes: Vec<Scene>,
}

#[derive(Clone, Deserialize)]
pub struct Light {
    pub name: String,
    pub on: bool,
    pub brightness: Option<f32>,
    pub color: Option<String>,
    pub kelvin: Option<u32>,
    pub gradient: bool,
}

#[derive(Clone, Deserialize)]
pub struct Scene {
    pub id: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    On(bool),
    Brightness(u8),
    Color(Color),
    Kelvin(u32),
    Scene(String),
    Follow(bool),
    OffWithPc(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub room: String,
    pub change: Change,
}

impl Edit {
    pub fn request(&self) -> Value {
        let (field, value) = match &self.change {
            Change::On(v) => ("on", json!(v)),
            Change::Brightness(v) => ("brightness", json!(v)),
            Change::Color(v) => ("color", json!(hex(*v).to_ascii_lowercase())),
            Change::Kelvin(v) => ("kelvin", json!(v)),
            Change::Scene(v) => ("scene", json!(v)),
            Change::Follow(v) => ("follow", json!(v)),
            Change::OffWithPc(v) => ("off_with_pc", json!(v)),
        };
        json!({"op":"hue", "room":self.room, (field):value})
    }

    fn preview(&self, room: &mut Room) {
        match &self.change {
            Change::On(v) => room.on = *v,
            Change::Brightness(v) => room.brightness = Some(f32::from(*v)),
            Change::Color(v) => {
                room.color = Some(hex(*v));
                room.kelvin = None;
            }
            Change::Kelvin(v) => {
                room.kelvin = Some(*v);
                room.color = None;
            }
            Change::Scene(id) => {
                for scene in &mut room.scenes {
                    scene.active = scene.id == *id;
                }
            }
            Change::Follow(v) => room.follow = *v,
            Change::OffWithPc(v) => room.off_with_pc = *v,
        }
    }
}

#[derive(Default)]
pub struct Controls {
    pub reported: Hue,
    pub selected: Option<String>,
    pub pending: VecDeque<Edit>,
    pub dragging: Option<Edit>,
    pub error: Option<String>,
}

impl Controls {
    pub fn replace(&mut self, hue: Hue) {
        if !hue.ok || !hue.rooms.iter().any(|r| Some(&r.id) == self.selected.as_ref()) {
            self.dragging = None;
            self.selected = hue.rooms.first().map(|r| r.id.clone());
        }
        self.reported = hue;
    }

    pub fn received(&mut self, result: Result<Hue, String>) {
        self.pending.pop_front();
        match result {
            Ok(hue) => {
                self.error = None;
                self.replace(hue);
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn room(&self, id: &str) -> Option<Cow<'_, Room>> {
        if !self.reported.ok {
            return None;
        }
        let mut room = Cow::Borrowed(self.reported.rooms.iter().find(|r| r.id == id)?);
        // Polls and earlier replies can arrive between pointer events.
        for edit in self.pending.iter().chain(&self.dragging).filter(|e| e.room == id) {
            edit.preview(room.to_mut());
        }
        Some(room)
    }

    pub fn selected_room(&self) -> Option<Room> {
        self.room(self.selected.as_deref()?).map(Cow::into_owned)
    }

    pub fn game_light(&self) -> [f32; 4] {
        let Some(game) = self.reported.rooms.iter().find(|r| r.kind == "room" && r.name == "게임방") else {
            return [0.0; 4];
        };
        let Some(room) = self.room(&game.id).filter(|r| r.on) else {
            return [0.0; 4];
        };
        let color = room.color.as_deref().and_then(parse_color).unwrap_or_else(|| {
            let cool = (room.kelvin.unwrap_or(4000) as f32 - 2000.0).clamp(0.0, 4500.0) / 4500.0;
            [255, (160.0 + 95.0 * cool) as u8, (88.0 + 167.0 * cool) as u8]
        });
        let [r, g, b] = color.map(|v| f32::from(v) / 255.0);
        [r, g, b, room.brightness.unwrap_or(100.0).clamp(0.0, 100.0) / 100.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bridge(brightness: u8) -> Hue {
        serde_json::from_value(json!({"ok":true, "error":"", "rooms":[{
            "id":"game", "kind":"room", "name":"게임방", "on":true, "brightness":brightness,
            "color":"ff8000", "kelvin":null, "can_color":true, "kelvin_range":[2000,6500],
            "follow":false, "off_with_pc":false, "lights":[], "scenes":[]
        }]}))
        .unwrap()
    }

    fn edit(change: Change) -> Edit {
        Edit { room: "game".into(), change }
    }

    #[test]
    fn wire_writes_only_the_changed_field() {
        for (change, field, value) in [
            (Change::On(false), "on", json!(false)),
            (Change::Brightness(1), "brightness", json!(1)),
            (Change::Color([255, 0, 74]), "color", json!("ff004a")),
            (Change::Kelvin(4200), "kelvin", json!(4200)),
            (Change::Scene("scene-id".into()), "scene", json!("scene-id")),
            (Change::Follow(true), "follow", json!(true)),
            (Change::OffWithPc(true), "off_with_pc", json!(true)),
        ] {
            assert_eq!(edit(change).request(), json!({"op":"hue","room":"game",(field):value}));
        }
    }

    #[test]
    fn drag_and_queued_edits_survive_earlier_replies() {
        let mut c = Controls::default();
        c.replace(bridge(35));
        c.pending.push_back(edit(Change::Brightness(50)));
        c.pending.push_back(edit(Change::Brightness(75)));
        c.dragging = Some(edit(Change::Brightness(98)));
        c.replace(bridge(35));
        assert_eq!(c.selected_room().unwrap().brightness, Some(98.0));
        c.received(Ok(bridge(50)));
        assert_eq!(c.game_light()[3], 0.98);
        c.dragging = None;
        assert_eq!(c.game_light()[3], 0.75);
        c.received(Err("rejected".into()));
        assert_eq!(c.game_light()[3], 0.50);
        assert!(c.error.is_some());
    }

    #[test]
    fn selections_follow_room_ids_and_only_the_game_room_lights_the_desk() {
        let mut c = Controls::default();
        let mut hue = bridge(80);
        let mut other = hue.rooms[0].clone();
        other.id = "dining".into();
        other.name = "식사".into();
        other.on = false;
        hue.rooms.insert(0, other);
        c.replace(hue.clone());
        assert_eq!(c.selected.as_deref(), Some("dining"));
        c.pending.push_back(Edit { room: "dining".into(), change: Change::On(true) });
        assert_eq!(c.game_light()[3], 0.8);
        hue.rooms.reverse();
        c.replace(hue.clone());
        assert_eq!(c.selected.as_deref(), Some("dining"));
        c.pending.push_back(edit(Change::On(false)));
        assert_eq!(c.game_light(), [0.0; 4]);
        hue.rooms.remove(0);
        c.replace(hue);
        assert_eq!(c.game_light(), [0.0; 4]);
        c.replace(Hue::default());
        assert!(c.selected_room().is_none());
    }
}
