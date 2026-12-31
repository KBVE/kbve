//! The cloud shaders linked as bevy links them and validated by naga, so a
//! broken one fails `cargo test` rather than the first frame that draws it.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use wesl::syntax::{ModulePath, PathOrigin};

const BEVY: &str = "0.20.1";

const OURS: [(&str, &str); 5] = [
    ("cloud_map", include_str!("cloud_map.wesl")),
    ("cloud_march", include_str!("cloud_march.wesl")),
    ("cloud_trace", include_str!("cloud_trace.wesl")),
    ("cloud_resolve", include_str!("cloud_resolve.wesl")),
    ("clouds", include_str!("clouds.wesl")),
];

/// Bevy's engine shaders are read from the crates' own sources, where
/// `embedded://bevy_pbr/render/forward_io.wesl` is `bevy_pbr/src/render/forward_io.wesl`.
struct Resolver {
    registry: Vec<PathBuf>,
}

impl Resolver {
    fn new() -> Self {
        let home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cargo")))
            .or_else(|| std::env::var_os("USERPROFILE").map(|h| Path::new(&h).join(".cargo")))
            .expect("CARGO_HOME, HOME or USERPROFILE");
        let registry = std::fs::read_dir(home.join("registry/src"))
            .expect("cargo registry sources")
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        Self { registry }
    }

    fn crate_file(&self, krate: &str, components: &[String]) -> Option<PathBuf> {
        let relative = format!("{krate}-{BEVY}/src/{}.wesl", components.join("/"));
        self.registry
            .iter()
            .map(|root| root.join(&relative))
            .find(|path| path.is_file())
    }
}

impl wesl::Resolver for Resolver {
    fn resolve_source<'a>(
        &'a self,
        path: &ModulePath,
    ) -> Result<Cow<'a, str>, wesl::error::ResolveError> {
        let path = &wesl::Resolver::canonical_path(self, path);
        let missing =
            || wesl::error::ResolveError::ModuleNotFound(path.clone(), "not found".into());
        match &path.origin {
            PathOrigin::Package(pkg) if pkg == "constants" && path.components.is_empty() => {
                Ok(Cow::Borrowed("const MATERIAL_BIND_GROUP = 3;\n"))
            }
            PathOrigin::Absolute
                if path.components.first().map(String::as_str) == Some("rentearth") =>
            {
                let name = path.components.get(1).ok_or_else(missing)?;
                OURS.iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, source)| Cow::Borrowed(*source))
                    .ok_or_else(missing)
            }
            PathOrigin::Package(krate) => {
                let file = self
                    .crate_file(krate, &path.components)
                    .ok_or_else(missing)?;
                std::fs::read_to_string(file)
                    .map(Cow::Owned)
                    .map_err(|_| missing())
            }
            _ => Err(missing()),
        }
    }

    /// As bevy's: a dependency's `bevy_pbr/bevy_render` is `bevy_render`.
    fn canonical_path(&self, path: &ModulePath) -> ModulePath {
        match &path.origin {
            PathOrigin::Package(pkg) if pkg.contains('/') => ModulePath {
                origin: PathOrigin::Package(pkg.rsplit('/').next().unwrap_or(pkg).to_string()),
                components: path.components.clone(),
            },
            _ => path.clone(),
        }
    }
}

fn link(name: &str, strip: bool) -> String {
    let main = ModulePath {
        origin: PathOrigin::Absolute,
        components: vec!["rentearth".into(), name.into()],
    };
    let mut options = wesl::CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        strip,
        ..Default::default()
    };
    // The game camera's: depth and normal prepasses (`occlusion`), no MSAA.
    for flag in [
        "DEPTH_PREPASS",
        "NORMAL_PREPASS",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
    ] {
        options.features.flags.insert(flag.into(), true.into());
    }
    match wesl::compile(&main, &options, &Resolver::new()) {
        Ok(linked) => linked.to_string(),
        Err(error) => panic!("{name}.wesl: {}", error.diagnostic().render_plain()),
    }
}

fn validate(name: &str, wgsl: &str) {
    let module = naga::front::wgsl::parse_str(wgsl)
        .unwrap_or_else(|e| panic!("{name}.wesl: {}", e.emit_to_string(wgsl)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{name}.wesl: {}", e.emit_to_string(wgsl)));
}

#[test]
fn every_cloud_shader_links_and_validates() {
    for name in ["cloud_trace", "cloud_resolve", "clouds"] {
        validate(name, &link(name, true));
    }
}

#[test]
fn the_whole_march_validates_unstripped() {
    validate("cloud_march", &link("cloud_march", false));
}
