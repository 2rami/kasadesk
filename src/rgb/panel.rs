mod devices;
mod rooms;

use std::sync::Arc;
use std::time::{Duration, Instant};

use kasa_gridview::GridRenderer;
use winit::keyboard::KeyCode;

use super::controls::{video_address, Edit};
use super::hue::Controls;
use rooms::RoomAction;
use super::{hex, parse_color, Color, Target, Fan, LightPart, Session, Snapshot, Update, NAMES};
use crate::text::Ui;

type Rect = (f32, f32, f32, f32);
use crate::glass::{self, Chip, Icon, Lead, FILL, LIT};
use crate::theme::{CHARCOAL, CLOUD as TEXT, EDGE, INK, MIST as MUTED, RAIN, SUN as AMBER};
const LCD: &str = "kasadesk:kraken-lcd";
const PALETTE: [Color; 8] = [
    [255, 244, 226],
    [255, 187, 112],
    [244, 119, 105],
    [222, 146, 223],
    [161, 149, 245],
    [103, 174, 254],
    [112, 227, 223],
    [147, 228, 168],
];
fn rgba(c: Color) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}
fn hue(t: f32) -> Color {
    let h = t.rem_euclid(1.0) * 6.0;
    let up = (h.fract() * 255.0).round() as u8;
    let down = 255 - up;
    match h as u8 {
        0 => [255, up, 0],
        1 => [down, 255, 0],
        2 => [0, 255, up],
        3 => [0, down, 255],
        4 => [up, 0, 255],
        _ => [255, 0, down],
    }
}

fn hue_position(c: Color) -> f32 {
    let [r, g, b] = c.map(f32::from);
    let peak = r.max(g).max(b);
    let span = peak - r.min(g).min(b);
    if span == 0.0 {
        return 0.0;
    }
    let sector = if peak == r {
        (g - b) / span
    } else if peak == g {
        2.0 + (b - r) / span
    } else {
        4.0 + (r - g) / span
    };
    sector.rem_euclid(6.0) / 6.0
}

fn inside((x, y, w, h): Rect, (px, py): (f32, f32)) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}
fn fill(g: &mut GridRenderer, (x, y, w, h): Rect, r: f32, c: [u8; 4]) {
    g.round_rect_fill(x, y, w, h, r, c)
}
fn outline(g: &mut GridRenderer, (x, y, w, h): Rect, r: f32, c: [u8; 4]) {
    g.round_rect_stroke(x, y, w, h, r, 1.0, c)
}
fn center(g: &mut GridRenderer, ui: &mut Ui, r: Rect, t: &str, sz: f32, col: [u8; 4], bold: bool) {
    let w = ui.measure(g, t, sz, bold);
    ui.draw(g, r.0 + (r.2 - w) * 0.5, r.1 + (r.3 - sz) * 0.5, t, sz, col, bold);
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Fans,
    Pc,
    Ram,
    Graphics,
    Speaker,
    Rooms,
    Cooling,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Open,
    Close,
    Tab(Tab),
    Room(RoomAction),
    ScreenMode(&'static str),
    LightMode(&'static str),
    VideoUrl,
    Sound,
    Play,
    Revert,
    Fan(usize),
    Swatch(usize),
    Hue,
    Brightness,
    Hex,
    Apply,
    Release,
}
enum PendingEdit {
    Mode,
    Video,
    Color(usize, String),
}

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub data: Option<Arc<Snapshot>>,
    pub generation: u64,
    session: Option<Session>,
    retry: Option<Instant>,
    target: Option<Target>,
    error: Option<String>,
    tab: Tab,
    fan: usize,
    pending: Option<(Tab, PendingEdit)>,
    rejected: Option<Tab>,
    video_url: String,
    editing_url: bool,
    replace_url: bool,
    video_sound: Option<bool>,
    hue_state: Controls,
    room_page: usize,
    scene_list: bool,
    visible_scenes: Vec<String>,
    draft: String,
    edited: bool,
    typing: bool,
    replace_hex: bool,
    hits: Vec<(Rect, Action)>,
    body: Option<Rect>,
    focus: Option<Action>,
    upload: bool,
    drag: Option<(Rect, Action)>,
    bright_color: Option<Color>,
}
impl Panel {
    fn set_target(&mut self, target: Option<Target>) -> bool {
        if self.target == target {
            return false;
        }
        self.session = None;
        self.target = target;
        self.video_url.clear();
        self.editing_url = false;
        self.video_sound = None;
        self.rejected = None;
        self.reset_rooms();
        self.generation = self.generation.wrapping_add(1);
        self.data = None;
        self.retry = None;
        self.error = None;
        self.pending = None;
        self.edited = false;
        self.typing = false;
        self.draft.clear();
        self.hits.clear();
        self.drag = None;
        self.bright_color = None;
        true
    }

    pub fn discard_stale(&mut self, route: Option<&Target>) {
        if self.target.is_some() && self.target.as_ref() != route {
            self.set_target(None);
        }
    }

    pub fn sync(
        &mut self,
        active: bool,
        rt: &tokio::runtime::Handle,
        target: Option<Target>,
        notify: impl Fn(u64, Update) + Send + Sync + 'static,
    ) -> bool {
        let changed = self.set_target(target);
        // Keep the draft while another window has focus, so a HEX value can be copied from it.
        if !active {
            // A submitted edit belongs to the bridge even when focus moves to another window.
            if self.pending.is_some() || !self.hue_state.pending.is_empty() { return changed; }
            let suspended = self.session.take().is_some() || self.data.is_some();
            self.generation = 0;
            self.reset_rooms();
            self.data = None;
            self.retry = None;
            self.pending = None;
            self.drag = None;
            return changed || suspended;
        }
        if self.target.is_none() { return changed; }
        if self.session.is_none() && self.retry.is_none_or(|t| t <= Instant::now()) {
            let Some(target) = self.target.clone() else { return false };
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            self.generation = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let generation = self.generation;
            self.session = Some(Session::start(rt, target, move |u| notify(generation, u)));
            self.retry = None;
            return true;
        }
        changed
    }
    pub fn game_light(&self) -> [f32; 4] {
        self.hue_state.game_light()
    }

    pub fn focused_part(&self) -> Option<LightPart> {
        self.open.then(|| self.part()).flatten()
    }

    pub fn camera_part(&self) -> Option<LightPart> {
        (self.open && self.tab != Tab::Rooms).then(|| self.part().unwrap_or(LightPart::Fan(self.fan)))
    }

    fn part(&self) -> Option<LightPart> {
        match self.tab {
            Tab::Fans => Some(LightPart::Fan(self.fan)),
            Tab::Ram => Some(LightPart::Ram),
            Tab::Graphics => Some(LightPart::Gpu),
            Tab::Speaker => Some(LightPart::Speaker),
            _ => None,
        }
    }

    pub fn gpu_color(&self) -> Option<Color> {
        let data = self.data.as_ref()?;
        if data.gpu_device.is_none() && data.gpu_light.is_none() {
            return None;
        }
        if self.open && self.tab == Tab::Graphics && self.edited {
            if let Some(c) = parse_color(&self.draft) {
                return Some(c);
            }
        }
        let Some(light) = &data.gpu_light else { return data.gpu_fixed() };
        if !data.connected || !light.controller || !light.sync {
            return None;
        }
        if light.asleep {
            Some([0; 3])
        } else {
            data.gpu_fixed().or(light.sample)
        }
    }

    pub fn speaker_color(&self) -> Option<Color> {
        let data = self.data.as_ref()?;
        if !data.speaker.present {
            return None;
        }
        let preview = (self.open && self.tab == Tab::Speaker && self.edited)
            .then(|| parse_color(&self.draft)).flatten();
        preview.or(data.speaker.color)
    }

    pub fn paste(&mut self, text: &str) {
        if self.editing_url {
            self.input_url(text.trim());
            return;
        }
        if !self.typing {
            return;
        }
        let value = text.trim().trim_start_matches('#');
        if parse_color(value).is_some() {
            self.draft = value.to_ascii_uppercase();
            self.replace_hex = false;
            self.bright_color = None;
            self.edited = true;
        }
    }
    pub fn editing_text(&self) -> bool {
        self.typing || self.editing_url
    }

    pub fn select_text(&mut self) {
        self.replace_url = self.editing_url;
        self.replace_hex = self.typing;
    }
    pub fn retry_at(&self) -> Option<Instant> {
        self.retry
    }
    pub fn receive(&mut self, generation: u64, update: Update) {
        if generation != self.generation || self.target.is_none() {
            return;
        }
        match update {
            Update::Snapshot(mut data, applied) => {
                self.replace_hue(std::mem::take(&mut data.hue));
                self.error = None;
                if applied {
                    match self.pending.take() {
                        Some((_, PendingEdit::Video)) => self.video_sound = None,
                        Some((tab, PendingEdit::Color(fan, draft))) if tab == self.tab && fan == self.fan && draft == self.draft => {
                            self.edited = false;
                        }
                        _ => {}
                    }
                }
                if data.screen.is_none() {
                    self.editing_url = false;
                }
                self.data = Some(Arc::new(data));
                self.upload = true;
                if !self.edited && !self.typing {
                    self.load_color();
                }
            }
            Update::Hue(result) => {
                let selected = self.hue_state.selected.clone();
                self.hue_state.received(result);
                self.check_room_selection(selected);
            }
            Update::Rejected => {
                self.rejected = self.pending.take().map(|(tab, _)| tab);
            }
            Update::Disconnected(err) => {
                self.editing_url = false;
                self.reset_rooms();
                self.drag = None;
                self.data = None;
                self.pending = None;
                self.session = None;
                self.error = Some(err);
                self.retry = Some(Instant::now() + Duration::from_secs(5));
            }
        }
    }
    fn current(&self) -> Fan {
        self.data.as_ref().map_or_else(Fan::default, |s| s.fans[self.fan])
    }
    fn load_color(&mut self) {
        let color = match self.tab {
            Tab::Pc => self.data.as_ref().and_then(|s| parse_color(s.light.as_ref()?.color.as_deref()?)),
            Tab::Ram => self.data.as_ref().and_then(|s| s.ram?.fixed),
            Tab::Graphics => self.data.as_ref().and_then(|s| s.gpu_fixed().or_else(|| s.gpu_light.as_ref()?.sample)),
            Tab::Fans => self.current().fixed.or(self.current().inner),
            Tab::Speaker => self.data.as_ref().and_then(|s| s.speaker.fixed.or(s.speaker.color)),
            _ => None,
        };
        self.draft = hex(color.unwrap_or(PALETTE[6]));
        self.bright_color = None;
    }
    pub fn choose(&mut self, part: LightPart) {
        self.open = true;
        self.drag = None;
        self.editing_url = false;
        self.tab = match part {
            LightPart::Fan(i) => { self.fan = i; Tab::Fans }
            LightPart::Gpu => Tab::Graphics,
            LightPart::Ram => Tab::Ram,
            LightPart::Speaker => Tab::Speaker,
        };
        self.edited = false;
        self.typing = false;
        self.focus = None;
        self.load_color();
    }
    pub fn close(&mut self) {
        self.open = false;
        self.editing_url = false;
        self.hue_state.dragging = None;
        self.drag = None;
        self.focus = None;
        self.typing = false;
        self.hits.clear();
        self.body = None;
    }
    pub fn contains(&self, p: (f32, f32)) -> bool {
        self.body.is_some_and(|r| inside(r, p)) || self.hits.iter().any(|(r, _)| inside(*r, p))
    }
    pub fn clickable(&self, p: (f32, f32)) -> bool {
        self.hits.iter().any(|(r, _)| inside(*r, p))
    }
    fn ready(&self) -> bool {
        self.data.as_ref().is_some_and(|s| match self.tab {
            Tab::Fans => s.connected && s.fans[self.fan].mapped,
            Tab::Pc => s.light.is_some(),
            Tab::Cooling => s.screen.is_some(),
            Tab::Ram => s.ram.is_some(),
            Tab::Graphics => s.gpu_editable(),
            Tab::Speaker => s.speaker.present,
            Tab::Rooms => false,
        }) && self.pending.is_none()
    }
    fn submit(&mut self, edit: Edit) {
        let pending = match edit {
            Edit::Video(..) => PendingEdit::Video,
            Edit::Color(..) | Edit::LightColor(_) => PendingEdit::Color(self.fan, self.draft.clone()),
            _ => PendingEdit::Mode,
        };
        if self.session.as_ref().is_some_and(|s| s.edit(edit)) {
            self.pending = Some((self.tab, pending));
            self.rejected = None;
        } else {
            self.rejected = Some(self.tab);
        }
    }

    fn activate(&mut self, act: Action) {
        if act != Action::VideoUrl {
            self.editing_url = false;
        }
        if act != Action::Hex {
            self.typing = false;
        }
        match act {
            Action::Open => {
                if let Some(part) = self.part() { self.choose(part); } else { self.open = true; }
            }
            Action::Room(action) => self.room_action(action),
            Action::Close => self.close(),
            Action::Tab(tab) => {
                if self.tab != tab {
                    self.focus = None;
                    self.tab = tab;
                    self.edited = false;
                    self.load_color();
                }
            }
            Action::ScreenMode(mode) if self.tab == Tab::Cooling && self.ready() => self.submit(Edit::ScreenMode(mode)),
            Action::LightMode(mode) if self.tab == Tab::Pc && self.ready() => self.submit(Edit::LightMode(mode)),
            Action::VideoUrl if self.tab == Tab::Cooling && self.ready() => {
                self.editing_url = true;
                self.replace_url = true;
            }
            Action::Sound if self.tab == Tab::Cooling && self.ready() => self.video_sound = Some(!self.sound()),
            Action::Play if self.tab == Tab::Cooling && self.ready() => {
                let Some(url) = video_address(&self.video_url) else { return };
                self.submit(Edit::Video(url, self.sound()));
            }
            Action::Revert => { self.edited = false; self.load_color(); }
            Action::Fan(i) => self.choose(LightPart::Fan(i)),
            Action::Hex => {
                self.typing = true;
                self.replace_hex = true;
            }
            Action::Swatch(i) => {
                self.bright_color = None;
                self.draft = hex(PALETTE[i]);
                self.edited = true;
            }
            Action::Apply | Action::Release if self.ready() => {
                let c = if act == Action::Apply {
                    let Some(v) = parse_color(&self.draft) else { return };
                    Some(v)
                } else {
                    None
                };
                let edit = if self.tab == Tab::Pc {
                    let Some(color) = c else { return };
                    Edit::LightColor(color)
                } else {
                    let Some(spot) = self.part().and_then(LightPart::spot) else { return };
                    Edit::Color(spot, c)
                };
                self.submit(edit);
            }
            _ => {}
        }
    }
    fn adjust(&mut self, action: Action, value: f32) {
        let t = value.clamp(0.0, 1.0);
        let color = match action {
            Action::Room(RoomAction::Slide(slider)) => {
                self.adjust_room(slider, t);
                return;
            }
            Action::Hue => hue(t),
            Action::Brightness => {
                let c = self
                    .bright_color
                    .unwrap_or_else(|| parse_color(&self.draft).unwrap_or([255; 3]));
                let max = *c.iter().max().unwrap();
                let base = if max == 0 { [255; 3] } else { c };
                self.bright_color = Some(base);
                let peak = f32::from(*base.iter().max().unwrap());
                base.map(|v| (f32::from(v) * 255.0 * t / peak).round() as u8)
            }
            _ => return,
        };
        if action == Action::Hue {
            self.bright_color = None;
        }
        self.draft = hex(color);
        self.edited = true;
        self.typing = false;
    }

    pub fn slide(&mut self, p: (f32, f32)) -> bool {
        let Some((rect, action)) = self.drag else { return false };
        self.adjust(action, (p.0 - rect.0) / rect.2);
        true
    }

    pub fn end_slide(&mut self) {
        if let Some(edit) = self.hue_state.dragging.take() {
            self.send_room_edit(edit);
        }
        self.drag = None;
    }

    pub fn click(&mut self, p: (f32, f32)) -> bool {
        self.drag = None;
        if let Some(&(r, a)) = self.hits.iter().find(|(r, _)| inside(*r, p)) {
            if matches!(a, Action::Hue | Action::Brightness | Action::Room(RoomAction::Slide(_))) {
                self.focus = Some(a);
                self.drag = Some((r, a));
                if a == Action::Brightness && parse_color(&self.draft).is_some_and(|v| v != [0; 3]) {
                    self.bright_color = parse_color(&self.draft);
                }
                self.slide(p);
            } else {
                self.focus = None;
                self.activate(a);
            }
            true
        } else {
            self.body.is_some_and(|r| inside(r, p))
        }
    }

    pub fn key(&mut self, code: KeyCode, text: Option<&str>, shift: bool) {
        if code == KeyCode::Escape {
            if self.editing_url {
                self.editing_url = false;
            } else if self.typing {
                self.typing = false;
                self.edited = false;
                self.load_color()
            } else {
                self.close()
            }
            return;
        }
        if code == KeyCode::Tab && !self.hits.is_empty() {
            self.editing_url = false;
            self.typing = false;
            let n = self.hits.len();
            let i = self.focus.and_then(|a| self.hits.iter().position(|(_, v)| *v == a));
            let next = if shift { i.map_or(n - 1, |v| (v + n - 1) % n) } else { i.map_or(0, |v| (v + 1) % n) };
            self.focus = Some(self.hits[next].1);
            return;
        }
        if self.editing_url {
            match code {
                KeyCode::Enter if video_address(&self.video_url).is_some() => self.activate(Action::Play),
                KeyCode::Backspace => {
                    if self.replace_url { self.video_url.clear(); } else { self.video_url.pop(); }
                    self.replace_url = false;
                }
                _ => {
                    if let Some(text) = text.filter(|s| !s.is_empty() && !s.contains(char::is_control)) {
                        self.input_url(text);
                    }
                }
            }
        } else if self.typing {
            if code == KeyCode::Enter {
                self.activate(Action::Apply);
                return;
            }
            if code == KeyCode::Backspace {
                if self.replace_hex {
                    self.draft.clear()
                } else {
                    self.draft.pop();
                }
                self.replace_hex = false;
                self.edited = true;
                return;
            }
            if let Some(t) = text.filter(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_hexdigit())) {
                if self.replace_hex {
                    self.draft.clear();
                    self.replace_hex = false
                }
                if self.draft.len() + t.len() <= 6 {
                    self.bright_color = None;
                    self.draft.push_str(&t.to_ascii_uppercase());
                    self.edited = true;
                }
            }
        } else if matches!(code, KeyCode::Space | KeyCode::Enter) {
            if let Some(a) = self.focus.filter(|a| self.hits.iter().any(|(_, hit)| hit == a)) {
                self.activate(a);
            }
        } else if let Some(Action::Room(RoomAction::Slide(slider))) =
            self.focus.filter(|a| self.hits.iter().any(|(_, hit)| hit == a))
        {
            if matches!(code, KeyCode::ArrowLeft | KeyCode::ArrowRight) {
                if let Some(room) = self.hue_state.selected_room() {
                    let delta = if code == KeyCode::ArrowRight { 0.025 } else { -0.025 };
                    self.adjust_room(slider, (slider.position(&room) + delta).clamp(0.0, 1.0));
                    self.end_slide();
                }
            }
        } else if let Some(action @ (Action::Hue | Action::Brightness)) =
            self.focus.filter(|a| self.hits.iter().any(|(_, hit)| hit == a))
        {
            if matches!(code, KeyCode::ArrowLeft | KeyCode::ArrowRight) {
                let c = parse_color(&self.draft).unwrap_or(PALETTE[6]);
                let delta = if code == KeyCode::ArrowRight { 0.025 } else { -0.025 };
                let pos = if action == Action::Hue { (hue_position(c) + delta).rem_euclid(1.0) }
                    else { f32::from(*c.iter().max().unwrap())/255.0 + delta };
                self.adjust(action, pos);
            }
        } else if self.tab == Tab::Fans && matches!(code, KeyCode::ArrowLeft | KeyCode::ArrowRight) {
            self.choose(LightPart::Fan((self.fan + if code == KeyCode::ArrowRight { 1 } else { 5 }) % 6));
        }
    }
    fn hit(&mut self, g: &mut GridRenderer, r: Rect, a: Action) {
        self.hits.push((r, a));
        if self.focus == Some(a) {
            outline(g, (r.0 - 2.0, r.1 - 2.0, r.2 + 4.0, r.3 + 4.0), 7.0, RAIN)
        }
    }
    pub fn paint(&mut self, g: &mut GridRenderer, ui: &mut Ui, size: (f32, f32), available: bool, connection_hint: Option<&str>) {
        self.hits.clear();
        self.body = None;
        if !available {
            return;
        }
        if !self.open {
            let connected = self.data.as_ref().is_some_and(|s| s.connected);
            let chip = Chip::room(Lead::Icon(Icon::Light, if connected { RAIN } else { MUTED }), "조명 · LCD");
            let w = chip.width(g, ui);
            let r = (size.0 - 16.0 - crate::scene::HELP_W - 8.0 - w, size.1 - 50.0, w, 34.0);
            let focused = self.focus == Some(Action::Open);
            chip.draw(g, ui, None, r, focused);
            if focused {
                outline(g, (r.0 - 2.0, r.1 - 2.0, r.2 + 4.0, r.3 + 4.0), r.3 / 2.0 + 2.0, RAIN);
            }
            self.hits.push((r, Action::Open));
            return;
        }
        let compact = size.1 < 500.0;
        let h = if self.tab == Tab::Rooms { (size.1 - 16.0).min(520.0) } else if compact && matches!(self.tab, Tab::Cooling | Tab::Pc) { (size.1 - 16.0).min(310.0) } else if compact { 276.0 } else { 427.0 };
        let w = 360.0_f32.min(size.0 - 20.0);
        let x = if size.0 < 550.0 { 10.0 } else { 24.0 };
        let y = ((size.1 - h) * 0.5).clamp(8.0, 140.0);
        let r = (x, y, w, h);
        self.body = Some(r);
        glass::capsule(g, None, r, 20.0, glass::PANEL);
        let pad = if compact { 13.0 } else { 20.0 };
        let l = x + pad;
        let iw = w - 2.0 * pad;
        let title = match self.tab { Tab::Cooling => "쿨러 화면", Tab::Pc => "PC 조명", Tab::Rooms => "Philips Hue", Tab::Speaker => "스피커 조명", _ => "본체 조명" };
        ui.draw(g, l, y + if compact { 10.0 } else { 20.0 }, title, if compact { 18.0 } else { 23.0 }, TEXT, true);
        let close = (x + w - pad - 25.0, y + if compact { 6.0 } else { 16.0 }, 26.0, 26.0);
        glass::close(g, close, false);
        self.hit(g, close, Action::Close);
        let speaker_tab = self.tab == Tab::Speaker;
        let connected = self.data.as_ref().is_some_and(|s| match self.tab {
            Tab::Cooling => s.screen.is_some(),
            Tab::Pc => s.light.is_some(),
            Tab::Ram => s.ram.is_some(),
            Tab::Graphics => s.gpu_editable(),
            Tab::Rooms => self.hue_state.reported.ok,
            Tab::Speaker => s.speaker.present,
            Tab::Fans => s.connected,
        });
        let status = match (&self.data, &self.error) {
            _ if connected && self.rejected == Some(self.tab) => "적용 실패",
            (Some(_), _) if connected => "연결됨",
            (Some(_), _) if matches!(self.tab, Tab::Rooms | Tab::Cooling | Tab::Pc | Tab::Ram | Tab::Graphics) => "연결 안 됨",
            (Some(_), _) if speaker_tab => "미연결",
            (Some(_), _) => "허브 대기",
            (None, Some(_)) => "연결 끊김",
            _ if connection_hint.is_some() => "미연결",
            _ => "연결 중",
        };
        let stat_col = if connected && self.rejected != Some(self.tab) { RAIN } else { AMBER };
        fill(g, (close.0 - 65.0, close.1 + 10.0, 6.0, 6.0), 3.0, stat_col);
        ui.draw(g, close.0 - 53.0, close.1 + 6.0, status, 10.5, stat_col, true);
        let tab_y = y + if compact { 36.0 } else { 65.0 };
        let tab_h = if compact { 25.0 } else { 33.0 };
        glass::field(g, (l, tab_y, iw, tab_h), tab_h / 2.0, false);
        let tabs = [("팬", Tab::Fans), ("램", Tab::Ram), ("GPU", Tab::Graphics), ("스피커", Tab::Speaker),
            ("방 조명", Tab::Rooms), ("PC 조명", Tab::Pc), ("LCD", Tab::Cooling)];
        let tab_w = iw / tabs.len() as f32;
        for (i, (label, page)) in tabs.into_iter().enumerate() {
            let tab = (l + 2.0 + i as f32 * tab_w, tab_y + 2.0, tab_w - 4.0, tab_h - 4.0);
            if self.tab == page {
                glass::button(g, tab, glass::HOVER);
            }
            center(g, ui, tab, label, 12.5, if self.tab == page { TEXT } else { MUTED }, true);
            self.hit(g, tab, Action::Tab(page));
        }
        let top = tab_y + tab_h + if compact { 8.0 } else { 20.0 };
        let area = (l, top, iw, h - (top - y) - pad);
        match self.tab {
            Tab::Rooms => self.rooms(g, ui, area, compact, connection_hint),
            Tab::Ram => self.ram(g, ui, area, compact),
            Tab::Pc => self.pc(g, ui, area, compact),
            Tab::Graphics => self.graphics(g, ui, area, compact, connection_hint),
            Tab::Speaker => self.speaker(g, ui, area, compact, connection_hint),
            _ if connection_hint.is_some() => {
                ui.draw(g, l, top + 12.0, connection_hint.unwrap_or_default(), 12.0, MUTED, false);
            }
            Tab::Cooling => self.thermal(g, ui, area, compact),
            Tab::Fans => self.lights(g, ui, area, compact),
        }
    }

    fn graphics(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, y, w, h): Rect, compact: bool, hint: Option<&str>) {
        let data = self.data.as_deref();
        let light = data.and_then(|s| s.gpu_light.as_ref());
        let fixed = data.and_then(|s| s.gpu_fixed());
        let stats = [
            data.and_then(|s| s.gpu).map(|n| format!("{n:.0}°C")),
            light.and_then(|s| s.utilization).map(|n| format!("{n}%")),
        ];
        let stats = stats.into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
        ui.draw(g, x, y, "NEPTUNE", if compact { 17.0 } else { 23.0 }, TEXT, true);
        let sw = ui.measure(g, &stats, 12.0, false);
        ui.draw(g, x + w - sw, y + 3.0, &stats, 12.0, RAIN, false);
        let info_y = y + if compact { 23.0 } else { 34.0 };
        ui.draw(g, x, info_y, "iGame GeForce RTX 4070 Ti", 12.0, MUTED, false);
        let mode = match (light, fixed) {
            (_, Some(c)) => format!("고정 색   #{}", hex(c)),
            (Some(v), None) => {
                let effect = if v.effect.is_empty() {
                    "효과 따르기"
                } else {
                    &v.effect
                };
                v.sample.map_or_else(
                    || effect.to_string(),
                    |c| format!("{effect}   ·   효과 대표색 #{}", hex(c)),
                )
            }
            _ if data.is_some_and(|s| s.gpu_device.is_some()) => "효과 따르기".to_owned(),
            _ => "연결 안 됨".to_owned(),
        };
        let card_y = info_y + if compact { 18.0 } else { 27.0 };
        let card = (x, card_y, w, if compact { 27.0 } else { 40.0 });
        Self::color_status(g, ui, card, &mode, fixed.or_else(|| light.and_then(|v| v.sample)));
        let status = match light {
            _ if hint.is_some() => hint.unwrap_or_default(),
            None if data.is_some_and(|s| s.gpu_device.is_some()) => "장치 동기화를 켜면 GPU에 적용돼요",
            None if data.is_some() => "",
            None => "GPU 조명 상태를 기다리고 있어요",
            Some(_) if !data.is_some_and(|s| s.connected) => "RGB Control 연결 끊김",
            Some(v) if !v.controller => "Razer 조명 컨트롤러 미연결",
            Some(v) if !v.sync => "RGB Control의 장치 동기화 꺼짐",
            Some(v) if v.asleep => "모니터 꺼짐 · 조명 소등 중",
            Some(_) => "Razer ARGB  ·  채널 5",
        };
        let status_y = card_y + if compact { 30.0 } else { 50.0 };
        ui.draw(g, x, status_y, status, 11.5, MUTED, false);
        let bar_y = status_y + if compact { 16.0 } else { 26.0 };
        if light.is_some() || data.is_some_and(|s| s.gpu_device.is_some()) {
            self.color_controls(g, ui, (x, bar_y, w, y + h - bar_y), compact);
        }
    }

    fn speaker(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, y, w, h): Rect, compact: bool, hint: Option<&str>) {
        let light = self.data.as_ref().map(|s| s.speaker).filter(|s| s.present);
        ui.draw(g, x, y, LightPart::Speaker.name(), if compact { 17.0 } else { 23.0 }, TEXT, true);
        let info_y = y + if compact { 23.0 } else { 34.0 };
        ui.draw(g, x, info_y, "LIGHTSYNC RGB · 위성 2대", 12.0, MUTED, false);
        let mode = match light {
            Some(v) => v.fixed.map_or_else(|| "효과 따르기".into(), |c| format!("고정 색   #{}", hex(c))),
            None => "연결 안 됨".to_owned(),
        };
        let card_y = info_y + if compact { 18.0 } else { 27.0 };
        let card = (x, card_y, w, if compact { 27.0 } else { 40.0 });
        Self::color_status(g, ui, card, &mode, light.and_then(|v| v.color));
        let status_y = card_y + if compact { 30.0 } else { 50.0 };
        if let Some(light) = light {
            let status = light.color.map_or_else(|| "현재 출력 색 없음".into(), |c| format!("현재 출력   #{}", hex(c)));
            ui.draw(g, x, status_y, &status, 11.5, MUTED, false);
            let bar_y = status_y + if compact { 16.0 } else { 26.0 };
            self.color_controls(g, ui, (x, bar_y, w, y + h - bar_y), compact);
        } else {
            let status = self.error.as_deref().or(hint).unwrap_or("스피커 조명 상태를 받을 수 없어요");
            ui.draw(g, x, status_y, status, 11.5, MUTED, false);
            self.typing = false;
            self.drag = None;
        }
    }

    fn color_status(g: &mut GridRenderer, ui: &mut Ui, card: Rect, mode: &str, color: Option<Color>) {
        fill(g, card, 10.0, FILL);
        let (x, y, _, h) = card;
        let yy = y + (h - 14.0) * 0.5;
        if let Some(c) = color {
            fill(g, (x + 9.0, yy, 14.0, 14.0), 4.0, rgba(c));
        } else {
            outline(g, (x + 9.0, yy, 14.0, 14.0), 4.0, EDGE);
        }
        ui.draw(g, x + 32.0, yy, mode, 12.0, TEXT, true);
    }

    fn color_controls(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, bar_y, w, h): Rect, compact: bool) {
        let bar_h = if compact { 16.0 } else { 21.0 };
        let draft = parse_color(&self.draft).unwrap_or(PALETTE[6]);
        for (i, (label, action)) in [("색상", Action::Hue), ("밝기", Action::Brightness)]
            .into_iter()
            .enumerate()
        {
            let left = x + i as f32 * (w / 2.0 + 3.0);
            ui.draw(g, left, bar_y + 2.0, label, 11.0, MUTED, false);
            let bar = (left + 29.0, bar_y, w / 2.0 - 38.0, bar_h);
            let base = if draft == [0; 3] {
                self.bright_color.unwrap_or([255; 3])
            } else {
                draft
            };
            let peak = f32::from(*base.iter().max().unwrap()).max(1.0);
            for j in 0..32 {
                let t = j as f32 / 31.0;
                let c = if i == 0 {
                    hue(t)
                } else {
                    base.map(|v| (f32::from(v) * t * 255.0 / peak).round() as u8)
                };
                g.rect(
                    bar.0 + j as f32 * bar.2 / 32.0,
                    bar.1,
                    bar.2 / 32.0 + 0.3,
                    bar.3,
                    rgba(c),
                );
            }
            let t = if i == 0 {
                hue_position(draft)
            } else {
                f32::from(*draft.iter().max().unwrap()) / 255.0
            };
            let px = bar.0 + t * (bar.2 - 3.0);
            g.rect(px, bar.1 - 1.0, 3.0, bar.3 + 2.0, INK);
            g.rect(px + 1.0, bar.1 - 1.0, 1.0, bar.3 + 2.0, TEXT);
            self.hit(g, bar, action);
        }
        let py = bar_y + bar_h + if compact { 6.0 } else { 10.0 };
        self.editor(g, ui, (x, py, w, bar_y + h - py), compact);
    }

    fn lights(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, y, w, h): Rect, compact: bool) {
        let gap = 5.0;
        let tw = (w - 2.0 * gap) / 3.0;
        let th = if compact { 29.0 } else { 48.0 };
        for i in 0..6 {
            let r = (x + (i % 3) as f32 * (tw + gap), y + (i / 3) as f32 * (th + gap), tw, th);
            let selected = i == self.fan;
            fill(g, r, 10.0, if selected { LIT } else { FILL });
            if selected {
                outline(g, r, 10.0, RAIN)
            }
            let f = self.data.as_ref().map_or_else(Fan::default, |s| s.fans[i]);
            let d = if compact { 16.0 } else { 23.0 };
            let (cx, cy) = (r.0 + 8.0, r.1 + (th - d) * 0.5);
            fill(g, (cx, cy, d, d), d / 2.0, rgba(f.outer.unwrap_or([89, 104, 112])));
            fill(g, (cx + 2.0, cy + 2.0, d - 4.0, d - 4.0), d / 2.0, INK);
            fill(g, (cx + d * 0.28, cy + d * 0.28, d * 0.44, d * 0.44), d / 2.0, rgba(f.inner.unwrap_or([117, 131, 138])));
            ui.draw(g, cx + d + 5.0, r.1 + (th - 12.0) * 0.5, NAMES[i], if compact { 11.5 } else { 12.0 }, TEXT, selected);
            self.hit(g, r, Action::Fan(i));
        }
        let line = y + 2.0 * th + gap + if compact { 8.0 } else { 17.0 };
        g.rect(x, line, w, 1.0, EDGE);
        let f = self.current();
        let label = if self.pending.is_some() {
            "적용 중"
        } else if f.fixed.is_some() {
            "고정 색"
        } else {
            "현재 색"
        };
        let meta = if let Some(rpm) = f.rpm { format!("{label}  ·  포트 {rpm} RPM") } else { label.into() };
        let ty = line + if compact { 6.0 } else { 13.0 };
        ui.draw(g, x, ty, NAMES[self.fan], if compact { 14.0 } else { 17.0 }, TEXT, true);
        let mw = ui.measure(g, &meta, 11.0, false);
        ui.draw(g, x + w - mw, ty + 2.0, &meta, 11.0, MUTED, false);
        let py = ty + if compact { 22.0 } else { 34.0 };
        self.editor(g, ui, (x, py, w, y + h - py), compact);
    }
    fn editor(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x,py,w,h): Rect, compact: bool) {
        let sw = (w - 7.0 * 5.0) / 8.0;
        for (i, c) in PALETTE.into_iter().enumerate() {
            let r = (x + i as f32 * (sw + 5.0), py, sw, if compact { 19.0 } else { 28.0 });
            fill(g, r, 7.0, rgba(c));
            if parse_color(&self.draft) == Some(c) {
                outline(g, (r.0 - 1.5, r.1 - 1.5, r.2 + 3.0, r.3 + 3.0), 8.5, TEXT);
            }
            self.hit(g, r, Action::Swatch(i));
        }
        let cy = py + if compact { 26.0 } else { 39.0 };
        let ch = if compact { 28.0 } else { 36.0 };
        let field = (x, cy, w * 0.50 - 4.0, ch);
        glass::field(g, field, 10.0, self.typing);
        let sample = parse_color(&self.draft).unwrap_or([70, 80, 86]);
        fill(g, (x + 9.0, cy + (ch - 14.0) * 0.5, 14.0, 14.0), 4.0, rgba(sample));
        ui.draw(g, x + 30.0, cy + (ch - 13.0) * 0.5, &format!("#{}", self.draft), 13.0, TEXT, true);
        self.hit(g, field, Action::Hex);
        let apply = (x + w * 0.50 + 4.0, cy, w * 0.50 - 4.0, ch);
        let ready = self.ready() && parse_color(&self.draft).is_some();
        glass::button(g, apply, if ready { glass::PROMINENT } else { FILL });
        center(g, ui, apply, if self.pending.is_some() { "적용 중" } else if self.tab == Tab::Graphics && !self.ready() { "미리보기 전용" } else if self.tab == Tab::Graphics { "GPU 색 저장" } else { "색 적용" }, 13.0, if ready { CHARCOAL } else { MUTED }, true);
        if ready {
            self.hit(g, apply, Action::Apply);
        }
        let reset = (x, cy + ch + 3.0, w, (py + h - cy - ch - 3.0).clamp(19.0, 32.0));
        if let Some(err) = &self.error {
            center(g, ui, reset, err, 11.0, AMBER, false);
        } else if self.tab != Tab::Pc {
            let preview = matches!(self.tab, Tab::Graphics | Tab::Speaker) && self.edited;
            let reset = if preview {
                let revert = (x, reset.1, w*0.5, reset.3);
                center(g, ui, revert, "미리보기 취소", 12.0, RAIN, false);
                self.hit(g, revert, Action::Revert);
                (x + w*0.5, reset.1, w*0.5, reset.3)
            } else { reset };
            center(g, ui, reset, "효과 따르기", 12.0, if self.ready() { TEXT } else { MUTED }, false);
            if self.ready() { self.hit(g, reset, Action::Release); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn device_capabilities_are_independent_of_the_fan_hub_and_legacy_gpu_telemetry() {
        let mut raw = json!({"connected":false, "fans":super::super::SPOTS.map(|s| json!({"spot":s})),
            "screen":{"mode":null,"title":"","playing":false,"error":"","sound":true},
            "light":{"mode":null,"color":"0102ff","speed":null}, "devices":{"ram":{"fixed":null},"gpu":{"fixed":"00ff88"}}});
        let mut panel = Panel { data: Some(Arc::new(Snapshot::parse(&raw).unwrap())), ..Default::default() };
        for tab in [Tab::Cooling, Tab::Pc, Tab::Ram, Tab::Graphics] {
            panel.activate(Action::Tab(tab));
            assert!(panel.ready());
        }
        assert_eq!(panel.gpu_color(), Some([0, 255, 136]));
        assert_eq!(panel.draft, "00FF88");
        panel.activate(Action::Tab(Tab::Pc));
        assert_eq!(panel.draft, "0102FF");
        panel.activate(Action::Tab(Tab::Cooling));
        panel.activate(Action::VideoUrl);
        panel.paste("  https://example.org/video  ");
        assert_eq!(panel.video_url, "https://example.org/video");
        assert!(panel.sound());
        panel.activate(Action::Sound);
        assert!(!panel.sound());
        assert!(!panel.editing_text());
        raw["devices"] = json!({"ram":{"fixed":"ff0000"}});
        raw["screen"] = serde_json::Value::Null;
        raw["light"] = serde_json::Value::Null;
        panel.data = Some(Arc::new(Snapshot::parse(&raw).unwrap()));
        for tab in [Tab::Cooling, Tab::Pc, Tab::Graphics] {
            panel.activate(Action::Tab(tab));
            assert!(!panel.ready());
        }
        panel.activate(Action::Tab(Tab::Ram));
        assert!(panel.ready());
        assert_eq!(panel.draft, "FF0000");
    }

    #[test]
    fn speaker_output_and_draft_follow_its_own_connection() {
        let mut raw = json!({"connected":false,"fans": super::super::SPOTS.map(|s| json!({"spot":s}))});
        let mut panel = Panel::default();
        panel.choose(LightPart::Speaker);
        for speaker in [None, Some(json!({"present":false, "color":"03a466", "fixed":"aa9900"}))] {
            if let Some(speaker) = speaker {
                raw["speaker"] = speaker;
            }
            panel.data = Some(Arc::new(Snapshot::parse(&raw).unwrap()));
            assert!(!panel.ready());
            assert_eq!(panel.speaker_color(), None);
        }

        raw["speaker"] = json!({"present":true,"color":"03a466","fixed":"aa9900"});
        panel.data = Some(Arc::new(Snapshot::parse(&raw).unwrap()));
        panel.choose(LightPart::Speaker);
        assert!(panel.ready());
        assert_eq!(panel.draft, "AA9900");
        assert_eq!(panel.speaker_color(), Some([3, 164, 102]));
        panel.activate(Action::Swatch(2));
        assert_eq!(panel.speaker_color(), Some(PALETTE[2]));
        assert_eq!(panel.data.as_ref().unwrap().speaker.color, Some([3, 164, 102]));
        panel.activate(Action::Revert);
        assert_eq!(panel.speaker_color(), Some([3, 164, 102]));
        panel.close();
        assert_eq!(panel.speaker_color(), Some([3, 164, 102]));
    }

    #[test]
    fn gpu_preview_edits_do_not_overwrite_the_host_snapshot() {
        let raw = json!({"connected":true,"fans": super::super::SPOTS.map(|s| json!({"spot":s})),
            "gpu_light":{"controller":true,"sync":true,"asleep":true,"fixed":"993300","sample":"ccddee","effect":"ice"}});
        let mut panel = Panel { data: Some(Arc::new(Snapshot::parse(&raw).unwrap())), ..Default::default() };
        panel.choose(LightPart::Gpu);
        assert_eq!(panel.gpu_color(), Some([0;3]));
        panel.adjust(Action::Hue, 1.0/3.0);
        panel.adjust(Action::Brightness, 0.0);
        panel.adjust(Action::Brightness, 0.5);
        assert_eq!(panel.gpu_color(), Some([0,128,0]));
        panel.activate(Action::Revert);
        assert_eq!(panel.gpu_color(), Some([0;3]));
        assert_eq!(panel.draft, "993300");
        let mut old = raw;
        old.as_object_mut().unwrap().remove("gpu_light");
        panel.data = Some(Arc::new(Snapshot::parse(&old).unwrap()));
        assert!(!panel.ready());
        panel.activate(Action::Swatch(2));
        assert_eq!(panel.gpu_color(), None);
        panel.close();
        assert_eq!(panel.gpu_color(), None);
    }
}
