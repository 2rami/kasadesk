//! 화면 위에 뜨는 유리 판과 그 안의 Lucide 아이콘 — KasaDesk 의 모든 떠 있는 UI(원격 화면 도구막대, 방 위 이름표·날씨·단추,
//! 로그인·계정 판, 조명 패널)가 이 한 벌을 쓴다. 원격 화면 위에서는 판 뒤 화면을 흐려 깔고(젖빛), 방 위에서는 3D 방을
//! 밑깔개로 바로 그려 흐릴 그림이 없으므로 조금 더 짙게 깐다. 그 위에 옅은 색을 덮어 글자를 세우고 윗변 빛·가장자리 테·
//! 바깥 그늘로 떠 있는 유리처럼 보이게 한다.

use kasa_cells::pipeline::CellInstance;
use kasa_castview::Rect;
use kasa_gridview::renderer::srgb_rgba_to_linear;
use kasa_gridview::GridRenderer;

use crate::text::Ui;
use crate::theme::CLOUD;

/// 원격 화면 도구막대 판 — 흐린 뒤 화면이 비친다.
pub const CLEAR: [u8; 4] = [26, 30, 34, 150];
/// 글이 여러 줄인 판(키 메뉴·말풍선) — 뒤 화면 글자와 안 겹치게 더 짙다.
pub const DENSE: [u8; 4] = [22, 25, 28, 205];
/// 방 위 이름표·칩.
pub const ROOM: [u8; 4] = [22, 28, 34, 184];
/// 방 위 큰 판(로그인·계정·조명·조작법).
pub const PANEL: [u8; 4] = [20, 25, 30, 234];
/// 고른 이름표 — 밝은 유리.
pub const LIGHT: [u8; 4] = [246, 247, 242, 232];
/// 판 안의 칸·카드.
pub const FILL: [u8; 4] = [255, 255, 255, 18];
/// 판 안에 파인 자리(입력 칸·탭 줄).
pub const FIELD: [u8; 4] = [0, 0, 0, 72];
/// 손이 닿은 칸.
pub const HOVER: [u8; 4] = [255, 255, 255, 34];
/// 켜진 칸 — 강조색이 유리 안에 번진다.
pub const LIT: [u8; 4] = [163, 222, 202, 74];
/// 켜진 주 단추(「조작 중」·로그인·적용).
pub const PROMINENT: [u8; 4] = [163, 222, 202, 220];
/// 판 안 가는 가름선.
pub const RULE: [u8; 4] = [255, 255, 255, 30];
/// 어두운 판 위 아이콘·글.
pub const GLYPH: [u8; 4] = [246, 248, 247, 245];
/// 어두운 판 위 경고 글.
pub const WARN: [u8; 4] = [255, 158, 136, 255];
/// 뒤 흐림 반경(LOGICAL px).
const BLUR: f32 = 9.0;

/// 유리 밑에 깔린 원격 화면 — 판 뒤를 흐려 비춘다.
#[derive(Clone, Copy)]
pub struct Backdrop<'a> {
    pub key: &'a str,
    pub image: Rect,
    pub uv: Rect,
}

impl Backdrop<'_> {
    fn frost(&self, g: &mut GridRenderer, r: Rect, radius: f32) {
        let (ix, iy, iw, ih) = self.image;
        if iw <= 0.0 || ih <= 0.0 || r.0 >= ix + iw || r.0 + r.2 <= ix || r.1 >= iy + ih || r.1 + r.3 <= iy {
            return;
        }
        let (u0, v0, u1, v1) = self.uv;
        let u = |x: f32| u0 + (x - ix) / iw * (u1 - u0);
        let v = |y: f32| v0 + (y - iy) / ih * (v1 - v0);
        let uv = (u(r.0), v(r.1), u(r.0 + r.2), v(r.1 + r.3));
        let inside = r.0 >= ix && r.1 >= iy && r.0 + r.2 <= ix + iw && r.1 + r.3 <= iy + ih;
        if inside {
            g.queue_image_frost(self.key, r, uv, radius, BLUR);
            return;
        }
        // 판이 장 밖(빈 띠)에 걸치면 그 부분은 흐린 장 대신 빈 띠가 비쳐야 한다.
        g.push_clip(ix, iy, iw, ih);
        g.queue_image_frost(self.key, r, uv, radius, BLUR);
        g.pop_clip();
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Back,
    Forward,
    Close,
    Maximize,
    Minimize,
    Click,
    Sound,
    Muted,
    Keyboard,
    Monitor,
    ZoomIn,
    Pointer,
    Eye,
    Account,
    Light,
    Help,
    #[cfg(windows)]
    Download,
    LogOut,
    Sun,
    Moon,
    Cloud,
    Rain,
    Snow,
    Storm,
    Fog,
    Hail,
    Sunshower,
}

impl Icon {
    fn key(self) -> (&'static str, &'static str) {
        macro_rules! svg {
            ($name:literal) => {
                ($name, include_str!(concat!("../assets/icons/", $name, ".svg")))
            };
        }
        match self {
            Icon::Back => svg!("chevron-left"),
            Icon::Forward => svg!("chevron-right"),
            Icon::Close => svg!("x"),
            Icon::Maximize => svg!("maximize"),
            Icon::Minimize => svg!("minimize"),
            Icon::Click => svg!("mouse-pointer-click"),
            Icon::Sound => svg!("volume-2"),
            Icon::Muted => svg!("volume-x"),
            Icon::Keyboard => svg!("keyboard"),
            Icon::Monitor => svg!("monitor"),
            Icon::ZoomIn => svg!("zoom-in"),
            Icon::Pointer => svg!("mouse-pointer-2"),
            Icon::Eye => svg!("eye"),
            Icon::Account => svg!("circle-user-round"),
            Icon::Light => svg!("lightbulb"),
            Icon::Help => svg!("circle-help"),
            #[cfg(windows)]
            Icon::Download => svg!("download"),
            Icon::LogOut => svg!("log-out"),
            Icon::Sun => svg!("sun"),
            Icon::Moon => svg!("moon"),
            Icon::Cloud => svg!("cloud"),
            Icon::Rain => svg!("cloud-rain"),
            Icon::Snow => svg!("cloud-snow"),
            Icon::Storm => svg!("cloud-lightning"),
            Icon::Fog => svg!("cloud-fog"),
            Icon::Hail => svg!("cloud-hail"),
            Icon::Sunshower => svg!("cloud-sun-rain"),
        }
    }
}

/// 판 앞머리 — 아이콘이나 상태 점.
#[derive(Clone, Copy)]
pub enum Lead {
    Icon(Icon, [u8; 4]),
    Dot([u8; 4]),
    Nothing,
}

/// 한 줄 글 칩 — 방 위 상태·단추, 로그인 칩, 새 버전 칩이 같은 꼴을 쓴다.
pub struct Chip<'a> {
    pub lead: Lead,
    pub text: &'a str,
    pub size: f32,
    pub bold: bool,
    pub body: [u8; 4],
    pub ink: [u8; 4],
}

impl Chip<'_> {
    const PAD: f32 = 13.0;
    const ICON: f32 = 16.0;
    const DOT: f32 = 6.0;
    const GAP: f32 = 7.0;

    /// 어두운 방 유리 위 흰 글.
    pub fn room(lead: Lead, text: &str) -> Chip<'_> {
        Chip { lead, text, size: 13.0, bold: true, body: ROOM, ink: CLOUD }
    }

    fn lead_width(&self) -> f32 {
        match self.lead {
            Lead::Icon(..) => Self::ICON + Self::GAP,
            Lead::Dot(_) => Self::DOT + Self::GAP,
            Lead::Nothing => 3.0,
        }
    }

    pub fn width(&self, g: &mut GridRenderer, ui: &mut Ui) -> f32 {
        Self::PAD + self.lead_width() + ui.measure(g, self.text, self.size, self.bold) + Self::PAD + 2.0
    }

    /// 칩을 그린다. `hover` 면 판 안을 밝힌다. 자리(`r`)는 부르는 쪽이 누름 판정에 그대로 쓴다.
    pub fn draw(&self, g: &mut GridRenderer, ui: &mut Ui, back: Option<Backdrop>, r: Rect, hover: bool) {
        capsule(g, back, r, r.3 / 2.0, self.body);
        if hover {
            well(g, (r.0 + 3.0, r.1 + 3.0, r.2 - 6.0, r.3 - 6.0), HOVER);
        }
        let mid = r.1 + r.3 / 2.0;
        match self.lead {
            Lead::Icon(i, color) => icon(g, i, (r.0 + Self::PAD + Self::ICON / 2.0, mid), Self::ICON, color),
            Lead::Dot(color) => g.round_rect_fill(r.0 + Self::PAD, mid - Self::DOT / 2.0, Self::DOT, Self::DOT, Self::DOT / 2.0, color),
            Lead::Nothing => {}
        }
        let x = r.0 + Self::PAD + self.lead_width();
        ui.draw(g, x, mid - self.size * 0.55, self.text, self.size, self.ink, self.bold);
    }
}

/// 판 귀퉁이 닫기(×) — 손이 닿으면 동그랗게 밝힌다.
pub fn close(g: &mut GridRenderer, r: Rect, hover: bool) {
    if hover {
        well(g, r, HOVER);
    }
    icon(g, Icon::Close, (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0), 16.0, [220, 226, 224, 230]);
}

/// 흰 마스크로 한 번 구워 두고 색은 그릴 때 입힌다 — 글자 감마 커브를 안 타는 아이콘 길(FLAG_ICON)이라 가는 선이 계단지지 않는다.
pub fn icon(g: &mut GridRenderer, icon: Icon, center: (f32, f32), size: f32, color: [u8; 4]) {
    let s = g.scale;
    let px = (size * s).round() as u32;
    if px == 0 {
        return;
    }
    let (name, svg) = icon.key();
    let key = format!("desk-icon:{name}:{px}");
    if !g.has_image(&key) {
        let Some(mask) = rasterize(svg, px) else { return };
        g.upload_image(&key, &mask, px, px);
    }
    // 장치 px 에 맞춰야 1:1 로 찍힌다 — 반 칸 어긋나면 선형 샘플러가 가장자리를 번지게 한다.
    let half = px as f32 / 2.0;
    let (x, y) = ((center.0 * s - half).round(), (center.1 * s - half).round());
    let at = g.chrome.len() as u32;
    let clip = g.cur_clip_phys();
    g.icon_quads.push((
        key,
        CellInstance {
            cell_px: [x, y, px as f32, px as f32],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            fg_rgba: srgb_rgba_to_linear(color),
            flags: CellInstance::FLAG_ICON,
            ..Default::default()
        },
        at,
        clip,
    ));
}

fn rasterize(svg: &str, px: u32) -> Option<Vec<u8>> {
    let svg = svg.replace("currentColor", "#ffffff");
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let size = tree.size();
    let scale = px as f32 / size.width().max(size.height());
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(pixmap.take())
}

/// 떠 있는 유리 판. `body` 에 강조색을 주면 그 색이 유리 안에 번진 켜짐 판이다.
pub fn capsule(g: &mut GridRenderer, back: Option<Backdrop>, r: Rect, radius: f32, body: [u8; 4]) {
    let (x, y, w, h) = r;
    shadow(g, r, radius);
    if let Some(b) = back {
        b.frost(g, r, radius);
    }
    g.round_rect_fill(x, y, w, h, radius, body);
    light(g, r, radius);
}

/// 판 위에 얹힌 얇은 유리 단추 — 판 안이라 그늘은 없다.
pub fn button(g: &mut GridRenderer, r: Rect, body: [u8; 4]) {
    let radius = r.3.min(r.2) / 2.0;
    g.round_rect_fill(r.0, r.1, r.2, r.3, radius, body);
    light(g, r, radius);
}

/// 판에 파인 자리(입력 칸·탭 줄). `focus` 면 테가 강조색이다.
pub fn field(g: &mut GridRenderer, r: Rect, radius: f32, focus: bool) {
    g.round_rect_fill(r.0, r.1, r.2, r.3, radius, FIELD);
    g.round_rect_stroke(r.0, r.1, r.2, r.3, radius, 1.0, if focus { crate::theme::RAIN } else { [255, 255, 255, 22] });
}

/// 유리 판 안에서 손이 닿은·켜진 칸.
pub fn well(g: &mut GridRenderer, r: Rect, color: [u8; 4]) {
    g.round_rect_fill(r.0, r.1, r.2, r.3, r.3.min(r.2) / 2.0, color);
}

/// 판 바깥으로만 번지는 그늘 — 안까지 덮으면 반투명 판이 그만큼 더 어두워진다. 아래로 조금 더 길게 떨어뜨려 띄운다.
fn shadow(g: &mut GridRenderer, (x, y, w, h): Rect, radius: f32) {
    for (k, a) in [(1.0, 34), (2.0, 24), (3.0, 16), (4.5, 10), (6.0, 6)] {
        g.round_rect_stroke(x - k, y - k, w + 2.0 * k, h + 2.0 * k, radius + k, 1.6, [0, 0, 0, a]);
    }
    g.push_clip(x - 8.0, y + h * 0.5, w + 16.0, h * 0.5 + 10.0);
    for (k, a) in [(2.5, 22), (4.0, 14), (6.0, 8), (8.0, 4)] {
        g.round_rect_stroke(x - k * 0.5, y + k - k * 0.5, w + k, h + k, radius + k * 0.5, 2.0, [0, 0, 0, a]);
    }
    g.pop_clip();
}

/// 위에서 비친 빛과 유리 두께가 보이는 테. 윗변이 가장 밝고 아랫변에 되비침이 조금, 바깥 머리카락 선은 밝은 화면 위에서
/// 판을 가른다. 클립 하나마다 그리기가 한 번씩 끊기므로 같은 띠에 든 빛·테는 한 클립에 묶는다. 빛 띠는 높이에 상한을
/// 둔다 — 큰 판에서 높이 비례로 내리면 판 가운데에 가로 계단이 생긴다.
fn light(g: &mut GridRenderer, (x, y, w, h): Rect, radius: f32) {
    g.round_rect_stroke(x - 0.75, y - 0.75, w + 1.5, h + 1.5, radius + 0.75, 0.75, [0, 0, 0, 56]);
    g.round_rect_stroke(x, y, w, h, radius, 1.0, [255, 255, 255, 26]);
    g.push_clip(x, y, w, (h * 0.5).min(18.0));
    g.round_rect_fill(x, y, w, h, radius, [255, 255, 255, 9]);
    g.round_rect_stroke(x, y, w, h, radius, 1.0, [255, 255, 255, 60]);
    g.pop_clip();
    g.push_clip(x, y, w, (h * 0.24).min(8.0));
    g.round_rect_fill(x, y, w, h, radius, [255, 255, 255, 10]);
    g.round_rect_stroke(x, y, w, h, radius, 1.0, [255, 255, 255, 40]);
    g.pop_clip();
    g.push_clip(x, y + h * 0.72, w, h * 0.28);
    g.round_rect_stroke(x, y, w, h, radius, 1.0, [255, 255, 255, 30]);
    g.pop_clip();
}
