use super::{
    center, fill, hex, hue, hue_position, outline, parse_color, rgba, Action, GridRenderer, Panel, Rect, Ui, AMBER,
    EDGE, INK, MUTED, RAIN, TEXT,
};
use crate::rgb::hue::{Change, Edit, Hue, Room};
use crate::text::fit;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slider {
    Brightness,
    Color,
    Kelvin,
}

impl Slider {
    pub(super) fn position(self, room: &Room) -> f32 {
        match self {
            Self::Brightness => room.brightness.unwrap_or(0.0) / 100.0,
            Self::Color => room.color.as_deref().and_then(parse_color).map_or(0.0, hue_position),
            Self::Kelvin => room.kelvin_range.map_or(0.0, |[lo, hi]| {
                room.kelvin.unwrap_or(lo).saturating_sub(lo) as f32 / hi.saturating_sub(lo).max(1) as f32
            }),
        }
        .clamp(0.0, 1.0)
    }

    fn change(self, room: &Room, t: f32) -> Option<Change> {
        Some(match self {
            Self::Brightness => Change::Brightness((t * 100.0).round().max(1.0) as u8),
            Self::Color if room.can_color => Change::Color(hue(t.min(359.9 / 360.0))),
            Self::Kelvin => {
                let [lo, hi] = room.kelvin_range.filter(|[lo, hi]| hi >= lo)?;
                Change::Kelvin(lo + ((hi - lo) as f32 * t).round() as u32)
            }
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum RoomAction {
    Room(bool),
    Page(bool),
    Scenes,
    Scene(usize),
    Power,
    Follow,
    OffWithPc,
    Slide(Slider),
}

impl Panel {
    pub(super) fn reset_rooms(&mut self) {
        self.hue_state = Default::default();
        self.visible_scenes.clear();
        self.room_page = 0;
        self.scene_list = false;
    }

    pub(super) fn check_room_selection(&mut self, previous: Option<String>) {
        if previous != self.hue_state.selected || !self.hue_state.reported.ok {
            self.hits.retain(|(_, a)| !matches!(a, Action::Room(_)));
            if matches!(self.focus, Some(Action::Room(_))) {
                self.focus = None;
            }
            self.room_page = 0;
            self.scene_list = false;
            if matches!(self.drag, Some((_, Action::Room(_)))) {
                self.drag = None;
                self.hue_state.dragging = None;
            }
        }
    }

    pub(super) fn replace_hue(&mut self, hue: Hue) {
        let selected = self.hue_state.selected.clone();
        self.hue_state.replace(hue);
        self.check_room_selection(selected);
    }

    pub(super) fn send_room_edit(&mut self, edit: Edit) {
        if self.session.as_ref().is_some_and(|s| s.hue(edit.clone())) {
            self.hue_state.pending.push_back(edit);
            self.hue_state.error = None;
        } else {
            self.hue_state.error = Some("변경을 보내지 못했어요. 다시 시도하세요".into());
        }
    }

    pub(super) fn adjust_room(&mut self, slider: Slider, t: f32) {
        let Some(room) = self.hue_state.selected_room() else {
            return;
        };
        if let Some(change) = slider.change(&room, t) {
            self.hue_state.dragging = Some(Edit { room: room.id, change });
        }
    }

    pub(super) fn room_action(&mut self, action: RoomAction) {
        let Some(room) = self.hue_state.selected_room() else {
            return;
        };
        let change = match action {
            RoomAction::Room(next) => {
                let rooms = &self.hue_state.reported.rooms;
                let Some(i) = rooms.iter().position(|r| r.id == room.id) else {
                    return;
                };
                let next = if next { i + 1 } else { i + rooms.len() - 1 };
                self.hue_state.selected = Some(rooms[next % rooms.len()].id.clone());
                self.room_page = 0;
                self.scene_list = false;
                self.focus = None;
                return;
            }
            RoomAction::Page(next) => {
                self.room_page = if next { self.room_page + 1 } else { self.room_page.saturating_sub(1) };
                self.focus = None;
                return;
            }
            RoomAction::Scenes => {
                self.scene_list = !self.scene_list;
                self.room_page = 0;
                self.focus = None;
                return;
            }
            RoomAction::Scene(i) => {
                let Some(id) = self.visible_scenes.get(i) else { return };
                let Some(scene) = room.scenes.iter().find(|s| s.id == *id) else {
                    return;
                };
                self.scene_list = false;
                self.room_page = 0;
                self.focus = None;
                Change::Scene(scene.id.clone())
            }
            RoomAction::Power => Change::On(!room.on),
            RoomAction::Follow => Change::Follow(!room.follow),
            RoomAction::OffWithPc => Change::OffWithPc(!room.off_with_pc),
            RoomAction::Slide(_) => return,
        };
        self.send_room_edit(Edit { room: room.id, change });
    }

    fn room_button(
        &mut self,
        g: &mut GridRenderer,
        ui: &mut Ui,
        r: Rect,
        label: &str,
        selected: bool,
        action: RoomAction,
    ) {
        fill(g, r, 8.0, if selected { crate::glass::LIT } else { crate::glass::FILL });
        if selected {
            outline(g, r, 8.0, RAIN);
        }
        let label = fit(g, ui, label, 12.5, true, r.2 - 8.0);
        center(g, ui, r, &label, 12.5, if selected { RAIN } else { TEXT }, true);
        self.hit(g, r, Action::Room(action));
    }

    fn room_slider(&mut self, g: &mut GridRenderer, ui: &mut Ui, r: Rect, slider: Slider, room: &Room) {
        let (x, y, w, h) = r;
        let (label, value) = match slider {
            Slider::Brightness => ("밝기", room.brightness.map(|v| format!("{v:.0}%"))),
            Slider::Color => ("색상", room.color.as_deref().and_then(parse_color).map(|c| format!("#{}", hex(c)))),
            Slider::Kelvin => ("색 온도", room.kelvin.map(|k| format!("{k} K"))),
        };
        let ty = y + (h - 12.0) * 0.5;
        ui.draw(g, x, ty, label, 12.0, MUTED, true);
        let value_text = value.as_deref().unwrap_or("—");
        let tw = ui.measure(g, value_text, 11.5, true);
        ui.draw(g, x + w - tw, ty, value_text, 11.5, TEXT, true);
        let bar = (x + 48.0, y + h * 0.5 - 4.0, w - 112.0, 8.0);
        let pos = slider.position(room);
        match slider {
            Slider::Brightness => {
                fill(g, bar, 4.0, crate::glass::FIELD);
                if pos > 0.0 {
                    fill(g, (bar.0, bar.1, bar.2 * pos, bar.3), 4.0, RAIN);
                }
            }
            Slider::Color | Slider::Kelvin => {
                for i in 0..32 {
                    let t = i as f32 / 31.0;
                    let c = if slider == Slider::Color {
                        hue(t)
                    } else {
                        [255 - (63.0 * t) as u8, 177 + (40.0 * t) as u8, 107 + (148.0 * t) as u8]
                    };
                    g.rect(bar.0 + i as f32 * bar.2 / 32.0, bar.1, bar.2 / 32.0 + 0.2, bar.3, rgba(c));
                }
            }
        }
        if value.is_some() {
            let marker = (bar.0 + pos * (bar.2 - 6.0), bar.1 - 3.0, 6.0, 14.0);
            fill(g, marker, 3.0, TEXT);
            outline(g, marker, 3.0, INK);
        }
        self.hit(g, (bar.0, y, bar.2, h), Action::Room(RoomAction::Slide(slider)));
    }

    pub(super) fn rooms(
        &mut self,
        g: &mut GridRenderer,
        ui: &mut Ui,
        (x, y, w, h): Rect,
        compact: bool,
        hint: Option<&str>,
    ) {
        self.visible_scenes.clear();
        let Some(room) = self.hue_state.selected_room() else {
            let hue = &self.hue_state.reported;
            let label = if hue.ok {
                "등록된 방이 없어요"
            } else if self.data.is_none() && self.error.is_none() && hint.is_none() {
                "방 조명 상태를 기다리고 있어요"
            } else {
                "연결 안 됨"
            };
            ui.draw(g, x, y + 6.0, label, 16.0, TEXT, true);
            let detail = hint.or(self.error.as_deref()).unwrap_or(&hue.error);
            let detail = fit(g, ui, detail, 12.0, false, w);
            ui.draw(g, x, y + 34.0, &detail, 12.0, MUTED, false);
            return;
        };
        let rooms = &self.hue_state.reported.rooms;
        let idx = rooms.iter().position(|r| r.id == room.id).unwrap_or(0);
        let count = rooms.len();
        let kind = if room.kind == "zone" { "구역" } else { "방" };
        ui.draw(g, x, y, &format!("{kind}  {} / {count}", idx + 1), 10.5, MUTED, true);
        let title = fit(g, ui, &room.name, 19.0, true, w - 145.0);
        ui.draw(g, x, y + 16.0, &title, 19.0, TEXT, true);
        if count > 1 {
            self.room_button(g, ui, (x + w - 136.0, y + 7.0, 27.0, 27.0), "‹", false, RoomAction::Room(false));
            self.room_button(g, ui, (x + w - 105.0, y + 7.0, 27.0, 27.0), "›", false, RoomAction::Room(true));
        }
        self.room_button(
            g,
            ui,
            (x + w - 66.0, y + 7.0, 66.0, 27.0),
            if room.on { "켜짐" } else { "꺼짐" },
            room.on,
            RoomAction::Power,
        );
        let top = y + 45.0;
        let line = if compact { 26.0 } else { 34.0 };
        g.rect(x, top - 4.0, w, 1.0, EDGE);
        enum Row {
            Slider(Slider),
            Scenes,
            Policies,
            Lights,
            Lamp(usize),
            ScenePair(usize),
        }
        let mut rows = Vec::new();
        if self.scene_list {
            rows.push(Row::Scenes);
            rows.extend((0..room.scenes.len()).step_by(2).map(Row::ScenePair));
        } else {
            rows.push(Row::Slider(Slider::Brightness));
            if room.can_color {
                rows.push(Row::Slider(Slider::Color));
            }
            if room.kelvin_range.is_some() {
                rows.push(Row::Slider(Slider::Kelvin));
            }
            rows.extend([Row::Scenes, Row::Policies, Row::Lights]);
            rows.extend((0..room.lights.len()).map(Row::Lamp));
        }
        let footer = self.hue_state.error.as_ref().map_or(0.0, |_| 18.0);
        let available = (y + h - top - footer).max(0.0);
        let paginate = rows.len() as f32 * line > available;
        let per_page = ((available - if paginate { 28.0 } else { 0.0 }) / line).floor().max(1.0) as usize;
        let pages = rows.len().div_ceil(per_page);
        self.room_page = self.room_page.min(pages - 1);
        let half = (w - 6.0) * 0.5;
        for (offset, row) in rows.iter().skip(self.room_page * per_page).take(per_page).enumerate() {
            let yy = top + offset as f32 * line;
            let r = (x, yy + 2.0, w, line - 4.0);
            match row {
                Row::Slider(slider) => self.room_slider(g, ui, r, *slider, &room),
                Row::Scenes => {
                    if self.scene_list {
                        self.room_button(g, ui, r, "‹  방 조명으로", false, RoomAction::Scenes);
                    } else if room.scenes.is_empty() {
                        ui.draw(g, x, yy + 7.0, "등록된 장면 없음", 12.0, MUTED, false);
                    } else {
                        let active = room.scenes.iter().find(|s| s.active).map_or("선택", |s| s.name.as_str());
                        self.room_button(g, ui, r, &format!("장면   {active}    ›"), false, RoomAction::Scenes);
                    }
                }
                Row::ScenePair(i) => {
                    for (j, scene) in room.scenes[*i..].iter().take(2).enumerate() {
                        let target = self.visible_scenes.len();
                        self.visible_scenes.push(scene.id.clone());
                        self.room_button(
                            g,
                            ui,
                            (x + j as f32 * (half + 6.0), r.1, half, r.3),
                            &scene.name,
                            scene.active,
                            RoomAction::Scene(target),
                        );
                    }
                }
                Row::Policies => {
                    self.room_button(
                        g,
                        ui,
                        (x, r.1, half, r.3),
                        if room.follow { "PC 색 따라가기 · 켜짐" } else { "PC 색 따라가기 · 꺼짐" },
                        room.follow,
                        RoomAction::Follow,
                    );
                    self.room_button(
                        g,
                        ui,
                        (x + half + 6.0, r.1, half, r.3),
                        if room.off_with_pc { "PC 따라 끄기 · 켜짐" } else { "PC 따라 끄기 · 꺼짐" },
                        room.off_with_pc,
                        RoomAction::OffWithPc,
                    );
                }
                Row::Lights => {
                    ui.draw(g, x, yy + 9.0, &format!("조명  {}", room.lights.len()), 12.0, MUTED, true);
                    g.rect(x + 55.0, yy + line * 0.5, w - 55.0, 1.0, EDGE);
                }
                Row::Lamp(i) => {
                    let lamp = &room.lights[*i];
                    let color = lamp.color.as_deref().and_then(parse_color);
                    let mut status = if lamp.on { "켜짐" } else { "꺼짐" }.to_string();
                    if let Some(b) = lamp.brightness {
                        status.push_str(&format!("  {b:.0}%"));
                    }
                    if let Some(k) = lamp.kelvin {
                        status.push_str(&format!("  {k} K"));
                    }
                    if let Some(c) = color {
                        status.push_str(&format!("  #{}", hex(c)));
                    }
                    let sw = ui.measure(g, &status, 11.0, false);
                    let ty = yy + (line - 12.0) * 0.5;
                    fill(g, (x, ty + 2.0, 9.0, 9.0), 4.5, if lamp.on { color.map_or(RAIN, rgba) } else { EDGE });
                    let name =
                        if lamp.gradient { format!("{} · 그라데이션", lamp.name) } else { lamp.name.clone() };
                    let name = fit(g, ui, &name, 12.0, true, w - sw - 22.0);
                    ui.draw(g, x + 16.0, ty, &name, 12.0, TEXT, true);
                    ui.draw(g, x + w - sw, ty, &status, 11.0, MUTED, false);
                }
            }
        }
        if paginate {
            let py = y + h - footer - 25.0;
            if self.room_page > 0 {
                self.room_button(g, ui, (x, py, 46.0, 24.0), "이전", false, RoomAction::Page(false));
            }
            center(
                g,
                ui,
                (x + 48.0, py, w - 96.0, 24.0),
                &format!("{} / {pages}", self.room_page + 1),
                11.0,
                MUTED,
                false,
            );
            if self.room_page + 1 < pages {
                self.room_button(g, ui, (x + w - 46.0, py, 46.0, 24.0), "다음", false, RoomAction::Page(true));
            }
        }
        if let Some(err) = &self.hue_state.error {
            let label = fit(g, ui, err, 11.0, false, w);
            ui.draw(g, x, y + h - 14.0, &label, 11.0, AMBER, false);
        }
    }
}
