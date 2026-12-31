//! The road map as a node. Decoding and meshing happen on its own thread.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use geoatlas_core::{
    geo::Geo,
    land::{Kind, LAND, Land, Shape},
    map::{Cell, Label, Ribbon, RoadMap, View},
    pack::{Class, Pack},
};
use godot::{
    classes::{ArrayMesh, INode2D, MeshInstance2D, Node2D, Shader, ShaderMaterial, mesh},
    prelude::*,
};

const SHADER: &str = "shader_type canvas_item;
render_mode unshaded;
uniform vec4 colour : source_color;
uniform float half_width;
uniform float pixel;
varying vec2 at;
varying flat float half_length;
void vertex() {
	float whole = length(UV);
	vec2 along = UV / whole;
	int corner = VERTEX_ID % 4;
	vec2 out_by = vec2(corner < 2 ? -1.0 : 1.0, corner % 2 == 0 ? 1.0 : -1.0) * (half_width + pixel);
	half_length = whole * 0.5;
	at = out_by + vec2(corner < 2 ? -half_length : half_length, 0.0);
	VERTEX += along * out_by.x + vec2(-along.y, along.x) * out_by.y;
}
void fragment() {
	float off = length(vec2(max(abs(at.x) - half_length, 0.0), at.y)) - half_width;
	float soft = length(vec2(dFdx(at.y), dFdy(at.y)));
	COLOR = vec4(colour.rgb, colour.a * clamp(0.5 - off / soft, 0.0, 1.0));
}";
const FLAT: &str = "shader_type canvas_item;
render_mode unshaded;
uniform vec4 colour : source_color;
void fragment() { COLOR = colour; }";

/// By class: pixels per metre it first shows at, half width in metres, least half width in pixels.
const LOOK: [(f32, f32, f32); 6] = [
    (0.0, 8.0, 1.5),
    (0.0, 7.0, 1.0),
    (0.012, 6.0, 0.75),
    (0.03, 5.0, 0.55),
    (0.12, 4.0, 0.5),
    (0.3, 2.0, 0.5),
];
/// Pixels per metre each kind of land first shows at.
const LAND_FROM: [f32; 6] = [0.0, 0.0, 0.03, 0.05, 0.05, 0.25];
/// Below this a road's casing, and below `EDGES_FROM` the edge of land, is too
/// fine to see and costs as much as the rest.
const CASINGS_FROM: f32 = 0.03;
const EDGES_FROM: f32 = 0.05;
/// Half the line around land; it also smooths the edge.
const EDGE_PX: f32 = 0.5;
const CASING_PX: f32 = 1.2;
/// What a frame may spend on taking finished cells.
const UPLOAD: Duration = Duration::from_millis(4);
/// Cells kept beyond the ones on screen, so panning back is free.
const SPARE_CELLS: usize = 240;

enum Told {
    Map(Option<Arc<RoadMap>>, Option<Arc<Land>>),
    Names,
    Road(Cell, Ribbon),
    Land(Cell, Shape),
}

struct Drawn {
    nodes: [Gd<MeshInstance2D>; 2],
    seen: u64,
}

#[derive(GodotClass)]
#[class(base = Node2D)]
struct RoadLayer {
    base: Base<Node2D>,
    map: Option<Arc<RoadMap>>,
    land: Option<Arc<Land>>,
    failed: bool,
    /// Each list replaces the one before it.
    asks: Option<Sender<Vec<Cell>>>,
    told: Option<Receiver<Told>>,
    waiting: HashSet<Cell>,
    drawn: HashMap<Cell, Drawn>,
    /// Casing and fill, by class.
    materials: Vec<[Gd<ShaderMaterial>; 2]>,
    /// Fill and edge, by kind.
    grounds: Vec<[Gd<ShaderMaterial>; 2]>,
    view: Option<View>,
    named: Vec<Label>,
    tick: u64,
}

#[godot_api]
impl INode2D for RoadLayer {
    fn init(base: Base<Node2D>) -> Self {
        Self {
            base,
            map: None,
            land: None,
            failed: false,
            asks: None,
            told: None,
            waiting: HashSet::new(),
            drawn: HashMap::new(),
            materials: Vec::new(),
            grounds: Vec::new(),
            view: None,
            named: Vec::new(),
            tick: 0,
        }
    }

    fn ready(&mut self) {
        let [line, flat] = [SHADER, FLAT].map(|code| {
            let mut shader = Shader::new_gd();
            shader.set_code(code);
            shader
        });
        let of = |shader: &Gd<Shader>| {
            let mut m = ShaderMaterial::new_gd();
            m.set_shader(shader);
            m
        };
        self.materials = Class::ALL.map(|_| [of(&line), of(&line)]).to_vec();
        self.grounds = Kind::ALL.map(|_| [of(&flat), of(&line)]).to_vec();
    }

    fn process(&mut self, _: f64) {
        let start = Instant::now();
        while start.elapsed() < UPLOAD
            && let Some(told) = self.told.as_ref().and_then(|r| r.try_recv().ok())
        {
            match told {
                Told::Map(map, land) => {
                    self.failed = map.is_none();
                    if land.is_none() {
                        godot_warn!(
                            "no land under the roads: see The map in apps/geoatlas/README.md"
                        );
                    }
                    self.map = map;
                    self.land = land;
                    self.signals().loaded().emit();
                }
                Told::Names => self.signals().loaded().emit(),
                Told::Road(cell, ribbon) => {
                    if self.waiting.remove(&cell) {
                        self.draw_road(cell, &ribbon);
                    }
                }
                Told::Land(cell, shape) => {
                    if self.waiting.remove(&cell) {
                        self.draw_land(cell, &shape);
                    }
                }
            }
        }
    }
}

#[godot_api]
impl RoadLayer {
    #[signal]
    fn loaded();

    #[func]
    fn load_packs(&mut self, roads: PackedByteArray, land: PackedByteArray) {
        let (bytes, land) = (roads.to_vec(), land.to_vec());
        let (asks, asked) = channel::<Vec<Cell>>();
        let (tell, told) = channel();
        self.asks = Some(asks);
        self.told = Some(told);
        thread::spawn(move || {
            let map = Pack::decode(&bytes).map(|p| Arc::new(RoadMap::new(p)));
            drop(bytes);
            let land = Land::decode(land).map(Arc::new);
            if tell.send(Told::Map(map.clone(), land.clone())).is_err() {
                return;
            }
            let Some(map) = map else { return };
            let (names, tell_names) = (map.clone(), tell.clone());
            thread::spawn(move || {
                names.find_names();
                let _ = tell_names.send(Told::Names);
            });
            let mut todo = Vec::new().into_iter();
            loop {
                if let Some(newer) = asked.try_iter().last() {
                    todo = newer.into_iter();
                }
                let Some(cell) = todo.next() else {
                    let Ok(next) = asked.recv() else { return };
                    todo = next.into_iter();
                    continue;
                };
                let told = if cell.class < LAND {
                    Told::Road(cell, map.ribbon(cell))
                } else if let Some(shape) = land.as_ref().and_then(|l| l.shape(cell)) {
                    Told::Land(cell, shape)
                } else {
                    continue;
                };
                if tell.send(told).is_err() {
                    return;
                }
            }
        });
    }

    #[func]
    fn has_failed(&self) -> bool {
        self.failed
    }

    /// Buildings, water and parks; the roads do without.
    #[func]
    fn has_land(&self) -> bool {
        self.land.is_some()
    }

    /// Still building something the view needs.
    #[func]
    fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || (self.map.is_none() && !self.failed)
    }

    #[func]
    fn paint(&mut self, class: i64, casing: Color, fill: Color) {
        if let Some(m) = self.materials.get_mut(class as usize) {
            m[0].set_shader_parameter("colour", &casing.to_variant());
            m[1].set_shader_parameter("colour", &fill.to_variant());
        }
    }

    #[func]
    fn paint_land(&mut self, kind: i64, fill: Color, edge: Color) {
        if let Some(m) = self.grounds.get_mut(kind as usize) {
            m[0].set_shader_parameter("colour", &fill.to_variant());
            m[1].set_shader_parameter("colour", &edge.to_variant());
        }
    }

    /// `centre` in map metres, `size` in pixels.
    #[func]
    fn look(&mut self, centre: Vector2, px_per_m: f32, size: Vector2) {
        let half = size / (2.0 * px_per_m);
        let (a, b) = (centre - half, centre + half);
        let view = View {
            min: [a.x, a.y],
            max: [b.x, b.y],
            px_per_m,
        };
        let zoomed = self.view.is_none_or(|v| v.px_per_m != px_per_m);
        self.view = Some(view);
        self.base_mut().set_scale(Vector2::splat(px_per_m));
        self.base_mut().set_position(size / 2.0 - centre * px_per_m);
        if zoomed {
            for (m, (_, half_m, least_px)) in self.materials.iter_mut().zip(LOOK) {
                let fill = (half_m * px_per_m).max(least_px);
                for (m, px) in m.iter_mut().zip([fill + CASING_PX, fill]) {
                    m.set_shader_parameter("half_width", &(px / px_per_m).to_variant());
                    m.set_shader_parameter("pixel", &(1.0 / px_per_m).to_variant());
                }
            }
            for [_, edge] in &mut self.grounds {
                edge.set_shader_parameter("half_width", &(EDGE_PX / px_per_m).to_variant());
                edge.set_shader_parameter("pixel", &(1.0 / px_per_m).to_variant());
            }
            for (cell, d) in &mut self.drawn {
                for (n, visible) in d.nodes.iter_mut().zip(shown(*cell, px_per_m)) {
                    n.set_visible(visible);
                }
            }
        }
        let Some(map) = self.map.clone() else { return };
        self.tick += 1;
        let mut cells: Vec<Cell> = Vec::new();
        for (class, (from, ..)) in Class::ALL.into_iter().zip(LOOK) {
            if px_per_m >= from {
                cells.extend(map.cells_in(class, &view));
            }
        }
        for (kind, from) in Kind::ALL.into_iter().zip(LAND_FROM) {
            if px_per_m >= from
                && let Some(land) = &self.land
            {
                cells.extend(land.cells_in(kind, &view));
            }
        }
        let mut missing = Vec::new();
        for cell in &cells {
            if let Some(d) = self.drawn.get_mut(cell) {
                d.seen = self.tick;
            } else {
                missing.push(*cell);
            }
        }
        let wanted: HashSet<Cell> = missing.iter().copied().collect();
        if wanted != self.waiting {
            self.waiting = wanted;
            if let Some(asks) = &self.asks {
                let _ = asks.send(missing);
            }
        }
        self.forget(cells.len() + SPARE_CELLS);
    }

    fn forget(&mut self, keep: usize) {
        if self.drawn.len() <= keep {
            return;
        }
        let mut old: Vec<(u64, Cell)> = self.drawn.iter().map(|(c, d)| (d.seen, *c)).collect();
        old.sort_unstable_by_key(|(seen, _)| *seen);
        for (_, cell) in old.into_iter().take(self.drawn.len() - keep) {
            for mut n in self.drawn.remove(&cell).into_iter().flat_map(|d| d.nodes) {
                n.queue_free();
            }
        }
    }

    fn draw_road(&mut self, cell: Cell, ribbon: &Ribbon) {
        let mesh = mesh_of(&ribbon.points, Some(&ribbon.along), &ribbon.indices);
        let class = usize::from(cell.class);
        // Every casing under every fill, freeways over streets.
        let parts = [0, 1].map(|layer| {
            let z = (layer * Class::ALL.len() + Class::ALL.len() - 1 - class) as i32;
            (mesh.clone(), self.materials[class][layer].clone(), z)
        });
        self.show_cell(cell, parts);
    }

    fn draw_land(&mut self, cell: Cell, shape: &Shape) {
        let edge = &shape.edge;
        let meshes = [
            mesh_of(&shape.points, None, &shape.triangles),
            mesh_of(&edge.points, Some(&edge.along), &edge.indices),
        ];
        let kind = usize::from(cell.class - LAND);
        let z = LAND_Z[kind];
        let [fill, edge] = self.grounds[kind].clone();
        let [a, b] = meshes;
        self.show_cell(cell, [(a, fill, z), (b, edge, z)]);
    }

    fn show_cell(&mut self, cell: Cell, parts: [(Gd<ArrayMesh>, Gd<ShaderMaterial>, i32); 2]) {
        let visible = self.view.map_or([true; 2], |v| shown(cell, v.px_per_m));
        let mut visible = visible.into_iter();
        let nodes = parts.map(|(mesh, material, z)| {
            let mut n = MeshInstance2D::new_alloc();
            n.set_mesh(&mesh);
            n.set_material(&material);
            n.set_visible(visible.next().unwrap_or(true));
            n.set_z_index(z);
            self.base_mut().add_child(&n);
            n
        });
        self.drawn.insert(
            cell,
            Drawn {
                nodes,
                seen: self.tick,
            },
        );
    }

    /// Dictionaries of text, at (map metres), angle and class, for the view and
    /// `margin` of its size around it. A name given last time stays while it fits.
    #[func]
    fn labels(&mut self, most: i64, margin: f32) -> Array<VarDictionary> {
        let (Some(map), Some(view)) = (&self.map, self.view) else {
            return Array::new();
        };
        let classes: Vec<Class> = Class::ALL
            .into_iter()
            .zip(LOOK)
            .filter(|(_, (from, ..))| view.px_per_m >= from * 2.0)
            .map(|(c, _)| c)
            .collect();
        self.named = map.labels(&view, margin, &classes, most as usize, &self.named);
        self.named
            .iter()
            .map(|l| {
                vdict! {
                    "text" => l.text.as_str(),
                    "at" => Vector2::new(l.at[0], l.at[1]),
                    "angle" => l.angle,
                    "class" => l.class as i64,
                }
            })
            .collect()
    }

    /// Map metres of a place on the globe.
    #[func]
    fn flat(&self, lat: f64, lon: f64) -> Vector2 {
        self.map.as_ref().map_or(Vector2::ZERO, |m| {
            let [x, y] = m.pack().plane().flat(Geo { lat, lon });
            Vector2::new(x, y)
        })
    }

    /// `[lat, lon]` of "A St & B St", the one nearest the given place; empty when unknown.
    #[func]
    fn crossing(&self, text: GString, lat: f64, lon: f64) -> PackedFloat64Array {
        self.map
            .as_ref()
            .and_then(|m| m.crossing(&text.to_string(), Geo { lat, lon }))
            .map_or_else(PackedFloat64Array::new, |g| {
                PackedFloat64Array::from([g.lat, g.lon])
            })
    }
}

/// Green lies on grounds, water on green, and buildings on all.
const LAND_Z: [i32; 6] = [-2, -3, -4, -2, -3, -1];

/// Which of a cell's two nodes are worth drawing.
fn shown(cell: Cell, px_per_m: f32) -> [bool; 2] {
    let at = usize::from(cell.class);
    if cell.class < LAND {
        let on = px_per_m >= LOOK[at].0;
        [on && px_per_m >= CASINGS_FROM, on]
    } else {
        let on = px_per_m >= LAND_FROM[at - usize::from(LAND)];
        [on, on && px_per_m >= EDGES_FROM]
    }
}

fn mesh_of(points: &[[f32; 2]], along: Option<&[[f32; 2]]>, indices: &[i32]) -> Gd<ArrayMesh> {
    let mut out = ArrayMesh::new_gd();
    if indices.is_empty() {
        return out;
    }
    let packed = |from: &[[f32; 2]]| -> PackedVector2Array {
        from.iter().map(|p| Vector2::new(p[0], p[1])).collect()
    };
    let mut arrays = VarArray::new();
    arrays.resize(mesh::ArrayType::MAX.ord() as usize, &Variant::nil());
    let mut set = |at: mesh::ArrayType, v: Variant| arrays.set(at.ord() as usize, &v);
    set(mesh::ArrayType::VERTEX, packed(points).to_variant());
    if let Some(along) = along {
        set(mesh::ArrayType::TEX_UV, packed(along).to_variant());
    }
    set(
        mesh::ArrayType::INDEX,
        PackedInt32Array::from(indices).to_variant(),
    );
    out.add_surface_from_arrays(mesh::PrimitiveType::TRIANGLES, &arrays);
    out
}
