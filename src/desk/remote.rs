use std::time::Instant;

use crate::{
    glass::{self, Icon, GLYPH, HOVER, LIT, PROMINENT},
    text::{fit, Ui},
    theme::{CHARCOAL, CLOUD, MIST, RAIN},
};
use kasa_castview::{contains, zoomed, Layout, Rect, ScreenView, Surface};
use kasa_gridview::GridRenderer;

const BAR: f32 = 38.0;
const TOP: f32 = 10.0;
const SIDE: f32 = 12.0;
const GAP: f32 = 8.0;
/// 유리 판 가장자리와 안쪽 칸 사이 — 밝힌 칸이 테에 닿지 않게.
const INSET: f32 = 3.0;
const SLOT: f32 = 40.0;
const ICON: f32 = 18.0;
const FONT: f32 = 12.5;
const FAR: &str = "두 기기를 바로 잇지 못해 먼 중계 서버를 거쳐요. 느리고 화질이 낮고 소리가 안 나요";

fn upload(g: &mut GridRenderer, v: &mut ScreenView, key: &str) {
    let next = v.new_surface().or_else(|| if g.has_image(key) { None } else { v.current_surface() });
    let Some((ptr, handle, width, height)) = next else { return };
    let start = Instant::now();
    #[cfg(target_os = "macos")]
    let shared = {
        let _ = handle;
        // ScreenView retains the decoded surface for the duration of the GPU upload.
        unsafe { g.set_image_iosurface(key, ptr, width, height) }
    };
    #[cfg(windows)]
    let shared = unsafe { g.set_image_d3d11(key, ptr, handle, width, height) };
    #[cfg(not(any(target_os = "macos", windows)))]
    let shared = {
        let _ = (ptr, handle, width, height);
        false
    };
    if !shared {
        v.copy_latest(|pixels, w, h, stride| g.update_image_bgra(key, pixels, w, h, stride));
    }
    v.note_upload(start.elapsed(), shared);
}

#[derive(Clone, Copy)]
enum Button {
    Full,
    Feedback,
    Audio,
    Keys,
    Control,
    Display,
    Zoom,
}

/// 유리 판 한 칸. 글이 있으면 아이콘 옆에 쓰고, 없으면 손이 닿을 때 `tip` 을 말풍선으로 띄운다.
struct Item {
    act: Button,
    icon: Icon,
    text: Option<String>,
    tip: String,
    on: bool,
}

impl Item {
    fn new(act: Button, icon: Icon, tip: impl Into<String>, on: bool) -> Self {
        Self { act, icon, text: None, tip: tip.into(), on }
    }
    fn width(&self, g: &mut GridRenderer, ui: &mut Ui) -> f32 {
        match &self.text {
            Some(t) => 11.0 + ICON + 6.0 + ui.measure(g, t, FONT, true) + 13.0,
            None => SLOT,
        }
    }
}

const BACK: Rect = (SIDE, TOP, BAR, BAR);
/// 「내 기기」 동그라미 오른쪽 — 이보다 왼쪽으로는 아무것도 못 온다.
const FLOOR: f32 = SIDE + BAR + GAP;

/// 도구막대 자리 셈.
#[derive(Debug, PartialEq)]
struct Bar {
    control: Option<Rect>,
    show_label: bool,
    group: Rect,
    /// 이름 판이 쓸 수 있는 폭.
    name_room: f32,
}

/// 「조작」 판은 늘 첫 줄 오른쪽 끝. 아이콘 판이 그 왼쪽에 안 들어가면 「조작」 글을 먼저 접고(동그라미), 그래도 안 되면
/// 아이콘 판을 둘째 줄 오른쪽으로 내린다. `labelled` 는 글을 단 「조작」 판 폭 — 장이 없으면 None(판이 없다).
fn arrange(width: f32, group_w: f32, labelled: Option<f32>) -> Bar {
    let fits = |control_w: f32| width - SIDE - control_w - GAP - group_w >= FLOOR;
    let show_label = labelled.is_some_and(fits);
    let control = labelled.map(|w| {
        let w = if show_label { w } else { BAR };
        (width - SIDE - w, TOP, w, BAR)
    });
    let right = control.map_or(width - SIDE, |c| c.0 - GAP);
    if right - group_w >= FLOOR {
        let group = (right - group_w, TOP, group_w, BAR);
        Bar { control, show_label, group, name_room: group.0 - GAP - FLOOR }
    } else {
        Bar { control, show_label, group: (width - SIDE - group_w, TOP + BAR + GAP, group_w, BAR), name_room: right - FLOOR }
    }
}

/// 손이 닿은 도구막대 단추 자리. 이것이 바뀔 때만 다시 그리면 장이 안 오는 멈춘 화면에서도 밝힘·말풍선이 따라온다.
pub(super) fn hot(v: &ScreenView, p: (f64, f64)) -> Option<Rect> {
    let layout = v.layout.as_ref();
    v.extra
        .iter()
        .copied()
        .chain(layout.map(|l| l.toggle))
        .chain(layout.and_then(|l| l.key_button))
        .chain(layout.and_then(|l| l.zoom_chip))
        .chain(layout.and_then(|l| l.display_chip))
        .chain(v.audio.pill)
        .find(|r| contains(*r, p))
}

/// 위 왼쪽에 「내 기기」 동그라미와 기기 이름 판, 오른쪽에 아이콘 유리 판과 「조작」 판을 띄운다. 창이 좁으면 「조작」 글을
/// 먼저 접고, 그래도 안 들어가면 아이콘 판을 둘째 줄로 내린다. 이름 판은 남는 자리에만 줄여 넣는다.
/// `far` 는 공용 중계로 붙은 화면 — 참이면 까닭도 아래에 띄운다.
pub(super) fn paint(
    g: &mut GridRenderer,
    ui: &mut Ui,
    v: &mut ScreenView,
    key: &str,
    slot: Rect,
    on: Surface,
    cursor: (f32, f32),
    fullscreen: bool,
    feedback: bool,
    far: Option<bool>,
) {
    v.surface = on;
    upload(g, v, key);
    let (_, _, width, height) = slot;
    let live = v.has_frame();
    let frame = v.frame_size();
    let (image, uv) = zoomed(slot, frame, v.zoom, v.focus);
    if live {
        g.push_clip(0.0, 0.0, width, height);
        g.queue_image_region(key, image, uv);
        g.pop_clip();
    } else {
        let status = fit(g, ui, &v.status(), 14.0, false, width - 30.0).into_owned();
        let tw = ui.measure(g, &status, 14.0, false);
        ui.draw(g, (width - tw) * 0.5, height * 0.5, &status, 14.0, MIST, false);
    }
    let p = (f64::from(cursor.0), f64::from(cursor.1));
    let back_drop = live.then_some(glass::Backdrop { key, image, uv });

    let mut items = Vec::new();
    if live {
        if let Some((at, n, _)) = v.display_cycle() {
            items.push(Item { text: Some(format!("{at}/{n}")), ..Item::new(Button::Display, Icon::Monitor, "다음 화면", false) });
        }
        if v.zoom > 1.001 {
            items.push(Item {
                text: Some(format!("{:.0}%", v.zoom * 100.0)),
                ..Item::new(Button::Zoom, Icon::ZoomIn, "맞춤 크기로", false)
            });
        }
        if v.audio.shown() && far.is_none() {
            let icon = if v.audio.on { Icon::Sound } else { Icon::Muted };
            items.push(Item::new(Button::Audio, icon, v.audio.text(), false));
        }
    }
    items.push(Item::new(Button::Feedback, Icon::Click, "입력 표시", feedback));
    items.push(if fullscreen {
        Item::new(Button::Full, Icon::Minimize, "창으로", false)
    } else {
        Item::new(Button::Full, Icon::Maximize, "전체 화면", false)
    });
    if live && v.control {
        items.push(Item::new(Button::Keys, Icon::Keyboard, "특수 키", v.key_menu.is_some()));
    }
    let widths: Vec<f32> = items.iter().map(|i| i.width(g, ui)).collect();
    let group_w = INSET * 2.0 + widths.iter().sum::<f32>();

    let control_label = if v.control { "조작 중" } else { "보기 전용" };
    let control_icon = if v.control { Icon::Pointer } else { Icon::Eye };
    let labelled = 14.0 + 17.0 + 7.0 + ui.measure(g, control_label, 13.0, true) + 16.0;
    let Bar { control, show_label, group, name_room } = arrange(width, group_w, live.then_some(labelled));
    let back = BACK;

    glass::capsule(g, back_drop, back, BAR / 2.0, glass::CLEAR);
    if contains(back, p) {
        glass::well(g, inset(back), HOVER);
    }
    glass::icon(g, Icon::Back, center(back), 20.0, GLYPH);

    if name_room >= 96.0 {
        let name = fit(g, ui, &v.label, 13.0, true, name_room - 45.0).into_owned();
        let status = match (live, far) {
            (false, _) => String::new(),
            (true, None) => v.hud(),
            (true, Some(_)) => v.hud().replace("중계", "먼 중계"),
        };
        let text_w = ui.measure(g, &name, 13.0, true).max(ui.measure(g, &status, 10.5, false));
        let r = (FLOOR, TOP, (text_w + 45.0).min(name_room), BAR);
        glass::capsule(g, back_drop, r, BAR / 2.0, glass::CLEAR);
        let name_y = if live { r.1 + 5.5 } else { r.1 + 12.0 };
        g.round_rect_fill(r.0 + 15.0, name_y + 4.0, 6.0, 6.0, 3.0, if live { RAIN } else { MIST });
        ui.draw(g, r.0 + 28.0, name_y, &name, 13.0, CLOUD, true);
        if live {
            ui.draw(g, r.0 + 28.0, r.1 + 21.5, &status, 10.5, MIST, false);
        }
    }

    glass::capsule(g, back_drop, group, BAR / 2.0, glass::CLEAR);
    let mut boxes: Vec<(Item, Rect)> = Vec::with_capacity(items.len() + 1);
    let mut x = group.0 + INSET;
    let last = items.len().saturating_sub(1);
    for (i, (item, w)) in items.into_iter().zip(widths).enumerate() {
        let cell = (x, group.1, w, BAR);
        // 바깥 두 칸은 판 끝까지 눌리게 — 테 안쪽에 안 눌리는 틈이 없도록.
        let lead = if i == 0 { INSET } else { 0.0 };
        let trail = if i == last { INSET } else { 0.0 };
        let hit = (x - lead, group.1, w + lead + trail, BAR);
        let well = (x + 1.0, group.1 + INSET, w - 2.0, BAR - INSET * 2.0);
        if item.on {
            glass::well(g, well, LIT);
        } else if contains(hit, p) {
            glass::well(g, well, HOVER);
        }
        let tint = if item.on { RAIN } else { GLYPH };
        match &item.text {
            Some(t) => {
                glass::icon(g, item.icon, (x + 11.0 + ICON / 2.0, group.1 + BAR / 2.0), ICON, tint);
                ui.draw(g, x + 11.0 + ICON + 6.0, group.1 + 12.0, t, FONT, tint, true);
            }
            None => glass::icon(g, item.icon, center(cell), ICON, tint),
        }
        boxes.push((item, hit));
        x += w;
    }

    if let Some(r) = control {
        glass::capsule(g, back_drop, r, BAR / 2.0, if v.control { PROMINENT } else { glass::CLEAR });
        let ink = if v.control { CHARCOAL } else { GLYPH };
        if !v.control && contains(r, p) {
            glass::well(g, inset(r), HOVER);
        }
        if show_label {
            glass::icon(g, control_icon, (r.0 + 14.0 + 8.5, r.1 + BAR / 2.0), 17.0, ink);
            ui.draw(g, r.0 + 14.0 + 17.0 + 7.0, r.1 + 11.5, control_label, 13.0, ink, true);
        } else {
            glass::icon(g, control_icon, center(r), 17.0, ink);
        }
        let tip = if show_label { String::new() } else { control_label.to_string() };
        boxes.push((Item::new(Button::Control, control_icon, tip, v.control), r));
    }

    v.extra = vec![(0.0, 0.0, 0.0, 0.0); 3];
    v.extra[0] = back;
    v.audio.pill = None;
    let mut layout = Layout {
        slot,
        image,
        uv,
        frame,
        toggle: (0.0, 0.0, 0.0, 0.0),
        display_chip: None,
        key_button: None,
        zoom_chip: None,
    };
    for (item, r) in &boxes {
        match item.act {
            Button::Full => v.extra[1] = *r,
            Button::Feedback => v.extra[2] = *r,
            Button::Display => layout.display_chip = Some(*r),
            Button::Zoom => layout.zoom_chip = Some(*r),
            Button::Audio => v.audio.pill = Some(*r),
            Button::Keys => layout.key_button = Some(*r),
            Button::Control => layout.toggle = *r,
        }
    }
    if !v.control || !live {
        v.key_menu = None;
    }

    let tip = if contains(back, p) {
        Some(("내 기기".to_string(), back))
    } else {
        boxes.iter().find(|(_, r)| contains(*r, p)).filter(|(i, _)| !i.tip.is_empty()).map(|(i, r)| (i.tip.clone(), *r))
    };
    if let Some((text, anchor)) = tip.filter(|_| v.key_menu.is_none()) {
        let tw = ui.measure(g, &text, 12.0, true) + 22.0;
        let tx = (anchor.0 + (anchor.2 - tw) / 2.0).clamp(6.0, (width - tw - 6.0).max(6.0));
        let r = (tx, anchor.1 + anchor.3 + 8.0, tw, 26.0);
        glass::capsule(g, back_drop, r, r.3 / 2.0, glass::DENSE);
        ui.draw(g, r.0 + 11.0, r.1 + 6.5, &text, 12.0, CLOUD, true);
    }

    if let (Some(key_rect), Some(_)) = (layout.key_button, v.key_menu.as_ref()) {
        let keys = v.special_keys();
        let row = 28.0;
        let h = row * keys.len() as f32 + 12.0;
        let w = keys.iter().map(|(t, _, _)| ui.measure(g, t, 12.5, false)).fold(0.0, f32::max) + 36.0;
        let x = (key_rect.0 + key_rect.2 - w).max(4.0);
        let y = (key_rect.1 + key_rect.3 + 8.0).min((height - h - 4.0).max(4.0));
        glass::capsule(g, back_drop, (x, y, w, h), 16.0, glass::DENSE);
        let mut rows = Vec::new();
        for (i, (t, _, _)) in keys.iter().enumerate() {
            let r = (x, y + 6.0 + i as f32 * row, w, row);
            if contains(r, p) {
                glass::well(g, (x + 6.0, r.1 + 1.0, w - 12.0, row - 2.0), HOVER);
            }
            ui.draw(g, x + 18.0, r.1 + 7.5, t, 12.5, CLOUD, false);
            rows.push((r, i));
        }
        v.key_menu = Some(rows);
    }
    if live {
        let note = v.input_note().filter(|_| v.control);
        let msg = match note.as_deref().or(Some(v.preedit.as_str()).filter(|_| v.control)) {
            None | Some("") if far == Some(true) => FAR,
            msg => msg.unwrap_or_default(),
        };
        if !msg.is_empty() {
            let msg = fit(g, ui, msg, 13.0, false, width - 50.0);
            let tw = ui.measure(g, &msg, 13.0, false);
            let r = ((width - tw - 32.0) * 0.5, height - 86.0, tw + 32.0, 32.0);
            glass::capsule(g, back_drop, r, 16.0, glass::DENSE);
            ui.draw(g, r.0 + 16.0, r.1 + 8.5, &msg, 13.0, CLOUD, false);
        }
    }
    v.layout = live.then_some(layout);
}

fn center(r: Rect) -> (f32, f32) {
    (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0)
}

fn inset(r: Rect) -> Rect {
    (r.0 + INSET, r.1 + INSET, r.2 - INSET * 2.0, r.3 - INSET * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: f32 = INSET * 2.0 + SLOT * 4.0;
    const LABELLED: f32 = 99.0;

    #[test]
    fn wide_window_keeps_one_row_with_the_control_label() {
        let bar = arrange(1280.0, GROUP, Some(LABELLED));
        let control = bar.control.unwrap();
        assert!(bar.show_label);
        assert_eq!(control.0 + control.2, 1280.0 - SIDE);
        assert_eq!(bar.group.1, TOP);
        assert_eq!(bar.group.0 + bar.group.2, control.0 - GAP);
        assert!(bar.name_room > 600.0);
    }

    #[test]
    fn narrow_window_folds_the_control_label_before_wrapping() {
        let need = FLOOR + GROUP + GAP + LABELLED + SIDE;
        let bar = arrange(need - 1.0, GROUP, Some(LABELLED));
        assert!(!bar.show_label);
        assert_eq!(bar.control.unwrap().2, BAR);
        assert_eq!(bar.group.1, TOP);
        assert!(bar.group.0 >= FLOOR);
    }

    #[test]
    fn narrower_window_drops_the_icons_to_a_second_row() {
        let bar = arrange(FLOOR + GROUP + GAP + BAR + SIDE - 1.0, GROUP, Some(LABELLED));
        let control = bar.control.unwrap();
        assert_eq!(bar.group.1, TOP + BAR + GAP);
        assert_eq!(bar.group.0 + bar.group.2, control.0 + control.2);
        assert_eq!(bar.name_room, control.0 - GAP - FLOOR, "이름 판은 첫 줄의 빈자리를 쓴다");
    }

    #[test]
    fn without_a_frame_the_icons_take_the_right_edge() {
        let bar = arrange(800.0, GROUP, None);
        assert_eq!(bar.control, None);
        assert_eq!(bar.group.0 + bar.group.2, 800.0 - SIDE);
    }
}
