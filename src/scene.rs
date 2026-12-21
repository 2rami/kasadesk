//! 강변 작업실의 책상에서 기기를 선택하면 카메라가 해당 화면으로 이동한다.

mod catalog;
mod gpu;
mod mesh;
mod panel;
mod lod;

use std::time::{Duration, Instant};

use glam::{Mat4, Vec2, Vec3, vec2, vec3};
use kasa_gridview::GridRenderer;
use winit::keyboard::KeyCode;

use crate::rgb::LightPart;
use crate::roster::{DeviceKind, Machine};
use crate::text::{fit, Ui};
use mesh::{Model, Plan};

const BOTTOM: f32 = 52.0;
use crate::glass::{self, Chip, Icon, Lead, GLYPH, HOVER};
use crate::theme::{CLOUD as TEXT, MIST as MUTE, RAIN as LIVE};
const IDLE: [u8; 4] = [159, 174, 191, 255];
/// 다가가며 덮는 색 — 보기 화면 바탕(`desk::BG`)과 같다.
const FADE: [u8; 3] = [24, 24, 27];
/// 「조작법」 단추 폭 — 조명 패널의 닫힌 단추가 그 왼쪽에 붙는다.
pub const HELP_W: f32 = 96.0;
const STEM: [u8; 4] = [22, 28, 34, 200];
/// 한 방에 놓는 기기 수 — 넘치면 장을 넘긴다.
const PAGE: usize = 10;
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
/// 비를 멈춘 창에서도 해질녘 광량은 따라간다.
const IDLE_TICK: Duration = Duration::from_secs(20);
const HIGHLIGHT_TIME: f32 = 0.16;
const DIVE_TIME: f32 = 0.75;
const FOV_Y: f32 = 0.76;
const HOME_YAW: f32 = 0.13;
const HOME_PITCH: f32 = 0.22;
const LAPTOP_SLOT: f32 = 3.6;
const DESKTOP_SLOT: f32 = 11.4;
const Y60_SLOT: f32 = 15.4;

type Point = (f32, f32);
type Rect = (f32, f32, f32, f32);

/// 바라보는 면의 반 높이로 거리를 정해 기기에 접근하는 동안에도 시야각을 유지한다.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    half: f32,
}

impl View {
    fn direction(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        vec3(sy * cp, sp, cy * cp)
    }

    fn with_look(self, look: Vec2) -> Self {
        Self { yaw: self.yaw + look.x * 0.048, pitch: self.pitch - look.y * 0.026, ..self }
    }

    fn mix(a: View, b: View, t: f32) -> View {
        View {
            target: a.target.lerp(b.target, t),
            yaw: a.yaw + (b.yaw - a.yaw).sin().atan2((b.yaw - a.yaw).cos()) * t,
            pitch: a.pitch + (b.pitch - a.pitch) * t,
            // 확대는 배율로 섞어야 고르게 다가간다.
            half: a.half * (b.half / a.half).powf(t),
        }
    }

    fn frame(&self, window: Point) -> Frame {
        let aspect = window.0 / window.1.max(1.0);
        let eye = self.direction();
        let distance = self.half / (FOV_Y * 0.5).tan();
        let view = Mat4::look_at_rh(self.target + eye * distance, self.target, Vec3::Y);
        // Reverse floating-point depth keeps a distant panel distinct from its cover glass.
        let projection = Mat4::perspective_rh(FOV_Y, aspect, distance + 400.0, 0.09);
        let clip_from_world = projection * view;
        let (day, dusk, indoor) = gpu::daylight();
        Frame { window, clip_from_world, world_from_clip: clip_from_world.inverse(), camera: self.target + eye * distance, day, dusk, indoor, weather: [0.0; 4], rain_time: 0.0 }
    }
}

pub struct Frame {
    window: Point,
    clip_from_world: Mat4,
    world_from_clip: Mat4,
    camera: Vec3,
    day: f32,
    dusk: f32,
    indoor: f32,
    weather: [f32; 4],
    rain_time: f32,
}

struct Footprint { full: f32, visible: f32 }

impl Frame {
    fn project(&self, world: Vec3) -> Vec2 {
        let ndc = self.clip_from_world.project_point3(world);
        vec2((ndc.x + 1.0) * 0.5 * self.window.0, (1.0 - ndc.y) * 0.5 * self.window.1)
    }

    fn visible(&self, p: Vec3) -> Option<Vec2> {
        let h = self.clip_from_world * p.extend(1.0);
        if h.w <= 0.0 || h.z < 0.0 || h.z > h.w || h.x.abs() > h.w || h.y.abs() > h.w { return None; }
        Some(self.project(p))
    }

    /// Clip the projected bounds conservatively so a screen filling the view is still visible
    /// when all of its corners lie outside. Return its size in logical pixels for stream LOD.
    fn footprint(&self, lo: Vec3, hi: Vec3) -> Option<Footprint> {
        let corners: [_; 8] = std::array::from_fn(|i| self.clip_from_world * vec3(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z }).extend(1.0));
        if corners.iter().all(|p| p.x < -p.w) || corners.iter().all(|p| p.x > p.w)
            || corners.iter().all(|p| p.y < -p.w) || corners.iter().all(|p| p.y > p.w)
            || corners.iter().all(|p| p.z < 0.0) || corners.iter().all(|p| p.z > p.w) { return None; }
        if corners.iter().any(|p| p.w < 0.001) { let width = self.window.0.max(self.window.1); return Some(Footprint { full: width, visible: width }); }
        let mut low = Vec2::splat(f32::INFINITY);
        let mut high = Vec2::splat(f32::NEG_INFINITY);
        for p in corners {
            let ndc = vec2(p.x,p.y) / p.w;
            low = low.min(ndc);
            high = high.max(ndc);
        }
        let span = high.min(Vec2::ONE) - low.max(-Vec2::ONE);
        let scale = vec2(self.window.0, self.window.1) * 0.5;
        Some(Footprint { full: ((high-low)*scale).max_element(), visible: (span*scale).max_element() })
    }

    fn ray(&self, (x, y): Point) -> Option<Ray> {
        let (w, h) = self.window;
        if x < 0.0 || x >= w || y < 0.0 || y >= h {
            return None;
        }
        let (x, y) = (x / w * 2.0 - 1.0, 1.0 - y / h * 2.0);
        let near = self.world_from_clip.project_point3(vec3(x, y, 1.0));
        let far = self.world_from_clip.project_point3(vec3(x, y, 0.0));
        Some(Ray { origin: near, direction: (far - near).normalize() })
    }
}

struct Ray {
    origin: Vec3,
    direction: Vec3,
}

impl Ray {
    fn hit_box(&self, low: Vec3, high: Vec3) -> Option<f32> {
        let mut near: f32 = 0.0;
        let mut far = f32::INFINITY;
        for axis in 0..3 {
            let (o, d) = (self.origin[axis], self.direction[axis]);
            if d.abs() < 1e-6 {
                if o < low[axis] || o > high[axis] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((low[axis] - o) / d, (high[axis] - o) / d);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }
}

/// 방에 놓인 기기 하나 — 선택 조명과 화면 빛(길이 서 있으면 1).
struct Device {
    index: usize,
    highlight: f32,
    glow: f32,
    preview_visible: bool,
}

/// 기기의 모형 한 조각 — Windows 는 모니터(주)와 타워 둘이다.
struct Part {
    device: usize,
    model: Model,
    asset: Option<usize>,
    bounds: Option<(Vec3, Vec3)>,
    position: Vec3,
    main: bool,
}

impl Part {
    fn new(device: usize, machine: &Machine, model: Model, position: Vec3) -> Self {
        let library = catalog::library();
        let asset = library.resolve(machine, model);
        let bounds = asset.and_then(|i| library.assets[i].geometry.as_ref()).map(|g| (g.center, g.half));
        let main = !matches!(model, Model::Tower | Model::SpeakerLeft | Model::SpeakerRight | Model::Subwoofer);
        Self { device, model, asset, bounds, position, main }
    }

    fn asset(&self) -> Option<&'static catalog::Asset> {
        self.asset.map(|i| &catalog::library().assets[i])
    }

    fn face(&self) -> (Vec3, Vec2, f32, f32) {
        if let Some(panel) = self.screen() {
            let n = panel.normal;
            return (panel.center, panel.size, n.x.atan2(n.z), n.y.clamp(-1.0,1.0).asin());
        }
        let (mut face, mut size, yaw, pitch) = self.model.face();
        if let Some((center, half)) = self.bounds {
            let (nominal_center, nominal_half) = self.model.hull();
            let ratio = half / nominal_half;
            face = center + (face - nominal_center) * ratio;
            size *= vec2(ratio.x, ratio.y);
        }
        (face, size, yaw, pitch)
    }

    fn screen(&self) -> Option<panel::Panel> {
        self.asset()?.geometry.as_ref()?.screen
    }

    fn screen_quad(&self) -> [Vec3;4] {
        let (mut face, size, _, pitch) = self.face();
        let side = Vec3::X * size.x * 0.5;
        let up = vec3(0.0, pitch.cos(), -pitch.sin()) * size.y * 0.5;
        if let Some((center,half)) = self.bounds {
            face.z = face.z.max(center.z + half.z + up.z.abs() + 0.01);
        }
        [face-side-up, face+side-up, face+side+up, face-side+up]
    }

    fn screen_box(&self) -> (Vec3,Vec3) {
        self.screen().map(|s| s.bounds).unwrap_or_else(|| {
            let [a,b,c,d] = self.screen_quad();
            (a.min(b).min(c).min(d),a.max(b).max(c).max(d))
        })
    }

    fn top(&self) -> Vec3 {
        self.bounds.map_or(Vec3::Y * 0.45, |(center, half)| center + Vec3::Y * half.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick { Screen(usize), Case(usize), Power(usize), Speaker(usize) }

impl Pick {
    fn index(self) -> usize { match self { Self::Screen(i) | Self::Case(i) | Self::Power(i) | Self::Speaker(i) => i } }
}

pub struct Layout {
    window: Point,
    plan: Plan,
    home: View,
    devices: Vec<Device>,
    parts: Vec<Part>,
}

impl Layout {
    fn new(window: Point, machines: &[Machine], page: usize) -> Self {
        let first = page * PAGE;
        let page_machines = &machines[first.min(machines.len())..machines.len().min(first + PAGE)];
        let catalog = catalog::library();
        let kinds: Vec<_> = page_machines.iter().map(|m| catalog.kind(m)).collect();
        let has_speakers = |i: usize| catalog.is_y60(catalog.resolve(&page_machines[i], Model::Tower));
        let slot = |i| match kinds[i] {
            DeviceKind::Desktop if has_speakers(i) => Y60_SLOT,
            DeviceKind::Desktop => DESKTOP_SLOT,
            _ => LAPTOP_SLOT,
        };
        let on_desk: Vec<usize> = (0..page_machines.len()).filter(|&i| !kinds[i].on_rack()).collect();
        let minis: Vec<usize> = (0..page_machines.len()).filter(|&i| kinds[i].on_rack()).collect();
        let desk_len = (1.3 + on_desk.iter().copied().map(slot).sum::<f32>() + 1.3).max(5.6);
        let plan = Plan::new(desk_len, minis.len());
        let mut parts = Vec::new();
        let mut x = plan.desk_start();
        for &i in &on_desk {
            let width = slot(i);
            let cx = x + width / 2.0;
            x += width;
            if kinds[i] == DeviceKind::Desktop {
                let monitor = Part::new(i, &page_machines[i], Model::Monitor, vec3(cx - 1.90, mesh::DESK_Y, -0.3));
                let tower_offset = if has_speakers(i) {
                    let (center, half) = monitor.bounds.unwrap_or_else(|| monitor.model.hull());
                    let dx = half.x + mesh::g560::SATELLITE_HALF.x + 0.25;
                    for (model, side) in [(Model::SpeakerLeft, -1.0), (Model::SpeakerRight, 1.0)] {
                        let position = vec3(monitor.position.x + center.x + side * dx, mesh::DESK_Y + 0.024, 0.05);
                        parts.push(Part::new(i, &page_machines[i], model, position));
                    }
                    parts.push(Part::new(i, &page_machines[i], Model::Subwoofer, vec3(cx + 4.8, 0.0, 1.35)));
                    5.45
                } else {
                    3.92
                };
                parts.push(monitor);
                parts.push(Part::new(i, &page_machines[i], Model::Tower, vec3(cx + tower_offset, mesh::DESK_Y, -0.35)));
            } else {
                let model = match kinds[i] {
                    DeviceKind::Air => Model::Air,
                    DeviceKind::Pro => Model::Pro,
                    _ => Model::Laptop,
                };
                parts.push(Part::new(i, &page_machines[i], model, vec3(cx, mesh::DESK_Y, 0.25)));
            }
        }
        for (k, &i) in minis.iter().enumerate() {
            let model = if kinds[i] == DeviceKind::MiniM4 { Model::MiniM4 } else { Model::Mini };
            let x = plan.mini_x(k);
            let mut mini = Part::new(i, &page_machines[i], model, vec3(x + 2.45, mesh::DESK_Y + 0.30, 1.0));
            mini.main = false;
            parts.push(mini);
            parts.push(Part::new(i, &page_machines[i], Model::Monitor, vec3(x - 0.65, mesh::DESK_Y, -0.4)));
        }
        let devices = (0..page_machines.len()).map(|i| Device { index: first + i, highlight: 0.0, glow: 0.0, preview_visible: false }).collect();
        let mut home = home_view(&plan, window);
        let subs = parts.iter().filter(|p| p.model == Model::Subwoofer);
        if subs.clone().next().is_some() {
            let frame = home.frame(window);
            let back = home.direction();
            let up = back.cross(Vec3::Y.cross(back).normalize());
            let lowest = window.1 - BOTTOM - 10.0;
            let half = mesh::g560::SUBWOOFER_HALF;
            // Keep the floor unit above the footer without changing the usual desktops' framing.
            let shift = subs.flat_map(|part| {
                [-half.x, half.x].into_iter().flat_map(move |dx| {
                    [-half.z, half.z].into_iter().map(move |dz| part.position + vec3(dx, 0.0, dz))
                })
            }).map(|p| {
                let depth = (frame.camera - p).dot(back);
                let units_per_pixel = 2.0 * depth * (FOV_Y * 0.5).tan() / window.1.max(1.0);
                (frame.project(p).y - lowest).max(0.0) * units_per_pixel
            }).fold(0.0, f32::max);
            home.target -= up * shift;
        }
        Self { window, home, plan, devices, parts }
    }

    fn computer_asset(&self, device: usize) -> Option<&'static catalog::Asset> {
        self.parts.iter().find(|p| p.device == device && matches!(p.model, Model::Mini | Model::MiniM4))
            .or_else(|| self.main_part(device)).and_then(Part::asset)
    }

    fn visible_screens(&self, frame: &Frame, targets: &mut Vec<(usize,f32)>) {
        targets.clear();
        for part in self.parts.iter().filter(|p| p.main) {
            let (lo, hi) = part.screen_box();
            let toward_camera = (frame.camera - part.position - (lo+hi)*0.5).normalize_or_zero();
            let normal = part.screen().map_or_else(|| {
                let (_,_,_,tilt) = part.model.face();
                vec3(0.0,tilt.sin(),tilt.cos())
            }, |panel| panel.normal);
            // Leave a margin for the sides of curved displays when viewed nearly edge-on.
            if toward_camera.dot(normal) < -0.30 { continue; }
            if let Some(pixels) = frame.footprint(part.position + lo, part.position + hi) {
                targets.push((self.devices[part.device].index, pixels.visible));
            }
        }
    }

    fn main_part(&self, device: usize) -> Option<&Part> {
        self.parts.iter().find(|p| p.device == device && p.main)
    }

    fn accessory(&self, index: usize, model: Model) -> Option<&Part> {
        self.parts.iter().find(|p| p.model == model && self.devices[p.device].index == index)
    }

    fn device_of(&self, index: usize) -> Option<usize> {
        self.devices.iter().position(|d| d.index == index)
    }

    fn pick(&self, frame: &Frame, pointer: Point) -> Option<Pick> {
        let ray = frame.ray(pointer)?;
        self.parts.iter().filter_map(|part| {
            let device = &self.devices[part.device];
            let (lo, hi) = match part.bounds {
                Some((center,half)) => (center-half,center+half),
                None if part.main && device.preview_visible => part.screen_box(),
                None => return None,
            };
            let pick = match part.model {
                Model::Tower => Pick::Case(device.index),
                Model::SpeakerLeft | Model::SpeakerRight => Pick::Speaker(device.index),
                Model::Subwoofer => return None,
                _ => Pick::Screen(device.index),
            };
            ray.hit_box(part.position+lo, part.position+hi).map(|t| (t, pick))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, index)| index)
    }

    /// 기기마다 이름표 자리(화면 좌표).
    fn anchors(&self, frame: &Frame) -> Vec<(usize, Vec2)> {
        self.devices.iter().enumerate().filter_map(|(d, device)| {
            let part = self.main_part(d)?;
            let mut top = part.top();
            if device.preview_visible && part.bounds.is_none() { top.y = part.screen_box().1.y; }
            Some((device.index, frame.visible(part.position + top + Vec3::Y * 0.35)?))
        }).collect()
    }

    /// 그 기기 화면 바로 앞.
    fn dive_view(&self, index: usize) -> Option<View> {
        let part = self.main_part(self.device_of(index)?)?;
        let (face, size, yaw, pitch) = part.face();
        let aspect = self.window.0 / self.window.1.max(1.0);
        let half = (size.y * 0.5 / 0.62).max(size.x * 0.5 / 0.84 / aspect);
        Some(View { target: part.position + face, yaw, pitch, half })
    }
}

fn home_view(plan: &Plan, (width, height): Point) -> View {
    let (desk_left, right) = plan.desk;
    let left = desk_left - plan.rack_width();
    let aspect = width / height.max(1.0);
    let half = ((right - left + 3.5) / (2.0 * aspect) + 0.45).max(4.8);
    View {
        target: vec3((left + right) * 0.5, mesh::DESK_Y + 1.1 + half * 0.32, 0.0),
        yaw: HOME_YAW, pitch: HOME_PITCH, half,
    }
}

/// 다가가기 — `progress` 0 은 방, 1 은 화면 앞. `out` 이면 1 에서 0 으로 빠져나온다.
struct Dive {
    index: usize,
    progress: f32,
    out: bool,
}

impl Dive {
    fn eased(&self) -> f32 {
        let t = self.progress;
        if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
    }
}

#[derive(Default)]
pub struct Room {
    layout: Option<Layout>,
    gpu: Option<gpu::RoomGpu>,
    rain_time: f64,
    rain_paused: bool,
    pointer: Option<Point>,
    look: Vec2,
    free: Option<View>,
    prior_rgb_view: Option<(Option<View>, Pick)>,
    movement: [bool; 4],
    dragging: Option<Point>,
    hovered: Option<usize>,
    keyboard: Option<String>,
    selected: Option<usize>,
    page: usize,
    animated_at: Option<Instant>,
    painted_at: Option<Instant>,
    dive: Option<Dive>,
    arrived: Option<usize>,
    tags: Vec<(Rect, Pick)>,
    weather_link: Option<Rect>,
    help_button: Option<Rect>,
    show_help: bool,
    preview_targets: Vec<(usize, f32)>,
}

impl Room {
    pub fn on_help(&self, p: Point) -> bool {
        self.dive.is_none() && self.help_button.is_some_and(|r| contains(r,p))
    }

    pub fn help_open(&self) -> bool { self.show_help }

    pub fn toggle_help(&mut self) {
        self.show_help = !self.show_help;
        self.stop_navigation();
    }

    pub fn click_help(&mut self, p: Point) -> bool {
        if self.on_help(p) { self.toggle_help(); return true; }
        if self.show_help { self.show_help = false; return true; }
        false
    }

    pub fn on_weather_source(&self, p: Point) -> bool {
        self.dive.is_none() && self.weather_link.is_some_and(|r| contains(r, p))
    }

    pub fn reflow(&mut self, window: Point, machines: &[Machine]) {
        let window = (window.0.max(1.0), window.1.max(1.0));
        let key = self.keyboard.as_ref().and_then(|name| machines.iter().position(|m| &m.label == name));
        if self.keyboard.is_some() && key.is_none() {
            self.keyboard = None;
        }
        self.page = key.map_or(self.page.min(last_page(machines.len())), |i| i / PAGE);
        let layout = Layout::new(window, machines, self.page);
        let frame = self.free.unwrap_or_else(|| layout.home.with_look(self.look)).frame(window);
        layout.visible_screens(&frame, &mut self.preview_targets);
        self.layout = Some(layout);
        self.tags.clear();
        if self.dive.as_ref().is_some_and(|d| self.layout.as_ref().and_then(|l| l.device_of(d.index)).is_none()) {
            self.dive = None;
        }
        self.hovered = self.pointer.and_then(|p| self.hit_at(p));
        self.select(key.or(self.hovered).or(self.dive.as_ref().map(|d| d.index)));
    }

    pub fn suspend(&mut self) {
        *self = Self { free: self.prior_rgb_view.take().map_or(self.free, |(view, _)| view), ..Self::default() };
    }

    fn home_frame(&self) -> Option<Frame> {
        let layout = self.layout.as_ref()?;
        Some(self.free.unwrap_or_else(|| layout.home.with_look(self.look)).frame(layout.window))
    }

    pub fn stop_navigation(&mut self) {
        self.movement = [false; 4];
        self.dragging = None;
    }

    pub fn travel_key(&mut self, code: KeyCode, pressed: bool) -> bool {
        let axis = match code {
            KeyCode::KeyW => 0, KeyCode::KeyA => 1, KeyCode::KeyS => 2, KeyCode::KeyD => 3,
            KeyCode::Home if pressed && self.dive.is_none() => {
                self.free = None;
                self.stop_navigation();
                self.tags.clear();
                return true;
            }
            _ => return false,
        };
        if self.dive.is_some() { return false }
        if self.movement[axis] != pressed && !self.movement.iter().any(|&down| down) {
            self.animated_at = Some(Instant::now());
        }
        self.movement[axis] = pressed;
        true
    }

    fn move_eye(view: &mut View, delta: Vec3, layout: &Layout) {
        let distance = view.half / (FOV_Y * 0.5).tan();
        let offset = view.direction() * distance;
        let eye = view.target + offset;
        let (lo, hi) = layout.plan.limits();
        let home_eye = layout.home.target + layout.home.direction() * (layout.home.half / (FOV_Y * 0.5).tan());
        view.target = (eye + delta).clamp(lo + vec3(0.5, 1.0, 0.5), (hi - Vec3::splat(0.5)).max(home_eye)) - offset;
    }

    pub fn scroll(&mut self, steps: f32) -> bool {
        if self.dive.is_some() || !steps.is_finite() || steps == 0.0 { return false }
        let Some(layout) = &self.layout else { return false };
        let view = self.free.get_or_insert_with(|| layout.home.with_look(self.look));
        let delta = -view.direction() * steps.clamp(-8.0, 8.0) * 1.25;
        Self::move_eye(view, delta, layout);
        self.tags.clear();
        true
    }

    pub fn drag(&mut self, at: Option<Point>) -> bool {
        if self.dive.is_some() { return false }
        self.dragging = at;
        true
    }

    fn look_target(pointer: Option<Point>, window: Point) -> Vec2 {
        pointer.map_or(Vec2::ZERO, |(x, y)| {
            (vec2(x / window.0, y / window.1) * 2.0 - Vec2::ONE).clamp(-Vec2::ONE, Vec2::ONE)
        })
    }

    fn hit_at(&self, p: Point) -> Option<usize> {
        self.pick(p).map(Pick::index)
    }

    pub fn pick(&self, p: Point) -> Option<Pick> {
        if self.dive.is_some() {
            return None;
        }
        if self.on_weather_source(p) || self.on_help(p) { return None; }
        if let Some(&(_, index)) = self.tags.iter().find(|(r, _)| contains(*r, p)) {
            return Some(index);
        }
        let layout = self.layout.as_ref()?;
        let frame = self.home_frame()?;
        let pick = layout.pick(&frame, p)?;
        if let Pick::Case(index) = pick {
            let power_center = layout.parts.iter()
                .find(|part| part.model == Model::Tower && layout.devices[part.device].index == index
                    && catalog::library().is_y60(part.asset))
                .and_then(|part| frame.visible(part.position + mesh::y60::power_center()));
            if power_center.is_some_and(|at| at.distance_squared(vec2(p.0, p.1)) <= 64.0) {
                return Some(Pick::Power(index));
            }
        }
        Some(pick)
    }

    fn select(&mut self, selected: Option<usize>) -> bool {
        let changed = self.selected != selected;
        self.selected = selected;
        if changed || self.animated_at.is_none() {
            self.animated_at = Some(Instant::now());
        }
        changed
    }

    pub fn pointer(&mut self, point: Option<Point>) -> bool {
        let moved = point != self.pointer;
        self.pointer = point;
        if let Some(last) = self.dragging {
            if let (Some(p), Some(layout)) = (point, &self.layout) {
                let v = self.free.get_or_insert_with(|| layout.home.with_look(self.look));
                let d = v.half / (FOV_Y * 0.5).tan();
                let eye = v.target + v.direction() * d;
                v.yaw = (v.yaw - (p.0 - last.0) * 0.004) % std::f32::consts::TAU;
                v.pitch = (v.pitch + (p.1 - last.1) * 0.004).clamp(-1.35, 1.35);
                v.target = eye - v.direction() * d;
                self.tags.clear();
            }
            self.dragging = point;
            return self.select(None) || moved;
        }
        if self.dive.is_some() {
            return false;
        }
        self.hovered = point.and_then(|p| self.hit_at(p));
        if point.is_some() {
            self.keyboard = None;
            self.select(self.hovered) || moved
        } else if self.keyboard.is_none() {
            self.select(None) || moved
        } else {
            false
        }
    }

    pub fn rescale_pointer(&mut self, ratio: f32) {
        self.pointer = self.pointer.map(|(x, y)| (x * ratio, y * ratio));
    }

    pub fn pointer_on_device(&self) -> bool {
        self.dive.is_none() && self.hovered.is_some()
    }

    pub fn hit(&self) -> Option<usize> {
        match self.pick(self.pointer?)? { Pick::Screen(i) => Some(i), Pick::Case(_) | Pick::Power(_) | Pick::Speaker(_) => None }
    }

    /// 그 기기로 다가가기 시작한다 — 다 다가가면 `take_arrival` 이 돌려준다.
    pub fn dive(&mut self, index: usize) -> bool {
        if self.dive.is_some() || self.layout.as_ref().and_then(|l| l.device_of(index)).is_none() {
            return false;
        }
        self.stop_navigation();
        self.dive = Some(Dive { index, progress: 0.0, out: false });
        self.keyboard = None;
        self.select(Some(index));
        self.animated_at = Some(Instant::now());
        true
    }

    /// 보기 화면에서 돌아올 때 — 그 기기 화면 앞에서 방으로 빠져나온다.
    pub fn surface(&mut self, index: usize) {
        if self.layout.as_ref().and_then(|l| l.device_of(index)).is_some() {
            self.dive = Some(Dive { index, progress: 1.0, out: true });
            self.animated_at = Some(Instant::now());
        }
    }

    pub fn take_arrival(&mut self) -> Option<usize> {
        let index = self.arrived.take()?;
        self.dive = None;
        self.select(self.hovered);
        Some(index)
    }

    pub fn keyboard(&mut self, code: KeyCode, machines: &[Machine]) -> bool {
        if self.dive.is_some() || machines.is_empty() {
            return false;
        }
        let Some(frame) = self.home_frame() else { return false };
        let Some(layout) = &self.layout else { return false };
        let step = match code {
            KeyCode::ArrowLeft => vec2(-1.0, 0.0),
            KeyCode::ArrowRight => vec2(1.0, 0.0),
            KeyCode::ArrowUp => vec2(0.0, -1.0),
            KeyCode::ArrowDown => vec2(0.0, 1.0),
            _ => return false,
        };
        let anchors = layout.anchors(&frame);
        let from = self.selected.and_then(|s| anchors.iter().find(|(i, _)| *i == s)).map(|a| a.1);
        let found = match from {
            None => anchors.first().map(|a| a.0),
            Some(from) => anchors.iter().filter(|(i, _)| Some(*i) != self.selected).filter_map(|&(i, p)| {
                let d = p - from;
                let along = d.dot(step);
                (along > 1.0).then(|| (along + (d - step * along).length() * 2.0, i))
            }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|a| a.1),
        };
        let found = found.or_else(|| {
            // 그쪽에 더 없으면 옆 장으로.
            let last = last_page(machines.len());
            match code {
                KeyCode::ArrowRight if self.page < last => Some((self.page + 1) * PAGE),
                KeyCode::ArrowLeft if self.page > 0 => Some(self.page * PAGE - 1),
                _ => None,
            }
        });
        let Some(found) = found else { return false };
        self.keyboard = Some(machines[found].label.clone());
        if found / PAGE != self.page {
            let window = layout.window;
            self.reflow(window, machines);
            return true;
        }
        self.select(Some(found))
    }

    pub fn rgb_index(&self, machines: &[Machine], config: Option<&crate::rgb::Config>, chosen: Option<&str>) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        if self.dive.is_some() {
            return None;
        }
        let towers = layout.parts.iter().filter(|p| p.model == Model::Tower && catalog::library().is_y60(p.asset))
            .map(|p| layout.devices[p.device].index);
        if let Some(label) = chosen { return towers.into_iter().find(|&i| machines[i].label == label); }
        towers.clone().find(|&i| machines[i].rgb_owner.is_some() || config.is_some_and(|c| c.matches(&machines[i])))
            .or_else(|| towers.into_iter().next())
    }

    pub fn light_hit(&self, index: usize, p: Point) -> Option<LightPart> {
        let layout = self.layout.as_ref()?;
        let frame = self.home_frame()?;
        match layout.pick(&frame, p)? {
            Pick::Speaker(i) if i == index => Some(LightPart::Speaker),
            Pick::Case(i) if i == index => {
                let part = layout.accessory(index, Model::Tower)?;
                let ray = frame.ray(p)?;
                mesh::y60::light_hit(ray.origin - part.position, ray.direction)
            }
            _ => None,
        }
    }

    pub fn rgb_view(&mut self, selection: Option<(usize, LightPart)>) {
        self.show_help = false;
        self.stop_navigation();
        self.tags.clear();
        let Some((index, part)) = selection else {
            if let Some((view, _)) = self.prior_rgb_view.take() {
                self.free = view;
            }
            return;
        };
        let focus = if part == LightPart::Speaker { Pick::Speaker(index) } else { Pick::Case(index) };
        if self.prior_rgb_view.is_some_and(|(_, p)| p == focus) {
            return;
        }
        let Some(layout) = &self.layout else { return };
        let aspect = layout.window.0 / layout.window.1.max(1.0);
        let (target, half) = if part == LightPart::Speaker {
            let Some(left) = layout.accessory(index, Model::SpeakerLeft) else { return };
            let Some(right) = layout.accessory(index, Model::SpeakerRight) else { return };
            let span = right.position.x - left.position.x + 2.0 * mesh::g560::SATELLITE_HALF.x;
            let usable_width = if layout.window.0 > 580.0 {
                (1.0 - 384.0 / layout.window.0).max(0.42)
            } else { 1.0 };
            let target = (left.position + right.position) * 0.5 + Vec3::Y * 0.75;
            (target, 2.25_f32.max(span * 0.58 / (aspect * usable_width)))
        } else {
            let Some(case) = layout.accessory(index, Model::Tower) else { return };
            let (center, half) = case.bounds.unwrap_or_else(|| case.model.hull());
            (case.position + center + Vec3::Y * 0.12, (half.y * 1.60).max(half.x * 1.90 / aspect))
        };
        let pull = if layout.window.0 > 580.0 { (380.0 / layout.window.0).min(0.58) } else { 0.0 };
        let yaw = 0.065_f32;
        let right = vec3(yaw.cos(), 0.0, -yaw.sin());
        self.prior_rgb_view = Some((self.prior_rgb_view.map_or(self.free, |(view, _)| view), focus));
        self.free = Some(View { target: target - right * (half * aspect * pull), yaw, pitch: 0.10, half });
    }

    pub fn preview_targets(&self) -> &[(usize, f32)] {
        &self.preview_targets
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected.filter(|_| self.dive.is_none())
    }

    fn paging(&self, total: usize) -> Option<(usize, [Rect; 2])> {
        let (width, height) = self.layout.as_ref()?.window;
        let last = last_page(total);
        let y = height - BOTTOM - 37.0;
        (last > 0).then(|| (last, [(width * 0.5 - 70.0, y, 34.0, 34.0), (width * 0.5 + 36.0, y, 34.0, 34.0)]))
    }

    pub fn pointer_on_page(&self, total: usize) -> bool {
        self.page_step(total).is_some()
    }

    fn page_step(&self, total: usize) -> Option<isize> {
        let (last, [prev, next]) = self.paging(total)?;
        let p = self.pointer?;
        if self.page > 0 && contains(prev, p) {
            Some(-1)
        } else if self.page < last && contains(next, p) {
            Some(1)
        } else {
            None
        }
    }

    pub fn click_page(&mut self, machines: &[Machine]) -> bool {
        let Some(step) = self.page_step(machines.len()) else { return false };
        self.turn_page(step, machines)
    }

    pub fn turn_page(&mut self, step: isize, machines: &[Machine]) -> bool {
        let Some(layout) = &self.layout else { return false };
        let window = layout.window;
        let page = self.page.saturating_add_signed(step).min(last_page(machines.len()));
        if self.page == page || self.dive.is_some() {
            return false;
        }
        self.page = page;
        self.keyboard = None;
        self.reflow(window, machines);
        true
    }

    pub fn toggle_rain(&mut self) {
        self.rain_paused = !self.rain_paused;
    }

    pub fn next_frame(&self, animate_rain: bool, preview_pending: bool) -> Option<Instant> {
        let layout = self.layout.as_ref()?;
        let moving = self.dive.as_ref().is_some_and(|d| self.arrived.is_none() && (d.out || d.progress < 1.0))
            || self.movement.iter().any(|&down| down)
            || (self.free.is_none() && self.dive.is_none() && self.look != Self::look_target(self.pointer, layout.window))
            || layout.devices.iter().any(|d| d.highlight != highlight_target(self.selected, d.index));
        if moving {
            return Some(self.animated_at.unwrap_or_else(Instant::now) + FRAME_INTERVAL);
        }
        let tick = if preview_pending { Duration::from_millis(28) }
            else if animate_rain && !self.rain_paused { Duration::from_millis(42) } else { IDLE_TICK };
        self.painted_at.map(|at| at + tick)
    }

    fn animate(&mut self, now: Instant) {
        // 창이 멈췄다 깨어나도 다가가기를 건너뛰지 않게 한 번에 0.1초까지만.
        let elapsed = self.animated_at.replace(now).map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32()).min(0.1);
        let Some(layout) = &mut self.layout else { return };
        if self.dive.is_none() && self.movement.iter().any(|&down| down) {
            let down = |i: usize| u8::from(self.movement[i]) as f32;
            let v = self.free.get_or_insert_with(|| layout.home.with_look(self.look));
            let (sin, cos) = v.yaw.sin_cos();
            let forward = vec3(-sin, 0.0, -cos);
            let right = vec3(cos, 0.0, -sin);
            let walk = forward * (down(0) - down(2)) + right * (down(3) - down(1));
            Self::move_eye(v, walk.normalize_or_zero() * elapsed * 11.0, layout);
            self.tags.clear();
        }
        if self.free.is_none() && self.dive.is_none() {
            let target = Self::look_target(self.pointer, layout.window);
            self.look = self.look.lerp(target, 1.0 - (-elapsed * 12.0).exp());
            if self.look.distance_squared(target) < 1e-5 { self.look = target; }
        }
        let delta = elapsed / HIGHLIGHT_TIME;
        for device in &mut layout.devices {
            let target = highlight_target(self.selected, device.index);
            device.highlight = if target > device.highlight { (device.highlight + delta).min(target) } else { (device.highlight - delta).max(target) };
        }
        if let Some(dive) = &mut self.dive {
            let step = elapsed / DIVE_TIME;
            if dive.out {
                dive.progress = (dive.progress - step).max(0.0);
                if dive.progress <= 0.0 {
                    self.dive = None;
                }
            } else {
                dive.progress = (dive.progress + step).min(1.0);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        previews: &[(usize, std::sync::Arc<crate::preview::Picture>)],
        rgb: Option<(usize, &crate::rgb::Snapshot)>,
        editing: Option<(usize, crate::rgb::LightPart)>,
        gpu_color: Option<(usize, crate::rgb::Color)>,
        speaker_color: Option<(usize, crate::rgb::Color)>,
        room_light: [f32; 4],
        g: &mut GridRenderer,
        ui: &mut Ui,
        machines: &[Machine],
        paths: &[String],
        live: &[bool],
        power: &[&str],
        foot: &str,
        app_alive: bool,
        weather: crate::weather::Weather,
        overlay: impl FnOnce(&mut GridRenderer, &mut Ui, (f32, f32)),
    ) -> anyhow::Result<usize> {
        let now = Instant::now();
        self.animate(now);
        if !self.rain_paused {
            self.rain_time += self.painted_at.map_or(0.0, |at| now.duration_since(at).as_secs_f64().min(0.1));
        }
        self.painted_at = Some(now);
        let paging = self.paging(machines.len());
        let pointer_pick = self.pointer.and_then(|p| self.pick(p));
        let Some(layout) = &mut self.layout else { return g.render(0.0, true, |_, _, _, _, _, _| {}) };
        for device in &mut layout.devices {
            device.preview_visible = previews.iter().any(|(i,_)| *i == device.index);
            device.glow = if live.get(device.index).copied().unwrap_or(false) { 1.0 } else { 0.0 };
        }
        let layout = &*layout;
        let (width, height) = layout.window;
        let dive = self.dive.as_ref().map(|d| (d.index, d.eased(), d.progress));
        let home_view = self.free.unwrap_or_else(|| layout.home.with_look(self.look));
        let view = dive.and_then(|(i, t, _)| Some(View::mix(home_view, layout.dive_view(i)?, t))).unwrap_or(home_view);
        let mut frame = view.frame(layout.window);
        frame.rain_time = self.rain_time as f32;
        frame.weather = weather.conditions().uniform();
        layout.visible_screens(&frame, &mut self.preview_targets);
        let calm = 1.0 - dive.map_or(0.0, |(_, t, _)| smooth(0.0, 0.3, t));

        let home = home_view.frame(layout.window);
        // 방 위에 뜨는 것은 다 그린 뒤 한 번에 흐린다 — 기기로 들어가는 동안 함께 사라진다.
        let floating = g.chrome_mark();
        let mut tags = Vec::new();
        if calm > 0.0 && editing.is_none() {
            // 고른 기기 먼저 제자리에, 나머지는 겹치면 위로 비켜 쌓는다 — 이름을 접지 않는다.
            let mut anchors: Vec<_> = layout.anchors(&home).into_iter()
                .map(|(i, p)| (Pick::Screen(i), p, machines[i].display_name())).collect();
            for part in layout.parts.iter().filter(|p| p.model == Model::Tower) {
                if let Some(asset) = part.asset() {
                    let where_ = if asset.geometry.is_none() { Vec3::Y * 0.5 } else { part.top() };
                    let Some(at) = home.visible(part.position + where_) else { continue };
                    anchors.push((Pick::Case(layout.devices[part.device].index), at, &asset.name));
                }
                let index = layout.devices[part.device].index;
                let point = if catalog::library().is_y60(part.asset) {
                    mesh::y60::power_center()
                } else {
                    part.top()
                };
                if let Some(at) = home.visible(part.position + point) {
                    anchors.push((Pick::Power(index), at, "전원"));
                }
            }
            anchors.sort_by(|a, b| (Some(b.0.index()) == self.selected).cmp(&(Some(a.0.index()) == self.selected)).then(b.1.y.total_cmp(&a.1.y)));
            let mut placed: Vec<(Rect, Pick, Vec2, bool, Tag)> = Vec::new();
            for &(pick, at, name) in &anchors {
                let index = pick.index();
                let focus = self.selected == Some(index) && if self.keyboard.is_some() {
                    matches!(pick, Pick::Screen(_))
                } else { pointer_pick == Some(pick) };
                let (product, path, connected) = match pick {
                    Pick::Screen(_) => {
                        let product = catalog::library().description(&machines[index]).or_else(||
                            layout.device_of(index).and_then(|i| layout.computer_asset(i)).map(|a| a.name.as_str()));
                        (product, paths[index].as_str(), live.get(index).copied().unwrap_or(false))
                    }
                    Pick::Case(_) => (None, "본체 조명 · LCD", rgb.is_some_and(|(i, snapshot)| i == index && snapshot.connected)),
                    Pick::Power(_) => (None, power.get(index).copied().unwrap_or("켜기"), live.get(index).copied().unwrap_or(false)),
                    Pick::Speaker(_) => unreachable!("speaker satellites have no room tags"),
                };
                let tag = Tag { name, product, path, live: connected };
                let (w, h) = tag.size(g, ui, focus);
                let left = (at.x - w / 2.0).clamp(4.0, (width - w - 4.0).max(4.0));
                let mut rect = (left, at.y - h - 8.0, w, h);
                for _ in 0..12 {
                    let Some(top) = placed.iter().filter(|(r, ..)| overlaps(*r, rect)).map(|(r, ..)| r.1).min_by(f32::total_cmp) else { break };
                    rect.1 = top - h - 4.0;
                }
                placed.push((rect, pick, at, focus, tag));
            }
            placed.sort_by_key(|p| p.3);
            // 줄을 먼저 다 긋는다 — 위로 비켜 선 이름표의 줄이 아래 이름표 글자를 지우지 않게.
            for &((_, y, _, h), _, at, _, _) in &placed {
                let stem = at.y - (y + h);
                if stem > 0.0 {
                    g.rect(at.x - 1.0, y + h, 2.0, stem, STEM);
                }
            }
            for (rect, index, _, focus, tag) in placed {
                tag.draw(g, ui, rect, focus);
                tags.push((rect, index));
            }
        }

        if let Some((index, part)) = editing {
            let marker = if part == LightPart::Speaker {
                layout.accessory(index, Model::SpeakerRight)
                    .map(|p| p.position + mesh::g560::FRONT_LIGHT * vec3(-1.0, 1.0, 1.0))
            } else {
                layout.accessory(index, Model::Tower).map(|p| p.position + mesh::y60::part_center(part))
            };
            if let Some(at) = marker.and_then(|point| home.visible(point)) {
                let label = part.name();
                let width = ui.measure(g, label, 11.0, true) + 18.0;
                g.round_rect_stroke(at.x - 7.0, at.y - 7.0, 14.0, 14.0, 7.0, 1.5, [254, 211, 150, 245]);
                g.rect(at.x + 7.0, at.y - 0.75, 10.0, 1.5, [254, 211, 150, 245]);
                glass::capsule(g, None, (at.x + 16.0, at.y - 11.0, width + 4.0, 22.0), 11.0, glass::PANEL);
                ui.draw(g, at.x + 27.0, at.y - 5.6, label, 11.0, [254, 211, 150, 255], true);
            }
        }
        self.weather_link = None;
        if editing.is_none() {
            let caption = weather.caption();
            let caption_w = ui.measure(g, &caption, 13.0, true);
            let source_w = ui.measure(g, "Open-Meteo", 10.0, false);
            let w = 58.0 + if weather.has_source() { caption_w.max(source_w) } else { caption_w };
            let h = if weather.has_source() { 46.0 } else { 36.0 };
            glass::capsule(g, None, (16.0, 16.0, w, h), h / 2.0, glass::ROOM);
            let (icon, tint) = weather_glyph(weather.conditions().sky, frame.indoor > 0.85);
            glass::icon(g, icon, (40.0, 16.0 + h / 2.0), 22.0, tint);
            ui.draw(g, 59.0, if weather.has_source() { 23.0 } else { 27.0 }, &caption, 13.0, TEXT, true);
            if weather.has_source() {
                ui.draw(g, 59.0, 41.0, "Open-Meteo", 10.0, MUTE, false);
                self.weather_link = Some((56.0, 38.0, source_w+7.0, 19.0));
            }
        }
        if machines.is_empty() {
            let text = if app_alive { "카사텀 명부에 기기를 추가하세요" } else { "카사텀을 띄우거나 로그인하면 기기가 보여요" };
            let desk = home.project(vec3((layout.plan.desk.0 + layout.plan.desk.1) / 2.0, mesh::DESK_Y + 3.0, 0.0));
            let chip = Chip { size: 14.0, bold: false, ..Chip::room(Lead::Nothing, text) };
            let w = chip.width(g, ui);
            chip.draw(g, ui, None, (desk.x - w / 2.0, desk.y - 18.0, w, 36.0), false);
        }
        if let Some((last, [left, right])) = paging {
            for (r, icon, enabled) in [(left, Icon::Back, self.page > 0), (right, Icon::Forward, self.page < last)] {
                glass::capsule(g, None, r, r.3 / 2.0, glass::ROOM);
                if enabled && self.pointer.is_some_and(|p| contains(r, p)) {
                    glass::well(g, (r.0 + 3.0, r.1 + 3.0, r.2 - 6.0, r.3 - 6.0), HOVER);
                }
                glass::icon(g, icon, (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0), 18.0, if enabled { GLYPH } else { [255, 255, 255, 90] });
            }
            let pages = format!("{}/{}", self.page + 1, last + 1);
            let pw = ui.measure(g, &pages, 12.0, true);
            ui.draw(g, width * 0.5 - pw / 2.0, left.1 + 10.0, &pages, 12.0, TEXT, true);
        }
        self.help_button = None;
        if editing.is_none() {
            let y = height - 50.0;
            let help = (width - 16.0 - HELP_W, y, HELP_W, 34.0);
            self.help_button = Some(help);
            let hover = self.show_help || self.pointer.is_some_and(|p| contains(help, p));
            Chip::room(Lead::Icon(Icon::Help, GLYPH), "조작법").draw(g, ui, None, help, hover);
            if self.show_help {
                let panel = (width - 216.0, y - 174.0, 200.0, 166.0);
                glass::capsule(g, None, panel, 18.0, glass::PANEL);
                let controls = [("이동","W A S D"),("앞뒤로 이동","스크롤"),("시점 회전","우클릭 드래그"),
                    ("시점 복귀","Home"),(if self.rain_paused { "날씨 재생" } else { "날씨 멈춤" },"R")];
                for (i,(action,key)) in controls.iter().enumerate() {
                    let line = panel.1 + 18.0 + i as f32 * 29.0;
                    ui.draw(g, panel.0 + 16.0, line, action, 12.5, TEXT, false);
                    let kw = ui.measure(g, key, 12.0, true);
                    ui.draw(g, panel.0 + panel.2 - 16.0 - kw, line, key, 12.0, LIVE, true);
                }
            }
            // 오른쪽 아래 조명·조작법 칩 자리(약 250px)와 칩 안 여백을 비운다.
            let foot = fit(g, ui, foot, 12.0, false, width - 316.0);
            let chip = Chip { size: 12.0, bold: false, ..Chip::room(Lead::Dot(if app_alive { LIVE } else { IDLE }), &foot) };
            let fw = chip.width(g, ui);
            chip.draw(g, ui, None, (16.0, y, fw, 34.0), false);
        }
        g.fade_since(floating, calm);
        overlay(g, ui, (width, height));
        if let Some((_, _, progress)) = dive {
            let a = smooth(0.62, 1.0, progress);
            if a > 0.0 {
                g.rect(0.0, 0.0, width, height, [FADE[0], FADE[1], FADE[2], (a * 255.0) as u8]);
            }
        }
        let arrived = dive.and_then(|(i, _, p)| (p >= 1.0 && self.dive.as_ref().is_some_and(|d| !d.out)).then_some(i));
        let gpu = &mut self.gpu;
        let result = g.render_with_underlay(0.0, true, |device, queue, encoder, texture, target, format| {
            gpu.get_or_insert_with(|| gpu::RoomGpu::new(device, queue, format))
                .draw(device, queue, encoder, texture, target, layout, &frame, previews, rgb, gpu_color, speaker_color, room_light);
        });
        self.tags = tags;
        if self.keyboard.is_none() && self.dive.is_none() && self.dragging.is_none() {
            self.hovered = self.pointer.and_then(|p| self.hit_at(p));
            self.select(self.hovered);
        }
        if arrived.is_some() {
            self.arrived = arrived;
        }
        result
    }
}

struct Tag<'a> {
    name: &'a str,
    product: Option<&'a str>,
    path: &'a str,
    live: bool,
}

impl Tag<'_> {
    const DOT: f32 = 7.0;
    const NAME_MAX: f32 = 200.0;
    const PATH_MAX: f32 = 300.0;

    fn text_size(focus: bool) -> f32 {
        if focus { 14.0 } else { 12.5 }
    }

    fn lines(&self, g: &mut GridRenderer, ui: &mut Ui, focus: bool) -> (String, Option<String>) {
        let name = fit(g, ui, self.name, Self::text_size(focus), focus, Self::NAME_MAX).into_owned();
        let path = focus.then(|| {
            let text = self.product.map(|product| format!("{product} · {}", self.path));
            fit(g, ui, text.as_deref().unwrap_or(self.path), 11.5, false, Self::PATH_MAX).into_owned()
        });
        (name, path)
    }

    /// 이름표 크기 — 평소엔 점과 이름, 고르면 길 상태 한 줄을 더.
    fn size(&self, g: &mut GridRenderer, ui: &mut Ui, focus: bool) -> (f32, f32) {
        let (name, path) = self.lines(g, ui, focus);
        let name_w = ui.measure(g, &name, Self::text_size(focus), focus);
        let path_w = path.as_ref().map_or(0.0, |p| ui.measure(g, p, 11.5, false));
        ((name_w + Self::DOT + 6.0).max(path_w) + 28.0, if focus { 46.0 } else { 26.0 })
    }

    /// 기기 위에 뜨는 이름표.
    /// 고르면 밝은 유리로 바꿔 띄운다 — 어두운 방에서 지금 들어갈 기기가 한눈에 보인다.
    fn draw(&self, g: &mut GridRenderer, ui: &mut Ui, r: Rect, focus: bool) {
        let (x, y, _, h) = r;
        let size = Self::text_size(focus);
        let (name, path) = self.lines(g, ui, focus);
        glass::capsule(g, None, r, if focus { 16.0 } else { h / 2.0 }, if focus { glass::LIGHT } else { glass::ROOM });
        let line = if focus { 7.0 } else { 5.5 };
        let dot = if self.live && focus { crate::theme::TEAL } else if self.live { LIVE } else { IDLE };
        g.round_rect_fill(x + 14.0, y + line + size * 0.6 - Self::DOT / 2.0, Self::DOT, Self::DOT, Self::DOT / 2.0, dot);
        ui.draw(g, x + 14.0 + Self::DOT + 6.0, y + line, &name, size, if focus { crate::theme::CHARCOAL } else { TEXT }, focus);
        if let Some(path) = path {
            ui.draw(g, x + 14.0, y + 26.0, &path, 11.5, crate::theme::SECONDARY, false);
        }
    }
}

/// 날씨 아이콘과 그 빛깔 — 맑은 밤은 달.
fn weather_glyph(sky: crate::weather::Sky, night: bool) -> (Icon, [u8; 4]) {
    use crate::theme::{CLOUD, MIST, SUN};
    use crate::weather::Sky;
    match sky {
        Sky::Clear if night => (Icon::Moon, [238, 234, 214, 255]),
        Sky::Clear => (Icon::Sun, SUN),
        Sky::Sunshower => (Icon::Sunshower, SUN),
        Sky::Cloud => (Icon::Cloud, CLOUD),
        Sky::Fog => (Icon::Fog, MIST),
        Sky::Rain => (Icon::Rain, [150, 196, 240, 255]),
        Sky::Snow => (Icon::Snow, CLOUD),
        Sky::Storm => (Icon::Storm, SUN),
        Sky::Hail => (Icon::Hail, MIST),
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.0 < b.0 + b.2 + 4.0 && b.0 < a.0 + a.2 + 4.0 && a.1 < b.1 + b.3 + 4.0 && b.1 < a.1 + a.3 + 4.0
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn last_page(count: usize) -> usize {
    count.saturating_sub(1) / PAGE
}

fn highlight_target(selected: Option<usize>, index: usize) -> f32 {
    if selected == Some(index) { 1.0 } else { 0.0 }
}

fn contains((x, y, w, h): Rect, (px, py): Point) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAD: f32 = 24.0;

    fn machines(kinds: &[DeviceKind]) -> Vec<Machine> {
        kinds.iter().enumerate().map(|(i, &kind)| Machine {
            display_name: None,
            label: format!("fixture-{i}"),
            model_id: None,
            kind,
            kasanet: serde_json::Value::Null,
            fresh: false,
            account: None, rgb_owner: None,
        }).collect()
    }

    fn mixed(count: usize) -> Vec<Machine> {
        let kinds: Vec<_> = (0..count).map(|i| [DeviceKind::Laptop, DeviceKind::Mini, DeviceKind::Desktop][i % 3]).collect();
        machines(&kinds)
    }

    /// 한 번에 0.1초까지만 움직이니 여러 번 나눠 끝까지.
    fn settle(room: &mut Room) {
        for _ in 0..20 {
            let at = room.animated_at.unwrap_or_else(Instant::now) + Duration::from_millis(100);
            room.animate(at);
        }
    }

    fn attach_fixture_geometry(layout: &mut Layout) {
        for part in &mut layout.parts { part.bounds = Some(part.model.hull()); }
    }

    fn center(layout: &Layout, frame: &Frame, index: usize) -> Point {
        let part = layout.main_part(layout.device_of(index).unwrap()).unwrap();
        let p = frame.project(part.position + part.bounds.unwrap_or_else(|| part.model.hull()).0);
        (p.x, p.y)
    }

    #[test]
    fn devices_sit_on_their_furniture_inside_the_window() {
        let devices = mixed(9);
        let layout = Layout::new((1280.0, 800.0), &devices, 0);
        let frame = layout.home.frame(layout.window);
        for part in &layout.parts {
            match part.model {
                Model::Laptop | Model::Air | Model::Pro | Model::Monitor => assert_eq!(part.position.y, mesh::DESK_Y),
                Model::Tower => assert_eq!(part.position.y, mesh::DESK_Y),
                Model::SpeakerLeft | Model::SpeakerRight => assert!(part.position.y >= mesh::DESK_Y),
                Model::Subwoofer => assert_eq!(part.position.y, 0.0),
                Model::Mini | Model::MiniM4 => assert!(part.position.y > mesh::DESK_Y && part.position.x < layout.plan.desk.0),
            }
        }
        for part in &layout.parts {
            let (center, half) = part.bounds.unwrap_or_else(|| part.model.hull());
            for side in [-1.0, 1.0] {
                let p = frame.project(part.position + center + half * side);
                assert!(p.x >= PAD && p.x <= 1280.0 - PAD, "{p}");
                assert!(p.y >= 78.0 && p.y <= 800.0 - BOTTOM, "{p}");
            }
        }
    }

    #[test]
    fn y60_speaker_set_flanks_the_display_and_keeps_screen_selection_separate() {
        let mut devices = machines(&[DeviceKind::Desktop, DeviceKind::Desktop]);
        devices[0].rgb_owner = Some(("fixture".into(), "fixture".into()));
        let mut room = Room::default();
        room.reflow((1280.0, 800.0), &devices);
        let layout = room.layout.as_ref().unwrap();
        let display = layout.main_part(0).unwrap();
        let left = layout.accessory(0, Model::SpeakerLeft).unwrap();
        let right = layout.accessory(0, Model::SpeakerRight).unwrap();
        let sub = layout.accessory(0, Model::Subwoofer).unwrap();
        assert!(left.position.x < display.position.x && display.position.x < right.position.x);
        assert!(left.position.y >= mesh::DESK_Y && right.position.y >= mesh::DESK_Y);
        assert_eq!(sub.position.y, 0.0);
        assert!(layout.accessory(1, Model::SpeakerLeft).is_none());
        let frame = room.home_frame().unwrap();
        let sub_front = sub.position + mesh::g560::SUBWOOFER_HALF.z * Vec3::Z;
        assert!(frame.project(sub_front).y < layout.window.1 - BOTTOM);
        for satellite in [left, right] {
            let at = frame.project(satellite.position + satellite.bounds.unwrap().0);
            let point = (at.x, at.y);
            assert_eq!(room.pick(point), Some(Pick::Speaker(0)));
            assert_eq!(room.light_hit(0, point), Some(LightPart::Speaker));
            assert_eq!(room.light_hit(1, point), None);
        }
        room.rgb_view(Some((0, LightPart::Speaker)));
        assert!(room.free.is_some());
        room.rgb_view(Some((0, LightPart::Gpu)));
        assert!(room.free.is_some());
        room.rgb_view(None);
        assert!(room.free.is_none());
    }

    #[test]
    fn dense_stations_keep_each_device_pickable_as_the_camera_leans() {
        for kind in [DeviceKind::Mini, DeviceKind::MiniM4, DeviceKind::Desktop, DeviceKind::Air, DeviceKind::Pro] {
            let devices = machines(&[kind; PAGE]);
            for window in [(600.0, 400.0), (1920.0, 700.0), (600.0, 900.0)] {
                let mut layout = Layout::new(window, &devices, 0);
                attach_fixture_geometry(&mut layout);
                for look in [Vec2::ONE, -Vec2::ONE] {
                    let frame = layout.home.with_look(look).frame(window);
                    for i in 0..PAGE {
                        let p = center(&layout, &frame, i);
                        assert_eq!(layout.pick(&frame, p).map(Pick::index), Some(i), "{kind:?} {window:?} {look:?} {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn distant_layers_remain_distinct_and_bounds_behind_the_eye_are_culled() {
        let frame = View { target: Vec3::ZERO, yaw: 0.0, pitch: 0.0, half: 35.0 }.frame((1280.0,800.0));
        let project_z = |offset| frame.clip_from_world.project_point3(frame.camera - Vec3::Z * offset).z;
        assert!(project_z(135.0) > project_z(135.0005));
        let behind = frame.camera + Vec3::Z * 4.0;
        assert!(frame.footprint(behind-Vec3::ONE,behind+Vec3::ONE).is_none());
        assert!(frame.footprint(-Vec3::ONE,Vec3::ONE).is_some());
    }

    #[test]
    fn travel_and_drag_use_the_camera_position_and_home_restores_it() {
        let mut room = Room::default();
        room.reflow((1280.0,800.0), &mixed(4));
        let start = room.home_frame().unwrap();
        assert!(room.travel_key(KeyCode::KeyW,true));
        settle(&mut room);
        room.travel_key(KeyCode::KeyW,false);
        let walk = room.home_frame().unwrap();
        assert!(walk.camera.z < start.camera.z - 1.0);
        assert!((walk.camera.y-start.camera.y).abs() < 0.001);
        room.scroll(1.0);
        let dolly = room.home_frame().unwrap();
        assert!((dolly.camera-walk.camera).length() > 1.0);
        room.drag(Some((100.0,200.0)));
        room.pointer(Some((400.0,250.0)));
        let turn = room.home_frame().unwrap();
        let center = (640.0, 400.0);
        let before = dolly.ray(center).unwrap().direction;
        let after = turn.ray(center).unwrap().direction;
        assert!(turn.camera.distance(dolly.camera) < 0.001 && after.distance(before) > 0.2);
        assert!(turn.visible(turn.camera - after).is_none());
        room.stop_navigation();
        room.travel_key(KeyCode::Home,true);
        assert!(room.free.is_none() && room.dragging.is_none());
        assert!(room.home_frame().unwrap().camera.distance(start.camera) < 0.001);
    }

    #[test]
    fn mini_body_and_display_select_the_same_machine() {
        let machines = machines(&[DeviceKind::MiniM4, DeviceKind::MiniM4]);
        let layout = Layout::new((1280.0,800.0), &machines,0);
        for i in 0..2 {
            assert_eq!(layout.main_part(i).unwrap().model, Model::Monitor);
            assert!(layout.parts.iter().any(|p| p.model==Model::MiniM4 && p.device==i));
        }
    }

    #[test]
    fn clicking_a_tower_or_its_tag_does_not_open_the_monitor() {
        let mut room = Room::default();
        room.reflow((1280.0, 800.0), &machines(&[DeviceKind::Desktop]));
        let layout = room.layout.as_mut().unwrap();
        attach_fixture_geometry(layout);
        let frame = layout.home.frame(layout.window);
        let projected = |model| {
            let part = layout.parts.iter().find(|part| part.model == model).unwrap();
            let at = frame.project(part.position + part.bounds.unwrap().0);
            (at.x, at.y)
        };
        let tower = projected(Model::Tower);
        let monitor = projected(Model::Monitor);
        room.tags = vec![
            ((40.0, 120.0, 80.0, 30.0), Pick::Case(0)),
            ((120.0, 160.0, 70.0, 30.0), Pick::Power(0)),
            ((200.0, 120.0, 80.0, 30.0), Pick::Screen(0)),
        ];
        for (point, wanted) in [(tower, Pick::Case(0)), ((60.0, 130.0), Pick::Case(0)),
            ((140.0, 170.0), Pick::Power(0)), (monitor, Pick::Screen(0)), ((220.0, 130.0), Pick::Screen(0))] {
            room.pointer(Some(point));
            assert_eq!(room.pick(point), Some(wanted));
            assert_eq!(room.hit(), (wanted == Pick::Screen(0)).then_some(0));
        }
    }

    #[test]
    fn a_name_only_part_has_no_invisible_pick_volume() {
        let machines = machines(&[DeviceKind::Laptop]);
        let mut layout = Layout::new((800.0, 600.0), &machines, 0);
        layout.parts[0].bounds = None;
        let frame = layout.home.frame(layout.window);
        assert_eq!(layout.pick(&frame, center(&layout, &frame, 0)), None);
        assert_eq!(layout.anchors(&frame).len(), 1);
    }

    #[test]
    fn hover_keeps_the_device_pickable_and_its_screen_and_tag_stationary() {
        let devices = mixed(9);
        let mut room = Room::default();
        room.reflow((1280.0, 800.0), &devices);
        attach_fixture_geometry(room.layout.as_mut().unwrap());
        let frame = room.home_frame().unwrap();
        let layout = room.layout.as_ref().unwrap();
        let anchors = layout.anchors(&frame);
        let focus_view = layout.dive_view(8);
        for i in 0..devices.len() {
            let p = center(room.layout.as_ref().unwrap(), &frame, i);
            room.pointer(Some(p));
            assert_eq!(room.hit(), Some(i), "기기 {i} at {p:?}");
        }
        assert!(room.next_frame(false, false).is_some());
        settle(&mut room);
        let layout = room.layout.as_ref().unwrap();
        assert_eq!(layout.devices[8].highlight, 1.0);
        assert_eq!(layout.anchors(&frame), anchors);
        assert_eq!(layout.dive_view(8), focus_view);
        assert_eq!(room.hit(), Some(8));
        assert!(room.next_frame(false, false).is_none());
        assert!(room.pointer(None));
        assert!(room.hit().is_none());
    }

    #[test]
    fn diving_moves_the_camera_to_the_screen_then_reports_arrival() {
        let devices = mixed(4);
        let mut room = Room::default();
        room.reflow((1280.0, 800.0), &devices);
        assert!(room.dive(0));
        assert!(room.hit().is_none() && room.selected().is_none());
        assert!(!room.dive(1));
        let layout = room.layout.as_ref().unwrap();
        let end = layout.dive_view(0).unwrap();
        assert!(end.half < layout.home.half / 4.0);
        let mid = View::mix(layout.home, end, 0.5);
        assert!(mid.half < layout.home.half && mid.half > end.half);
        let screen = end.frame(layout.window).project(end.target);
        assert!((screen.x - 640.0).abs() < 1.0 && (screen.y - 400.0).abs() < 1.0);
        room.dive.as_mut().unwrap().progress = 1.0;
        room.arrived = Some(0);
        assert_eq!(room.take_arrival(), Some(0));
        assert!(room.dive.is_none() && room.take_arrival().is_none());
        room.surface(0);
        assert!(room.next_frame(false, false).is_some());
        settle(&mut room);
        assert!(room.dive.is_none());
    }

    #[test]
    fn arrows_walk_the_room_by_where_devices_appear() {
        let devices = machines(&[DeviceKind::Laptop, DeviceKind::Laptop, DeviceKind::Mini, DeviceKind::Desktop]);
        let mut room = Room::default();
        room.reflow((1280.0, 800.0), &devices);
        assert!(room.keyboard(KeyCode::ArrowRight, &devices));
        assert_eq!(room.selected(), Some(0));
        assert!(room.keyboard(KeyCode::ArrowRight, &devices));
        assert_eq!(room.selected(), Some(1));
        assert!(room.keyboard(KeyCode::ArrowRight, &devices));
        assert_eq!(room.selected(), Some(3));
        assert!(!room.keyboard(KeyCode::ArrowRight, &devices));
        assert!(room.keyboard(KeyCode::ArrowUp, &devices) || room.keyboard(KeyCode::ArrowLeft, &devices));
    }

    #[test]
    fn pages_hold_ten_devices_and_keep_the_keyboard_device_on_resize() {
        let devices = mixed(23);
        let mut room = Room::default();
        room.reflow((1280.0, 800.0), &devices);
        assert_eq!(room.layout.as_ref().unwrap().devices.len(), PAGE);
        assert!(room.turn_page(2, &devices));
        assert_eq!(room.page, 2);
        assert_eq!(room.layout.as_ref().unwrap().devices.len(), 3);
        room.keyboard = Some(devices[12].label.clone());
        room.reflow((600.0, 400.0), &devices);
        assert_eq!(room.page, 1);
        assert_eq!(room.selected(), Some(12));
        room.reflow((600.0, 400.0), &devices[..3]);
        assert_eq!(room.page, 0);
        assert_eq!(room.selected(), None);
    }
}
