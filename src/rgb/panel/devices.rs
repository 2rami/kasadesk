use super::{center, fill, outline, Action, GridRenderer, Panel, Rect, Ui, AMBER, EDGE, LCD, MUTED, RAIN, SURFACE, TEXT};
use crate::rgb::controls::{video_address, EFFECTS, SCREEN_MODES};
use crate::rgb::{hex, LightPart, NAMES};
use crate::text::fit;

impl Panel {
    pub(super) fn sound(&self) -> bool {
        self.video_sound.unwrap_or_else(|| self.data.as_ref().and_then(|s| s.screen.as_ref()).is_some_and(|s| s.sound))
    }

    pub(super) fn input_url(&mut self, text: &str) {
        if self.replace_url {
            self.video_url.clear();
            self.replace_url = false;
        }
        // Keep one excess character so an overlong paste can never play a silently truncated URL.
        self.video_url.extend(text.chars().take(2001 - self.video_url.chars().count()));
    }

    fn option(&mut self, g: &mut GridRenderer, ui: &mut Ui, rect: Rect, label: &str, selected: bool, action: Action, enabled: bool) {
        fill(g, rect, 5.0, if selected { [41, 74, 64, 255] } else { SURFACE });
        if selected {
            outline(g, rect, 5.0, RAIN);
        }
        center(g, ui, rect, label, 12.0, if !enabled { MUTED } else if selected { RAIN } else { TEXT }, true);
        if enabled {
            self.hit(g, rect, action);
        }
    }

    pub(super) fn thermal(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, y, w, h): Rect, compact: bool) {
        let data = self.data.clone();
        let snapshot = data.as_deref();
        let screen = snapshot.and_then(|s| s.screen.as_ref());
        let enabled = self.ready();
        let d = if compact { 64.0 } else { 94.0 };
        let lcd = (x + 3.0, y + 2.0, d, d);
        fill(g, (lcd.0 - 2.0, lcd.1 - 2.0, d + 4.0, d + 4.0), d, EDGE);
        fill(g, lcd, d, [8, 15, 19, 255]);
        if let Some(img) = snapshot.and_then(|s| s.lcd.as_ref()) {
            if self.upload || !g.has_image(LCD) {
                g.update_image(LCD, img.as_raw(), img.width(), img.height());
                self.upload = false;
            }
            g.queue_image_above(LCD, lcd.0, lcd.1, d, d);
        } else {
            center(g, ui, lcd, "LCD 대기", 12.0, MUTED, false);
        }

        let left = lcd.0 + d + 12.0;
        let bw = (x + w - left - 6.0) / 3.0;
        let bh = if compact { 20.0 } else { 27.0 };
        ui.draw(g, left, y, "KRAKEN ELITE 360", 11.0, RAIN, true);
        for (i, (mode, label)) in SCREEN_MODES.into_iter().enumerate() {
            let top = y + if compact { 16.0 } else { 23.0 };
            let rect = (left + (i % 3) as f32 * (bw + 3.0), top + (i / 3) as f32 * (bh + 4.0), bw, bh);
            self.option(g, ui, rect, label, screen.and_then(|s| s.mode.as_deref()) == Some(mode), Action::ScreenMode(mode), enabled);
        }

        let row = y + d + if compact { 6.0 } else { 14.0 };
        let title = match screen {
            Some(s) if s.playing => format!("재생 중  ·  {}", if s.title.is_empty() { "영상" } else { &s.title }),
            Some(s) if !s.title.is_empty() && s.mode.as_deref() == Some("video") => format!("재생 대기  ·  {}", s.title),
            Some(_) => "영상 주소".into(),
            None => "화면 제어 연결 안 됨".into(),
        };
        let title = fit(g, ui, &title, 13.0, true, w);
        ui.draw(g, x, row, &title, 13.0, TEXT, true);
        let fy = row + if compact { 16.0 } else { 23.0 };
        let fh = if compact { 25.0 } else { 33.0 };
        let field = (x, fy, w, fh);
        fill(g, field, 5.0, [11, 18, 22, 255]);
        outline(g, field, 5.0, if self.editing_url { RAIN } else { EDGE });
        let url = if self.video_url.is_empty() { "YouTube 또는 http(s) 주소 붙여넣기" } else { &self.video_url };
        let url = fit(g, ui, url, 12.0, false, w - 16.0);
        ui.draw(g, x + 8.0, fy + (fh - 12.0) * 0.5, &url, 12.0, if self.video_url.is_empty() || !enabled { MUTED } else { TEXT }, false);
        if enabled { self.hit(g, field, Action::VideoUrl); }

        let by = fy + fh + 4.0;
        let half = (w - 4.0) * 0.5;
        let sound = self.sound();
        self.option(g, ui, (x, by, half, fh), if sound { "영상 소리 켬" } else { "영상 소리 끔" }, sound, Action::Sound, enabled);
        self.option(g, ui, (x + half + 4.0, by, half, fh), "링크 재생", false, Action::Play, enabled && video_address(&self.video_url).is_some());

        let ey = by + fh + 4.0;
        let error = self.error.as_deref().or_else(|| screen.and_then(|s| (!s.error.is_empty()).then_some(s.error.as_str())))
            .or_else(|| (!self.video_url.is_empty() && video_address(&self.video_url).is_none()).then_some("http(s) 영상 주소를 2000자 이내로 입력해 주세요"));
        if let Some(error) = error {
            let error = fit(g, ui, error, 11.0, false, w);
            ui.draw(g, x, ey, &error, 11.0, AMBER, false);
        }

        let sy = y + h - if compact { 28.0 } else { 40.0 };
        g.rect(x, sy, w, 1.0, EDGE);
        let stats = [
            ("냉각수", snapshot.and_then(|s| s.liquid).map(|n| format!("{n:.1}°C"))),
            ("펌프", snapshot.and_then(|s| s.pump).map(|n| format!("{n} RPM"))),
            ("GPU", snapshot.and_then(|s| s.gpu).map(|n| format!("{n:.0}°C"))),
            (NAMES[self.fan], self.current().rpm.map(|n| format!("{n} RPM"))),
        ];
        for (i, (label, value)) in stats.into_iter().enumerate() {
            let sx = x + i as f32 * w * 0.25;
            ui.draw(g, sx, sy + 4.0, label, 10.5, MUTED, false);
            ui.draw(g, sx, sy + if compact { 17.0 } else { 21.0 }, value.as_deref().unwrap_or("—"), 12.0, TEXT, true);
        }
    }

    pub(super) fn pc(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, y, w, h): Rect, compact: bool) {
        let data = self.data.clone();
        let light = data.as_ref().and_then(|s| s.light.as_ref());
        let mode = light.and_then(|l| l.mode.as_deref());
        let enabled = self.ready();
        let bh = if compact { 21.0 } else { 30.0 };
        let bw = (w - 12.0) / 4.0;
        ui.draw(g, x, y + (bh - 15.0) * 0.5, "조명 효과", 15.0, TEXT, true);
        for (i, (power, label)) in [("on", "켜기"), ("off", "끄기")].into_iter().enumerate() {
            let rect = (x + (i + 2) as f32 * (bw + 4.0), y, bw, bh);
            self.option(g, ui, rect, label, mode.is_some_and(|v| (v == "off") == (power == "off")), Action::LightMode(power), enabled);
        }
        let top = y + bh + if compact { 5.0 } else { 10.0 };
        for (i, (effect, label)) in EFFECTS.into_iter().enumerate() {
            let rect = (x + (i % 4) as f32 * (bw + 4.0), top + (i / 4) as f32 * (bh + 3.0), bw, bh);
            self.option(g, ui, rect, label, mode == Some(effect), Action::LightMode(effect), enabled);
        }
        let label_y = top + 3.0 * (bh + 3.0) + if compact { 2.0 } else { 12.0 };
        ui.draw(g, x, label_y, "단색 · 숨쉬기 색", 12.0, MUTED, true);
        if light.is_some() {
            let bar_y = label_y + if compact { 16.0 } else { 23.0 };
            self.color_controls(g, ui, (x, bar_y, w, y + h - bar_y), compact);
        }
    }

    pub(super) fn ram(&mut self, g: &mut GridRenderer, ui: &mut Ui, (x, y, w, h): Rect, compact: bool) {
        let device = self.data.as_ref().and_then(|s| s.ram);
        ui.draw(g, x, y, LightPart::Ram.name(), if compact { 17.0 } else { 23.0 }, TEXT, true);
        let cy = y + if compact { 25.0 } else { 38.0 };
        let card = (x, cy, w, if compact { 27.0 } else { 40.0 });
        let mode = match device {
            Some(d) => d.fixed.map_or_else(|| "효과 따르기".into(), |c| format!("고정 색   #{}", hex(c))),
            None => "연결 안 됨".to_owned(),
        };
        Self::color_status(g, ui, card, &mode, device.and_then(|d| d.fixed));
        if device.is_some() {
            let note = cy + card.3 + if compact { 6.0 } else { 14.0 };
            ui.draw(g, x, note, "장치 동기화와 ‘램 포함’을 켜면 두 램에 적용돼요", 11.5, MUTED, false);
            let bar_y = note + if compact { 17.0 } else { 26.0 };
            self.color_controls(g, ui, (x, bar_y, w, y + h - bar_y), compact);
        }
    }
}
