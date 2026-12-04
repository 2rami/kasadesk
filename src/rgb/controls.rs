use serde::Deserialize;
use serde_json::{json, Value};

use super::{hex, parse_color, Color};

pub const SCREEN_MODES: [(&str, &str); 5] = [
    ("stats", "상태판"), ("sync", "PC 색"), ("mirror", "미러"), ("video", "영상"), ("off", "끔"),
];

pub const EFFECTS: [(&str, &str); 11] = [
    ("ice", "아이스"), ("wave", "웨이브"), ("rainbow", "무지개"), ("breathe", "숨쉬기"),
    ("static", "단색"), ("soft", "소프트"), ("depth", "깊이"), ("screen", "화면 색"),
    ("pulse", "펄스"), ("vu", "음량"), ("spectrum", "스펙트럼"),
];

#[derive(Deserialize)]
pub struct Screen {
    pub mode: Option<String>,
    pub title: String,
    pub playing: bool,
    pub error: String,
    pub sound: bool,
}

#[derive(Deserialize)]
pub struct PcLight {
    pub mode: Option<String>,
    pub color: Option<String>,
}

#[derive(Clone, Copy)]
pub struct DeviceLight {
    pub fixed: Option<Color>,
}

impl DeviceLight {
    pub fn parse(device: &Value) -> Option<Self> {
        let fixed = match device.get("fixed")? {
            Value::Null => None,
            color => Some(parse_color(color.as_str()?)?),
        };
        Some(Self { fixed })
    }
}

pub fn video_address(text: &str) -> Option<String> {
    if text.len() > 2000 || text.contains(char::is_whitespace) || text.contains(char::is_control)
        || !(text.starts_with("https://") || text.starts_with("http://"))
    {
        return None;
    }
    let url = reqwest::Url::parse(text).ok()?;
    url.host()?;
    // The bridge accepts printable ASCII, so encode international URLs before counting wire bytes.
    let address = if text.is_ascii() { text.to_owned() } else { url.to_string() };
    (address.len() <= 2000).then_some(address)
}

pub enum Edit {
    Color(&'static str, Option<Color>),
    ScreenMode(&'static str),
    Video(String, bool),
    LightMode(&'static str),
    LightColor(Color),
}

impl Edit {
    pub fn request(&self) -> Value {
        match self {
            Self::Color(spot, color) => json!({"op":"color", "spot":spot, "color":color.map(hex)}),
            Self::ScreenMode(mode) => json!({"op":"screen", "mode":mode}),
            Self::Video(url, sound) => json!({"op":"screen", "video":url, "sound":sound}),
            Self::LightMode(mode) => json!({"op":"light", "mode":mode}),
            Self::LightColor(color) => json!({"op":"light", "color":hex(*color)}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn videos_use_an_http_address_within_the_wire_limit() {
        let base = "https://example.org/";
        let limit = format!("{base}{}", "a".repeat(2000 - base.len()));
        assert_eq!(video_address(&limit).as_deref(), Some(limit.as_str()));
        assert!(video_address(&(limit + "a")).is_none());
        for invalid in ["file:///tmp/video", "https://", "https://exa mple.org", "https://host/\nvideo"] {
            assert!(video_address(invalid).is_none());
        }
        assert_eq!(video_address("http://example.org/빛").as_deref(), Some("http://example.org/%EB%B9%9B"));
    }

    #[test]
    fn edits_only_send_the_fields_being_changed() {
        assert_eq!(Edit::LightMode("on").request(), json!({"op":"light","mode":"on"}));
        assert_eq!(Edit::LightColor([0, 1, 2]).request(), json!({"op":"light","color":"000102"}));
        assert_eq!(Edit::ScreenMode("video").request(), json!({"op":"screen","mode":"video"}));
        assert_eq!(Edit::Video("https://x.test/".into(), false).request(),
            json!({"op":"screen","video":"https://x.test/","sound":false}));
        assert_eq!(Edit::Color("ram", None).request(), json!({"op":"color","spot":"ram","color":null}));
    }
}
