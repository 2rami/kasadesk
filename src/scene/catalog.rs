use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{bail, ensure, Context, Result};
use glam::{vec3, Vec3};
use serde_json::Value;

use super::mesh::{Model, Vertex};
use crate::roster::{DeviceKind, Machine};

pub const ATLAS_EDGE: u32 = 1024;
// Limit the filter footprint because neighboring atlas tiles use different materials.
pub const ATLAS_MIPS: u32 = 5;
pub const VENDOR_MATERIAL: f32 = 32.0;

pub struct Geometry {
    pub mesh: super::lod::IndexedModel,
    pub atlas: Vec<image::RgbaImage>,
    pub center: Vec3,
    pub half: Vec3,
    pub screen: Option<super::panel::Panel>,
}

pub struct Asset {
    pub name: String,
    pub model: Model,
    pub geometry: Option<Geometry>,
}

#[derive(Default)]
pub struct Catalog {
    pub assets: Vec<Asset>,
    indices: HashMap<String, usize>,
    manifest: Value,
}

pub fn library() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let Some(dir) = directory() else { return Catalog::default() };
        Catalog::open(&dir).unwrap_or_else(|e| {
            eprintln!("[models] {}: {e:#}", dir.display());
            Catalog::default()
        })
    })
}

fn directory() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("KASADESK_MODEL_DIR").filter(|s| !s.is_empty()) {
        return Some(dir.into());
    }
    #[cfg(target_os = "macos")]
    let base = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    Some(base.join("KasaDesk").join("Models"))
}

impl Catalog {
    fn open(dir: &Path) -> Result<Self> {
        let builtin: Value = serde_json::from_str(include_str!("../../scripts/official-models.json"))?;
        let mut manifest: Value = match std::fs::File::open(dir.join("catalog.json")) {
            Ok(f) => serde_json::from_reader(f)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => builtin.clone(),
            Err(e) => return Err(e.into()),
        };
        // A pack prepared by an older script keeps its own choices; only fallbacks it never knew are added.
        for (key, model) in builtin["defaults"].as_object().into_iter().flatten() {
            if manifest["defaults"][key].is_null() { manifest["defaults"][key] = model.clone(); }
        }
        let bindings = dir.join("bindings.json");
        if bindings.is_file() {
            let overrides: HashMap<String, Value> = serde_json::from_reader(std::fs::File::open(bindings)?)?;
            for (key, binding) in overrides { manifest["devices"][key] = binding; }
        }
        let models = manifest["models"].as_object().context("models must be an object")?;
        ensure!(models.len() <= 32, "too many model entries");
        let mut assets = Vec::new();
        let mut indices = HashMap::new();
        let mut remaining_vertices = 4_000_000;
        for (key, value) in models {
            ensure!(!key.is_empty() && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'), "invalid model key");
            let model = Model::parse(value["kind"].as_str().context("missing model kind")?).context("unknown model kind")?;
            let name = value["name"].as_str().unwrap_or(key).to_owned();
            let file = value["cache"].as_str().filter(|f| {
                f.ends_with(".kdm") && f.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'))
            });
            let geometry = if let Some(path) = file.map(|f| dir.join(f)).filter(|p| p.is_file()) {
                match Geometry::load(&path, model, assets.len(), remaining_vertices, value["width_m"].as_f64(), value["screen_offset_m"].as_f64().unwrap_or(0.0)) {
                    Ok(g) => { remaining_vertices -= g.mesh.body.len() + g.mesh.glass.len(); Some(g) }
                    Err(e) => { eprintln!("[models] {key}: {e:#}"); None }
                }
            } else { None };
            let geometry = geometry.or_else(|| {
                (key == "hyte-y60" && model == Model::Tower).then(super::mesh::y60::geometry)
            });
            indices.insert(key.clone(), assets.len());
            assets.push(Asset { name, model, geometry });
        }
        for (model, geometry) in [
            (Model::SpeakerLeft, super::mesh::g560::satellite(false)),
            (Model::SpeakerRight, super::mesh::g560::satellite(true)),
            (Model::Subwoofer, super::mesh::g560::subwoofer()),
        ] {
            indices.insert(model.key().into(), assets.len());
            assets.push(Asset { name: "Logitech G560".into(), model, geometry: Some(geometry) });
        }
        Ok(Self { assets, indices, manifest })
    }

    fn binding<'a>(&'a self, machine: &Machine, slot: &str) -> Option<&'a str> {
        let bindings = &self.manifest["devices"];
        [machine.kasanet["id"].as_str(), machine.account.as_deref(), Some(machine.label.as_str()), machine.model_id.as_deref()]
            .into_iter().flatten().find_map(|id| bindings[id][slot].as_str())
    }

    pub fn is_y60(&self, asset: Option<usize>) -> bool {
        asset.is_some() && asset == self.indices.get("hyte-y60").copied()
    }

    pub fn description(&self, machine: &Machine) -> Option<&str> {
        self.binding(machine, "description")
    }

    pub fn kind(&self, machine: &Machine) -> DeviceKind {
        if machine.rgb_owner.is_some() || self.binding(machine, "case").is_some() {
            return DeviceKind::Desktop;
        }
        let fallback = if !machine.kind.on_rack() && self.binding(machine, "display").is_some() { DeviceKind::Desktop } else { machine.kind };
        // A name or model id the pack does not know still gets the nearest product, so every device shows a body.
        let family = match fallback {
            DeviceKind::Laptop => Some(Model::Laptop), DeviceKind::Air => Some(Model::Air), DeviceKind::Pro => Some(Model::Pro),
            DeviceKind::Mini => Some(Model::Mini), DeviceKind::MiniM4 => Some(Model::MiniM4), DeviceKind::Desktop => None,
        };
        self.binding(machine, "computer")
            .or_else(|| self.manifest["defaults"][family?.key()].as_str())
            .and_then(|key| self.indices.get(key)).map_or(fallback, |i| {
            match self.assets[*i].model {
                Model::Pro => DeviceKind::Pro, Model::Air => DeviceKind::Air, Model::Laptop => DeviceKind::Laptop,
                Model::Mini => DeviceKind::Mini, Model::MiniM4 => DeviceKind::MiniM4, _ => machine.kind,
            }
        })
    }

    pub fn resolve(&self, machine: &Machine, model: Model) -> Option<usize> {
        let slot = match model {
            Model::Monitor => "display",
            Model::Tower => "case",
            Model::SpeakerLeft | Model::SpeakerRight | Model::Subwoofer => return self.indices.get(model.key()).copied(),
            _ => "computer",
        };
        let default_key = if model == Model::Monitor && self.kind(machine).on_rack() { "mini-display" } else { model.key() };
        let key = self.binding(machine, slot)
            .or_else(|| (model == Model::Tower && machine.rgb_owner.is_some()).then_some("hyte-y60"))
            .or_else(|| self.manifest["defaults"][default_key].as_str())?;
        self.indices.get(key).copied().filter(|&i| self.assets[i].model == model)
    }
}

impl Geometry {
    fn load(path: &Path, model: Model, layer: usize, remaining: usize, width_m: Option<f64>, screen_offset_m: f64) -> Result<Self> {
        let f = std::fs::File::open(path)?;
        let length = f.metadata()?.len();
        let mut f = BufReader::new(f);
        let mut header = [0; 12];
        f.read_exact(&mut header)?;
        ensure!(&header[..4] == b"KDM1", "unsupported model format");
        let count = u32::from_le_bytes(header[4..8].try_into()?) as usize;
        let tex_bytes = u32::from_le_bytes(header[8..].try_into()?) as usize;
        ensure!(count > 0 && count <= remaining.min(3_000_000) && count % 3 == 0, "invalid vertex count");
        ensure!(tex_bytes <= 12 << 20 && length == (12 + count * 48 + tex_bytes) as u64, "invalid model length");
        let mut vertices = vec![bytemuck::Zeroable::zeroed(); count];
        f.read_exact(bytemuck::cast_slice_mut::<Vertex, u8>(&mut vertices))?;
        let (anchor, half) = model.hull();
        let scale = width_m.map_or(half.x * 2.0, |w| (w as f32 / 0.127).clamp(0.1, half.x * 2.0));
        // KDM1 originally marked every emissive material as a display. A non-emissive
        // marked material is the explicit panel; other emitters on that model are trim.
        let explicit_panel = vertices.iter().any(|v| v.material[3] == 2.0);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for v in &mut vertices {
            let p = Vec3::from_array(v.point);
            ensure!(p.is_finite() && p.abs().max_element() < 8.0 && Vec3::from_array(v.normal).is_finite()
                && v.material.iter().chain(&v.uv).all(|n| n.is_finite()), "invalid vertex");
            let mut world = p * scale + vec3(0.0, 0.0, anchor.z);
            let mut flags = v.material[3] as u8;
            if explicit_panel && flags == 3 { flags = 1; }
            if flags & 2 != 0 {
                // Some AR files put opaque cover glass above the original luminous panel in this renderer.
                world.z += (screen_offset_m as f32).clamp(0.0, 0.005) / 0.127;
            }
            v.material[3] = VENDOR_MATERIAL + layer as f32 + 32.0 * f32::from(flags & 3);
            v.point = world.to_array();
            lo = lo.min(world);
            hi = hi.max(world);
        }
        let mut png = vec![0; tex_bytes];
        f.read_exact(&mut png)?;
        let reader = image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png);
        if reader.into_dimensions()? != (ATLAS_EDGE, ATLAS_EDGE) { bail!("unexpected atlas dimensions") }
        let mut atlas = vec![image::load_from_memory_with_format(&png, image::ImageFormat::Png)?.into_rgba8()];
        for level in 1..ATLAS_MIPS {
            let edge = ATLAS_EDGE >> level;
            atlas.push(image::imageops::resize(atlas.last().unwrap(), edge, edge, image::imageops::FilterType::Triangle));
        }
        let screen = super::panel::Panel::measure(&vertices);
        let center = (lo+hi)*0.5;
        let half = (hi-lo)*0.5;
        let mesh = super::lod::IndexedModel::new(&vertices, vertices.len(), center, half);
        Ok(Self { mesh, atlas, screen, center, half })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn y60_is_available_without_a_download_and_only_the_panes_are_translucent() {
        let missing = std::env::temp_dir().join(format!("kasadesk-no-pack-{}", std::process::id()));
        let catalog = Catalog::open(&missing).unwrap();
        let geometry = catalog.assets[catalog.indices["hyte-y60"]].geometry.as_ref().unwrap();
        assert!((geometry.half.y * 2.0 * 127.0 - 462.0).abs() < 0.1);
        let m = &geometry.mesh;
        let body = &m.indices[m.body.start as usize..m.body.end as usize];
        let glass = &m.indices[m.glass.start as usize..m.glass.end as usize];
        assert!(m.far.len() < body.len());
        assert!(body.iter().all(|&i| m.vertices[i as usize].material[3] != 15.0));
        assert_eq!(glass.len(), 3 * 6);
        assert!(glass.iter().all(|&i| m.vertices[i as usize].material[3] == 15.0));
        assert!(m.vertices.iter().all(|v| Vec3::from_array(v.normal).is_finite()));
    }

    #[test]
    fn a_bound_desktop_resolves_its_display_and_case_even_with_an_old_roster() {
        let catalog = Catalog {
            assets: vec![
                Asset { name: "monitor".into(), model: Model::Monitor, geometry: None },
                Asset { name: "case".into(), model: Model::Tower, geometry: None },
            ],
            indices: [("monitor".into(), 0), ("case".into(), 1)].into(),
            manifest: json!({"devices":{"pc-id":{"display":"monitor","case":"case"}}}),
        };
        let machine = Machine {
            display_name: None,
            label: "renamed machine".into(), kind: DeviceKind::Mini, model_id: None,
            kasanet: json!({"id":"pc-id"}), fresh: false, account: None, rgb_owner: None,
        };
        assert_eq!(catalog.kind(&machine), DeviceKind::Desktop);
        assert_eq!(catalog.resolve(&machine, Model::Monitor), Some(0));
        assert_eq!(catalog.resolve(&machine, Model::Tower), Some(1));
        assert_eq!(catalog.resolve(&machine, Model::Mini), None);
    }

    #[test]
    fn an_unbound_device_takes_the_nearest_product_from_an_old_pack() {
        let dir = std::env::temp_dir().join(format!("kasadesk-old-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut old: Value = serde_json::from_str(include_str!("../../scripts/official-models.json")).unwrap();
        old["defaults"] = json!({"mini-m4": "mini-m4", "mini-display": "studio-display"});
        std::fs::write(dir.join("catalog.json"), old.to_string()).unwrap();
        let catalog = Catalog::open(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let machine = |label: &str, kind| Machine {
            display_name: None, label: label.into(), kind, model_id: None,
            kasanet: Value::Null, fresh: false, account: None, rgb_owner: None,
        };
        let laptop = machine("맥북", DeviceKind::Laptop);
        assert_eq!(catalog.kind(&laptop), DeviceKind::Pro);
        assert_eq!(catalog.resolve(&laptop, Model::Pro), catalog.indices.get("m4").copied());
        let desktop = machine("work pc", DeviceKind::Desktop);
        assert_eq!(catalog.kind(&desktop), DeviceKind::Desktop);
        assert_eq!(catalog.resolve(&desktop, Model::Monitor), catalog.indices.get("aw3821dw").copied());
        assert_eq!(catalog.resolve(&desktop, Model::Tower), None);
    }
}
