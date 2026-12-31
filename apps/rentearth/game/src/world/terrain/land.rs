//! A planet's land and sea floor as one function of a place on its sphere, so
//! the ground underfoot, the map and the ball seen from space can share it.

use bevy::math::DVec3;

/// What a planet's land is made of: nothing of it is stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Land {
    pub seed: u32,
    /// Metres across the broadest of its land and sea.
    pub span: f64,
    /// Octaves from the broadest down: the last is the finest a coast bends.
    pub octaves: u32,
    /// Where on the continental field, nought to one, the coast lies.
    pub coast: f64,
    /// Metres down to the open sea's floor, up to the land's hills, and up
    /// to its mountains' ridges.
    pub depth: f32,
    pub hills: f32,
    pub ridges: f32,
    /// Metres up to which the rough country between the plains rises.
    pub uplands: f32,
    /// How many times higher than the home island's its tree line, snow line
    /// and bare rock lie.
    pub bands: f32,
    /// Metres across a continent or an ocean basin.
    pub continents: f64,
    /// Where on the continents' field, about its middle, a continent's shore
    /// lies; how far either side of it the land is all coasts and islands;
    /// and how far past those the coast is moved, so continents are solid
    /// land and the open ocean empty.
    pub shore: f64,
    pub margin: f64,
    pub shelf: f64,
    /// The way out to home, and metres about it within which the continents
    /// leave the land as it is.
    pub home: DVec3,
    pub kept: f64,
    /// Mean °C at the sea's level on the equator and at the poles.
    pub equator: f32,
    pub poles: f32,
    /// How much rain falls and how much grows, nought to one: a planet with
    /// neither is bare rock and dust.
    pub rain: f32,
    pub life: f32,
    /// Whether the home island is pressed into it, and whether its low
    /// ground is under a sea.
    pub island: bool,
    pub sea: bool,
}

impl Land {
    /// The level its water stands at: under everything, on a dry one.
    pub fn waterline(&self) -> f32 {
        match self.sea {
            true => super::SEA,
            false => f32::NEG_INFINITY,
        }
    }
}

/// What a place's weather makes of its ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    /// Metres in home's bands by which its snow and tree lines lie lower than
    /// home's: over nought where it is colder, under where warmer.
    pub chill: f32,
    /// Nought to one: steppe from about a half, desert past four fifths.
    pub dry: f32,
    /// How much of its ground the weather lets woods cover, nought to one.
    pub woods: f32,
    pub life: f32,
    /// Nought to one, nought within the land's `kept` of home: home's ground
    /// is as it was made.
    pub away: f32,
}

/// The first planet: a mountainous coast a few kilometres west of the home
/// island, and the open sea east under Cirrus, on a margin between an ocean
/// and a continent.
pub const STARTER: Land = Land {
    seed: 121,
    span: 40_000.0,
    octaves: 9,
    coast: 0.55,
    depth: 60.0,
    hills: 22.0,
    ridges: 1_800.0,
    uplands: 150.0,
    bands: 18.0,
    continents: 3_000_000.0,
    shore: 0.058,
    margin: 0.06,
    shelf: 0.25,
    // `hexglobe::towards` at 35° north, 36° east.
    home: DVec3::new(0.481_487, 0.573_576, 0.662_708),
    kept: 40_000.0,
    equator: 28.0,
    poles: -30.0,
    rain: 1.0,
    life: 1.0,
    island: true,
    sea: true,
};

/// Ochre, the dry world: dust plains, worn uplands and tall old ranges, no
/// sea in its basins and nothing growing.
pub const OCHRE: Land = Land {
    seed: 457,
    coast: 0.25,
    hills: 40.0,
    ridges: 2_600.0,
    uplands: 320.0,
    continents: 2_000_000.0,
    home: DVec3::Y,
    kept: 1.0,
    equator: 5.0,
    poles: -70.0,
    rain: 0.0,
    life: 0.0,
    island: false,
    sea: false,
    ..STARTER
};

/// Mean °C at the tree line and over which snow lies all year, and where
/// home's bands put them: [`super::cover`]'s lines.
const TREES: (f32, f32) = (-7.0, 28.0);
const ICE: (f32, f32) = (-16.0, 43.0);
/// Home's bands a degree warmer than the tree line moves it.
const WARMER: f32 = 1.15;
/// Metres along the wind a range keeps the rain from.
const SHADOWED: [f64; 2] = [15_000.0, 40_000.0];
/// Metres upwind the sea's moisture is drawn from, and its share of each.
const UPWIND: [(f64, f32); 3] = [(400_000.0, 0.45), (1_000_000.0, 0.35), (2_000_000.0, 0.2)];

/// How far up home's bands the sea's level reads at a mean of `t` °C.
fn banded(t: f32) -> f32 {
    match t > TREES.0 {
        true => TREES.1 - (t - TREES.0) * WARMER,
        false => TREES.1 + (TREES.0 - t) * (ICE.1 - TREES.1) / (TREES.0 - ICE.0),
    }
}

impl Land {
    /// Metres over the sea at `at`, a place on the planet's sphere in metres
    /// from its middle.
    pub fn height(&self, at: DVec3) -> f32 {
        let laid = self.laid(at);
        match self.sea {
            true => laid,
            false => self.worn(at, laid + RAISED),
        }
    }

    fn laid(&self, at: DVec3) -> f32 {
        let above =
            fbm(at / self.span, self.octaves, self.seed) - self.coast + self.continental(at);
        if above <= 0.0 {
            // Gentle off the coast, the open sea's depth a few kilometres out.
            return -self.depth * (1.0 - (above * 400.0 / self.depth as f64).exp()) as f32;
        }
        let inland = smoothstep(0.0, 0.05, above as f32);
        // Along some coasts the land stands up out of the sea as cliffs.
        let cliffs = smoothstep(0.6, 0.72, fbm(at / 10_000.0, 2, self.seed ^ 0xc11f) as f32);
        let shelving = 9.0 * (1.0 - (-above * 600.0 / 9.0).exp()) as f32;
        let sheer = 28.0 * (1.0 - (-above * 40_000.0 / 28.0).exp()) as f32;
        let lowland = shelving + (sheer - shelving) * cliffs;
        let warp = DVec3::new(
            fbm(at / 3_500.0, 3, self.seed ^ 0x3a01),
            fbm(at / 3_500.0, 3, self.seed ^ 0x3a02),
            fbm(at / 3_500.0, 3, self.seed ^ 0x3a03),
        ) - DVec3::splat(0.5);
        // Value noise's fBm keeps near its middle: stretched, its hills stand.
        let hills = ((fbm(at / 1_500.0, 4, self.seed ^ 0x5ee1) as f32 - 0.5) * 3.5).clamp(0.0, 1.0);
        let rolling = (fbm(at / 400.0, 3, self.seed ^ 0x0a11) as f32 - 0.5) * 5.0;
        let swell = ((fbm(at / 4_000.0, 3, self.seed ^ 0x5e11) as f32 - 0.5) * 24.0).max(-4.0);
        // Plains in some country, rough uplands in other, some of them
        // stepped into mesas.
        let rough = smoothstep(
            0.4,
            0.68,
            fbm(at / 9_000.0 + warp * 0.5, 3, self.seed ^ 0xa1) as f32,
        );
        let upland = match rough > 0.0 {
            true => {
                let crest = ridged(at / 2_200.0 + warp * 0.9, 5, self.seed ^ 0x0b) as f32;
                let rise = self.uplands * crest.powf(1.3) * rough;
                let mesas =
                    smoothstep(0.58, 0.66, fbm(at / 12_000.0, 2, self.seed ^ 0x3e5a) as f32);
                rise + (terraced(rise, 24.0) - rise) * mesas
            }
            false => 0.0,
        };
        // Valleys wind where a broad field crosses its middle, through the
        // hills and the mountains alike.
        let course = (fbm(at / 7_000.0 + warp * 0.8, 4, self.seed ^ 0x7e) as f32 - 0.5).abs();
        let valley = 1.0 - smoothstep(0.004, 0.03, course);
        let relief = self.hills * hills * (1.0 - 0.5 * rough) + rolling + swell + upland;
        let plains = lowland + inland * relief * (1.0 - 0.8 * valley);
        // Mountains stand in belts across the land, not over all of it, and
        // rise from foothills at a belt's edge.
        let belt = smoothstep(0.55, 0.68, fbm(at / 16_000.0, 3, self.seed ^ 0xbe17) as f32)
            * smoothstep(0.03, 0.10, above as f32);
        if belt <= 0.0 {
            return plains;
        }
        let range = eroded(
            at / 5_000.0 + warp * 1.2,
            at.normalize(),
            7,
            self.seed ^ 0x7a11,
        ) as f32;
        plains + self.ridges * belt * belt * range.powf(1.5) * (1.0 - 0.6 * valley)
    }
}

/// How its growth lies in patches at a place, seen from afar: how thick its
/// woods stand, whether its hollows hold water, and a little either side of
/// nought for the lines between its biomes to wander by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patches {
    pub woods: f32,
    pub wet: f32,
    pub wobble: f32,
}

impl Patches {
    /// The way `by` from these to `other`.
    pub fn lerp(self, other: Self, by: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * by;
        Self {
            woods: mix(self.woods, other.woods),
            wet: mix(self.wet, other.wet),
            wobble: mix(self.wobble, other.wobble),
        }
    }
}

impl Climate {
    /// The way `by` from this one to `other`.
    pub fn lerp(self, other: Self, by: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * by;
        Self {
            chill: mix(self.chill, other.chill),
            dry: mix(self.dry, other.dry),
            woods: mix(self.woods, other.woods),
            life: mix(self.life, other.life),
            away: mix(self.away, other.away),
        }
    }
}

impl Land {
    /// How growth lies in patches at `at`, about [`super::WOODED`] and
    /// [`super::WET`] over broad ground.
    pub fn patches(&self, at: DVec3) -> Patches {
        let woods = fbm(at / 2_600.0, 4, self.seed ^ 0x30d5) as f32;
        let wet = fbm(at / 2_000.0, 3, self.seed ^ 0x3e7) as f32;
        let wobble = fbm(at / 700.0, 2, self.seed ^ 0x3b1) as f32;
        Patches {
            woods: 0.08 + 0.62 * smoothstep(0.42, 0.64, woods),
            wet: smoothstep(0.4, 0.6, wet),
            wobble: wobble - 0.5,
        }
    }

    /// How far inside a continent `at` lies, in its margins: under nought
    /// over an ocean.
    fn inland(&self, at: DVec3) -> f64 {
        let warp = DVec3::new(
            fbm(at / (self.continents / 2.0), 3, self.seed ^ 0xc051),
            fbm(at / (self.continents / 2.0), 3, self.seed ^ 0xc052),
            fbm(at / (self.continents / 2.0), 3, self.seed ^ 0xc053),
        ) - DVec3::splat(0.5);
        let field = fbm(at / self.continents + warp * 1.2, 5, self.seed ^ 0xc047) - 0.5;
        (field - self.shore) / self.margin
    }

    /// How far the continents move the coast at `at`: up inside one, down
    /// over an ocean, nought along their margins and about home.
    pub fn continental(&self, at: DVec3) -> f64 {
        self.shelf * self.inland(at).clamp(-1.0, 1.0) * self.away(at) as f64
    }

    /// Nought within `kept` of home, one five times that out.
    fn away(&self, at: DVec3) -> f32 {
        let off = self.home.dot(at.normalize()).clamp(-1.0, 1.0).acos() * at.length();
        smoothstep(self.kept as f32, 5.0 * self.kept as f32, off as f32)
    }

    /// Mean °C at the sea's level along `way`: by its latitude, and a few
    /// degrees either way as the broad weather has it.
    fn warmth(&self, way: DVec3) -> f32 {
        let lat = (way.y.abs().asin() / std::f64::consts::FRAC_PI_2) as f32;
        let swing = fbm(way * 6.0, 3, self.seed ^ 0x7e3) as f32 - 0.5;
        self.equator - (self.equator - self.poles) * lat.powf(1.8) + 12.0 * swing
    }

    /// Nought deep inside a continent, one over the open ocean; broad, as the
    /// weather sees it.
    fn seaward(&self, at: DVec3) -> f32 {
        smoothstep(0.6, -0.8, self.inland(at) as f32)
    }

    /// The weather at `at`, after the Hadley, Ferrel and polar cells: wet
    /// under the equator's rising air and along the westerlies' fronts, dry
    /// where the air sinks about 25°, and in each as wet as the sea upwind,
    /// the coast's nearness and the ranges across the wind let it be.
    pub fn climate(&self, at: DVec3) -> Climate {
        let way = at.normalize();
        let radius = at.length();
        let warm = self.warmth(way);
        let lat = way.y.abs().asin().to_degrees() as f32;
        let tropics = (-(lat / 14.0).powi(2)).exp();
        let fronts = (-((lat - 48.0) / 16.0).powi(2)).exp();
        let falls = 0.12 + 0.95 * tropics + 0.6 * fronts;
        // Trade winds from the north-east under 30°, westerlies from the
        // south-west to 60°, easterlies again past them; mirrored south.
        let east = DVec3::Y.cross(way).normalize_or_zero();
        let poleward = way.cross(east) * way.y.signum();
        let from = match lat {
            l if (30.0..60.0).contains(&l) => -east - poleward * 0.4,
            _ => east + poleward * 0.5,
        }
        .normalize_or_zero();
        let upwind: f32 = UPWIND
            .iter()
            .map(|(d, share)| share * self.seaward((at + from * *d).normalize() * radius))
            .sum();
        let coast = smoothstep(3.0, 0.0, self.inland(at) as f32);
        let sea = 0.65 * upwind + 0.35 * coast;
        let shadow = SHADOWED
            .iter()
            .map(|d| {
                let upwind = at + from * *d;
                smoothstep(
                    0.55,
                    0.68,
                    fbm(upwind / 16_000.0, 3, self.seed ^ 0xbe17) as f32,
                )
            })
            .fold(0.0, f32::max);
        let patchy = (fbm(at / 1_500_000.0, 3, self.seed ^ 0xd1) as f32 - 0.5) * 2.0
            + (fbm(at / 300_000.0, 3, self.seed ^ 0xd2) as f32 - 0.5);
        // Cold air takes up less of what falls: the same rain is a forest
        // there and a steppe in the heat.
        let kept = 1.6 - 0.6 * smoothstep(-5.0, 27.0, warm);
        let humid = falls
            * (0.65 + 0.8 * sea + 0.3 * tropics)
            * kept
            * (1.0 - 0.45 * shadow)
            * (1.0 + 1.2 * patchy)
            * self.rain;
        Climate {
            chill: banded(warm) - banded(self.warmth(self.home)),
            dry: 1.0 - humid.clamp(0.0, 1.0),
            woods: 0.92 * smoothstep(0.42, 0.9, humid) * self.life,
            life: self.life,
            away: self.away(at),
        }
    }
}

/// A dry world's whole ground is raised over what would be its sea's level,
/// under which the ground is drawn as wet.
const RAISED: f32 = 200.0;
/// And nothing cut into it goes down past this.
const LOWEST: f32 = 6.0;

/// Round features strewn over a planet's ground: metres between them, how many
/// of the places have one, and the least and most metres across from the
/// middle, none past a quarter of what is between them.
struct Strewn {
    apart: f64,
    share: f64,
    across: [f64; 2],
    salt: u32,
}

const GREAT: Strewn = Strewn {
    apart: 15_000.0,
    share: 0.55,
    across: [800.0, 1_900.0],
    salt: 0x9a17,
};
const PITS: Strewn = Strewn {
    apart: 2_400.0,
    share: 0.4,
    across: [80.0, 380.0],
    salt: 0x9a18,
};
const POCKS: Strewn = Strewn {
    apart: 360.0,
    share: 0.35,
    across: [9.0, 42.0],
    salt: 0x9a19,
};
const BUTTES: Strewn = Strewn {
    apart: 420.0,
    share: 0.5,
    across: [24.0, 80.0],
    salt: 0x9a1a,
};
const SPIRES: Strewn = Strewn {
    apart: 190.0,
    share: 0.45,
    across: [9.0, 27.0],
    salt: 0x9a1b,
};

/// The great crater five kilometres from where a ship from home comes down on
/// Ochre, as a way out from its middle, and metres across from its own.
const LANDFALL: DVec3 = DVec3::new(-0.822_18, -0.222_73, 0.523_21);
const LANDFALL_ACROSS: f64 = 1_500.0;
/// Of the great craters, how many are rich in ore with a wreck in them.
const RICH: f64 = 0.4;

/// A round feature: the middle of it on the sphere, metres across from there,
/// and a chance of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub middle: DVec3,
    pub across: f64,
    pub own: f64,
}

impl Round {
    /// Metres off its middle, in its own measure.
    fn off(&self, at: DVec3) -> f32 {
        (at.distance(self.middle) / self.across) as f32
    }
}

impl Strewn {
    /// Those that may reach `at`.
    fn about(&self, at: DVec3, seed: u32, mut found: impl FnMut(Round)) {
        let radius = at.length();
        let cell = (at / self.apart).floor().as_i64vec3();
        let seed = seed ^ self.salt;
        for n in 0..27 {
            let (x, y, z) = (
                cell.x + n % 3 - 1,
                cell.y + n / 3 % 3 - 1,
                cell.z + n / 9 - 1,
            );
            let corner = DVec3::new(x as f64, y as f64, z as f64);
            let off = ((corner + 0.5) * self.apart).length() - radius;
            if off.abs() > self.apart * 1.4 || hash(x, y, z, seed) > self.share {
                continue;
            }
            let roll = |salt: u32| hash(x, y, z, seed.wrapping_add(salt));
            let stood = (corner + DVec3::new(roll(1), roll(2), roll(3))) * self.apart;
            let out = stood.length();
            if (out - radius).abs() > self.apart * 0.5 {
                continue;
            }
            let [least, most] = self.across;
            let size = roll(4);
            found(Round {
                middle: stood * (radius / out),
                across: least + (most - least) * size * size,
                own: roll(5),
            });
        }
    }
}

/// A crater's ground against the ground about it, `t` of its breadth from its
/// middle: a flat floor, a bowl up to its rim, and what it threw out past it.
fn cratered(t: f32, deep: f32, rim: f32) -> f32 {
    match t {
        t if t >= 2.0 => 0.0,
        t if t >= 1.0 => rim * (2.0 - t).powi(3),
        t => {
            let up = ((t - 0.35) / 0.65).max(0.0);
            let up = up * up;
            (deep + rim) * up - deep
        }
    }
}

impl Land {
    /// The great craters that may reach `at`.
    fn great(&self, at: DVec3, mut found: impl FnMut(Round)) {
        if self.sea {
            return;
        }
        GREAT.about(at, self.seed, &mut found);
        if *self == OCHRE {
            found(Round {
                middle: LANDFALL.normalize() * at.length(),
                across: LANDFALL_ACROSS,
                own: 0.0,
            });
        }
    }

    /// The great crater rich in ore whose floor `at` lies on, if it does.
    pub fn rich(&self, at: DVec3) -> Option<Round> {
        self.rich_about(at).filter(|crater| crater.off(at) < 0.85)
    }

    /// The nearest rich crater of those about `at`.
    pub fn rich_about(&self, at: DVec3) -> Option<Round> {
        let mut nearest: Option<Round> = None;
        self.great(at, |crater| {
            let off = crater.middle.distance_squared(at);
            if crater.own < RICH && nearest.is_none_or(|was| off < was.middle.distance_squared(at))
            {
                nearest = Some(crater);
            }
        });
        nearest
    }

    /// How thick boulders lie there, nought to one: in fields, and thrown out
    /// about the craters.
    pub fn stony(&self, at: DVec3) -> f32 {
        if self.sea {
            return 0.0;
        }
        let field = smoothstep(0.5, 0.63, fbm(at / 620.0, 3, self.seed ^ 0x57) as f32);
        let mut thrown = 0.0_f32;
        let mut about = |crater: Round| {
            let t = crater.off(at);
            thrown = thrown.max(smoothstep(0.8, 1.0, t) * (1.0 - smoothstep(1.05, 1.8, t)));
        };
        PITS.about(at, self.seed, &mut about);
        self.great(at, about);
        field.max(thrown * 0.8)
    }

    /// A dry world's `ground` there as wind, stone and time have left it:
    /// canyons, buttes and spires, dunes, and craters over all of them.
    fn worn(&self, at: DVec3, ground: f32) -> f32 {
        let mut h = ground;
        let mut kept = 1.0_f32;
        let mut struck: Option<(f32, Round)> = None;
        self.great(at, |crater| {
            let t = crater.off(at);
            kept = kept.min(smoothstep(0.9, 1.6, t));
            if t < 2.0 && struck.is_none_or(|(was, _)| t < was) {
                struck = Some((t, crater));
            }
        });
        if let Some((t, crater)) = struck {
            let floor = self.laid(crater.middle) + RAISED;
            h += (floor - h) * 0.9 * (1.0 - smoothstep(0.75, 1.9, t));
        }

        let cut = smoothstep(0.5, 0.58, fbm(at / 26_000.0, 2, self.seed ^ 0xca01) as f32) * kept;
        if cut > 0.0 {
            let course = (fbm(at / 9_000.0, 3, self.seed ^ 0xca02) as f32 - 0.5).abs();
            let down = 1.0 - smoothstep(0.006, 0.055, course);
            if down > 0.0 {
                let deep = 190.0_f32.min((h - 3.0 * LOWEST).max(0.0) * 0.85);
                h -= terraced(down * deep, 48.0) * cut;
            }
        }
        let wild = smoothstep(0.5, 0.57, fbm(at / 7_000.0, 2, self.seed ^ 0xba01) as f32) * kept;
        if wild > 0.0 {
            let mut stands = 0.0_f32;
            let ragged = (noise(at / 11.0, self.seed ^ 0xba02) as f32 - 0.5) * 0.45
                + (noise(at / 4.0, self.seed ^ 0xba03) as f32 - 0.5) * 0.15;
            let mut stand = |rock: Round, tall: f32, top: f32| {
                let t = rock.off(at);
                if t > 2.4 {
                    return;
                }
                let wall = 1.0 - smoothstep(top, 1.2, t + ragged);
                let scree = 1.0 - smoothstep(0.8, 2.3, t);
                let up = tall * (0.78 * wall + 0.22 * scree * scree);
                stands = stands.max(up + (terraced(up, 17.0) - up) * 0.4);
            };
            BUTTES.about(at, self.seed, |r| {
                stand(r, 28.0 + 95.0 * r.own as f32, 0.7);
            });
            SPIRES.about(at, self.seed, |r| {
                stand(r, r.across as f32 * (1.6 + 2.2 * r.own as f32), 0.35);
            });
            h += stands * wild;
        }
        let sand = smoothstep(0.5, 0.58, fbm(at / 13_000.0, 2, self.seed ^ 0xd001) as f32)
            * (1.0 - wild)
            * (1.0 - smoothstep(350.0, 600.0, ground))
            * (0.35 + 0.65 * kept);
        if sand > 0.0 {
            let bent = fbm(at / 700.0, 3, self.seed ^ 0xd002) * 5.0;
            let across = at.dot(DVec3::new(0.62, 0.31, 0.72)) / 170.0 + bent;
            let f = (across - across.floor()) as f32;
            let crest = match f < 0.74 {
                true => smoothstep(0.0, 0.74, f),
                false => 1.0 - smoothstep(0.74, 1.0, f),
            };
            let tall = 5.0 + 22.0 * fbm(at / 900.0, 2, self.seed ^ 0xd003) as f32;
            h += crest * tall * sand;
        }

        POCKS.about(at, self.seed, |pit| {
            let r = pit.across as f32;
            h += cratered(pit.off(at), r * 0.2, r * 0.06);
        });
        PITS.about(at, self.seed, |pit| {
            let t = pit.off(at);
            if t < 2.0 {
                let r = pit.across as f32;
                let rough = (noise(at / (pit.across * 0.35), self.seed ^ 0x9a2) as f32 - 0.5) * 0.2;
                h += cratered((t + rough).max(0.0), (r * 0.21).min(62.0), r * 0.05);
            }
        });
        if let Some((t, crater)) = struck {
            let r = crater.across as f32;
            let rough = (fbm(at / (crater.across * 0.3), 3, self.seed ^ 0x9a1) as f32 - 0.5) * 0.3;
            let deep = (r * 0.11).min(140.0);
            h += cratered(
                (t + rough * smoothstep(0.3, 0.8, t)).max(0.0),
                deep,
                r * 0.035,
            );
            h += deep * 0.4 * (1.0 - smoothstep(0.02, 0.13, t + rough * 0.15));
        }
        h.max(LOWEST)
    }
}

/// Steps of `step` metres, each a flat tread and a steep rise at its back.
fn terraced(h: f32, step: f32) -> f32 {
    let t = h / step;
    let tread = t.floor();
    (tread + smoothstep(0.75, 1.0, t - tread)) * step
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: i64, y: i64, z: i64, seed: u32) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (z as u64).wrapping_mul(0x1656_67b1_9e37_79f9)
        ^ u64::from(seed).wrapping_mul(0xd6e8_feb8_6659_fd93);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Value noise in three dimensions, nought to one.
fn noise(p: DVec3, seed: u32) -> f64 {
    let cell = p.floor();
    let f = p - cell;
    let s = f * f * (3.0 - 2.0 * f);
    let (x, y, z) = (cell.x as i64, cell.y as i64, cell.z as i64);
    let at = |i: i64, j: i64, k: i64| hash(x + i, y + j, z + k, seed);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let near = lerp(
        lerp(at(0, 0, 0), at(1, 0, 0), s.x),
        lerp(at(0, 1, 0), at(1, 1, 0), s.x),
        s.y,
    );
    let far = lerp(
        lerp(at(0, 0, 1), at(1, 0, 1), s.x),
        lerp(at(0, 1, 1), at(1, 1, 1), s.x),
        s.y,
    );
    lerp(near, far, s.z)
}

/// Ridged multifractal (Musgrave): sharp crests, and each octave's detail
/// weighted by the one before, so valleys stay smooth and ridges break up.
fn ridged(p: DVec3, octaves: u32, seed: u32) -> f64 {
    let (mut sum, mut amp, mut freq, mut weight, mut total) = (0.0, 0.5, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        let n = noise(
            p * freq + DVec3::splat(o as f64 * 17.3),
            seed.wrapping_add(o),
        );
        let crest = 1.0 - (n * 2.0 - 1.0).abs();
        let crest = crest * crest * weight;
        weight = (crest * 2.0).clamp(0.0, 1.0);
        sum += crest * amp;
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

/// [`noise`] and its gradient, from the interpolant's own derivative (Quilez).
fn noised(p: DVec3, seed: u32) -> (f64, DVec3) {
    let cell = p.floor();
    let f = p - cell;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let (x, y, z) = (cell.x as i64, cell.y as i64, cell.z as i64);
    let at = |i: i64, j: i64, k: i64| hash(x + i, y + j, z + k, seed);
    let (a, b, c, d) = (at(0, 0, 0), at(1, 0, 0), at(0, 1, 0), at(1, 1, 0));
    let (e, g, h, i) = (at(0, 0, 1), at(1, 0, 1), at(0, 1, 1), at(1, 1, 1));
    let (k1, k2, k3) = (b - a, c - a, e - a);
    let (k4, k5, k6) = (a - b - c + d, a - c - e + h, a - b - e + g);
    let k7 = -a + b + c - d + e - g - h + i;
    let value = a
        + k1 * u.x
        + k2 * u.y
        + k3 * u.z
        + k4 * u.x * u.y
        + k5 * u.y * u.z
        + k6 * u.z * u.x
        + k7 * u.x * u.y * u.z;
    let grad = du
        * DVec3::new(
            k1 + k4 * u.y + k6 * u.z + k7 * u.y * u.z,
            k2 + k5 * u.z + k4 * u.x + k7 * u.z * u.x,
            k3 + k6 * u.x + k5 * u.y + k7 * u.x * u.y,
        );
    (value, grad)
}

/// How hard the steepness of the octaves so far holds back the next, and
/// the octaves left whole so a range keeps its mass.
const ERODED: f64 = 1.0;
const SHAPED: u32 = 3;

/// [`ridged`] with each finer octave damped by how steep those before it run
/// along the ground, so flanks wash smooth (Quilez); summed squared, as a
/// signed slope flips across every crest.
fn eroded(p: DVec3, up: DVec3, octaves: u32, seed: u32) -> f64 {
    let (mut sum, mut amp, mut freq, mut weight, mut total) = (0.0, 0.5, 1.0, 1.0, 0.0);
    let mut steep = 0.0;
    for o in 0..octaves {
        let (n, g) = noised(
            p * freq + DVec3::splat(o as f64 * 17.3),
            seed.wrapping_add(o),
        );
        let s = n * 2.0 - 1.0;
        let edge = 1.0 - s.abs();
        let crest = edge * edge * weight;
        let damp = match o < SHAPED {
            true => 1.0,
            false => 1.0 / (1.0 + ERODED * steep),
        };
        sum += crest * amp * damp;
        total += amp;
        let g = g - up * g.dot(up);
        steep += g.length_squared() * (4.0 * edge * weight * amp * freq).powi(2);
        weight = (crest * 2.0).clamp(0.0, 1.0);
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

fn fbm(p: DVec3, octaves: u32, seed: u32) -> f64 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves {
        sum += noise(
            p * freq + DVec3::splat(o as f64 * 17.3),
            seed.wrapping_add(o),
        ) * amp;
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_stays_in_nought_to_one_far_out_on_the_sphere() {
        for n in 0..200 {
            let p = DVec3::new(6.37e6 - n as f64 * 31.7, n as f64 * 1e4, -2e6) / 37.0;
            let v = noise(p, 3);
            assert!((0.0..=1.0).contains(&v), "{v}");
        }
    }

    #[test]
    fn noised_is_noise_and_its_slope() {
        for n in 0..300 {
            let p = DVec3::new(
                n as f64 * 0.731,
                -(n as f64) * 0.377 + 4e5,
                n as f64 * 1.913,
            );
            let (v, g) = noised(p, 11);
            assert!((v - noise(p, 11)).abs() < 1e-12);
            let step = 1e-6;
            let by = |d: DVec3| (noise(p + d * step, 11) - noise(p - d * step, 11)) / (2.0 * step);
            let fd = DVec3::new(by(DVec3::X), by(DVec3::Y), by(DVec3::Z));
            assert!((g - fd).length() < 1e-5, "{g} {fd}");
        }
    }

    #[test]
    fn eroded_ranges_keep_their_mass_and_lose_their_fine_breakup() {
        let up = STARTER.home;
        let east = DVec3::Y.cross(up).normalize();
        let north = up.cross(east);
        let (mut high_was, mut high_now, mut n) = (0.0, 0.0, 0.0);
        let (mut fine_was, mut fine_now, mut jump) = (0.0, 0.0, 0.0_f64);
        for k in 0..100 {
            let base = up * 1_300.0 + north * (k as f64 * 0.37);
            let at = |i: i32| base + east * (i as f64 * 0.002);
            let was = |i: i32| ridged(at(i), 7, 5);
            let now = |i: i32| eroded(at(i), up, 7, 5);
            for i in (1..2_000).step_by(3) {
                let (a, b, c) = (now(i - 1), now(i), now(i + 1));
                assert!((0.0..=1.0).contains(&b), "{b}");
                if was(i) > 0.35 {
                    high_was += was(i).powf(1.5);
                    high_now += b.powf(1.5);
                    n += 1.0;
                }
                fine_was += (was(i - 1) - 2.0 * was(i) + was(i + 1)).abs();
                fine_now += (a - 2.0 * b + c).abs();
                jump = jump.max((b - a).abs());
            }
        }
        assert!(n > 0.0);
        assert!(high_now > high_was * 0.85, "{high_now} {high_was}");
        assert!(fine_now < fine_was * 0.7, "{fine_now} {fine_was}");
        assert!(jump < 0.012, "a step of {jump}");
    }

    fn without_continents() -> Land {
        Land {
            shelf: 0.0,
            ..STARTER
        }
    }

    #[test]
    fn home_is_where_it_was_and_on_a_continents_margin() {
        let (lat, long) = (35f64.to_radians(), 36f64.to_radians());
        let way = DVec3::from(hexglobe::towards(lat, long));
        assert!(way.distance(STARTER.home) < 1e-5);
        let east = DVec3::Y.cross(way).normalize();
        let north = way.cross(east);
        let flat = without_continents();
        for n in 0..400 {
            let a = n as f64 * 0.7;
            let at = way * 6.371e6 + (east * a.cos() + north * a.sin()) * (n as f64 * 100.0);
            assert_eq!(STARTER.height(at), flat.height(at));
        }
        let unkept = Land {
            kept: 1.0,
            ..STARTER
        };
        let held = unkept.continental(way * 6.371e6);
        assert!(
            held.abs() < 0.01,
            "{held} {}",
            STARTER.shore + held / STARTER.shelf * STARTER.margin
        );
    }

    #[test]
    fn the_planet_has_continents_and_oceans() {
        let (mut land, mut solid, mut open, mut all) = (0.0, 0.0, 0.0, 0.0);
        for j in 0..90 {
            for i in 0..180 {
                let lat = (0.5 - (j as f64 + 0.5) / 90.0) * std::f64::consts::PI;
                let long = (i as f64 + 0.5) / 180.0 * std::f64::consts::TAU;
                let at = DVec3::from(hexglobe::towards(lat, long)) * 6.371e6;
                let w = lat.cos();
                let pushed = STARTER.continental(at);
                land += w * f64::from(STARTER.height(at) > 0.0);
                solid += w * f64::from(pushed >= STARTER.shelf);
                open += w * f64::from(pushed <= -STARTER.shelf);
                all += w;
            }
        }
        let (land, solid, open) = (land / all, solid / all, open / all);
        assert!((0.25..0.45).contains(&land), "land {land}");
        assert!(
            solid > 0.15 && open > 0.3,
            "continents {solid}, oceans {open}"
        );
    }

    #[test]
    fn the_weather_follows_latitude_and_is_home_s_at_home() {
        let at = |lat: f64, long: f64| {
            DVec3::from(hexglobe::towards(lat.to_radians(), long.to_radians())) * 6.371e6
        };
        let mean = |lat: f64, f: &dyn Fn(Climate) -> f32| {
            (0..72)
                .map(|k| f(STARTER.climate(at(lat, k as f64 * 5.0))))
                .sum::<f32>()
                / 72.0
        };
        let dry = |c: Climate| c.dry;
        assert!(
            mean(25.0, &dry) > mean(0.0, &dry) + 0.2,
            "the tropics' belts drier"
        );
        assert!(
            mean(25.0, &dry) > mean(55.0, &dry) + 0.2,
            "the westerlies wetter"
        );
        let chill = |c: Climate| c.chill;
        assert!(mean(0.0, &chill) < 0.0 && mean(65.0, &chill) > 20.0);
        assert_eq!(STARTER.climate(STARTER.home * 6.371e6).away, 0.0);
        let bare = Land {
            rain: 0.0,
            life: 0.0,
            ..STARTER
        };
        let c = bare.climate(at(10.0, 20.0));
        assert!(c.dry == 1.0 && c.life == 0.0);
    }

    fn over_ochre() -> f64 {
        crate::world::space::ochre_radius()
    }

    #[test]
    fn a_dry_world_s_ground_is_all_over_its_sea_s_level_and_has_no_steps() {
        let way = LANDFALL.normalize();
        let east = DVec3::Y.cross(way).normalize();
        let on = |n: f64| (way + east * (n / over_ochre())).normalize() * over_ochre();
        let mut last = OCHRE.height(on(0.0));
        let mut tall = 0.0_f32;
        for n in 1..60_000 {
            let h = OCHRE.height(on(f64::from(n)));
            assert!(h >= LOWEST, "{h} at {n} m");
            assert!((h - last).abs() < 18.0, "a step of {} at {n} m", h - last);
            tall = tall.max((h - last).abs());
            last = h;
        }
        assert!(tall > 1.0, "something stands sheer: {tall}");
    }

    #[test]
    fn a_ship_from_home_comes_down_by_a_rich_crater() {
        let under = -crate::world::space::ochre_at().normalize() * over_ochre();
        let crater = OCHRE.rich_about(under).expect("one by it");
        let off = crater.middle.distance(under);
        assert!((2_000.0..7_000.0).contains(&off), "{off} m off");
        assert_eq!(OCHRE.rich(crater.middle), Some(crater));
        let floor = OCHRE.height(crater.middle);
        let side = DVec3::Y.cross(crater.middle).normalize();
        let rim = OCHRE.height((crater.middle + side * crater.across).normalize() * over_ochre());
        let flat =
            OCHRE.height((crater.middle + side * crater.across * 0.3).normalize() * over_ochre());
        assert!(
            rim > flat + 100.0,
            "rim {rim}, floor {flat}, middle {floor}"
        );
        assert!(STARTER.rich_about(STARTER.home * 6.371e6).is_none());
    }

    #[test]
    fn the_coast_is_continuous() {
        let land = STARTER;
        let way = DVec3::new(0.3, 0.8, 0.5).normalize() * 6.371e6;
        let east = DVec3::Y.cross(way).normalize();
        let mut last = land.height(way);
        for n in 1..4_000 {
            let h = land.height(way + east * n as f64);
            assert!((h - last).abs() < 3.0, "a step of {} at {n} m", h - last);
            last = h;
        }
    }
}
