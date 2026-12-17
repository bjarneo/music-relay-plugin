//! Relay: a broadcast tower that sends the beat into the sky as radio rings, as a visualizer plugin of Music.
//!
//! A lattice tower stands in the middle of the field, above the roofs of a city at night. A large cloud mass fills
//! the sky behind it. Each beat flashes the beacon at the top of the tower and sends a radio ring out from it. The
//! ring grows across the sky and fades in about 2 seconds, so the rhythm shows as the distance between the rings. The
//! bass of the beat sets the width and the light of its ring.
//!
//! Each part of the spectrum has its own thing. The bass lights the cloud mass from the inside. The mids light the
//! tower from its foot upward, 1 segment at a time, as a level meter with a peak mark. The treble makes the windows
//! of the city twinkle. With no music the beacon blinks each 2 seconds, the clouds drift and the city is dim.
//!
//! The skyline, the cloud and the windows come from a seed of the title and the artist. A new item switches the
//! lights of the city off, and the lights of the next city come on 1 window at a time.
//!
//! The plugin is also a plain Rust library, so `cargo test` runs it with no WebAssembly.

#![cfg_attr(target_arch = "wasm32", no_std)]

use music_vis::math::{
    TAU, abs, clamp, floor, fract, hash, hash2, lit, mix, noise, sin, smooth, sqrt, unit,
};
use music_vis::{Canvas, Cover, Input, Layout, Part, Place, Visualizer, flag, ink};

music_vis::export!(Relay);

/// The smallest field where the plugin places the parts in the 2 bottom corners, in columns and in rows.
pub const OWN_COLS: u32 = 150;
pub const OWN_ROWS: u32 = 96;
/// The smallest field where the plugin puts the parts in 1 column under the tower.
pub const TALL_COLS: u32 = 80;
pub const TALL_ROWS: u32 = 96;
/// The side of the cover part in the layout of the plugin, in cells.
pub const COVER: u32 = 20;

/// The most rings in the sky at 1 time. Music gives 3 beats for each second at most, and a ring lives 2.2 seconds.
const RINGS: usize = 8;
/// The seconds that a ring lives.
pub const LIFE: f32 = 2.2;
/// The shortest time between 2 flashes of the beacon, in seconds.
pub const GAP: f32 = 1.0 / 3.0;
/// The seconds between 2 blinks of the beacon, and the seconds that 1 blink is on.
pub const BLINK: f32 = 2.0;
const BLINK_ON: f32 = 0.3;
/// The segments of the tower, from the foot to the beacon. The mids light them as a level meter.
pub const SEGMENTS: usize = 16;
/// The large puffs of the cloud mass, and its puffs with the small puffs on the tops of the large ones.
const BIG: usize = 16;
const MASS: usize = 52;
/// The flat puffs of each of the 2 far cloud banks at the sides, and all puffs.
const BANK: usize = 6;
const PUFFS: usize = MASS + 2 * BANK;
// A mask of 64 bits holds the puffs that reach a row.
const _: () = assert!(PUFFS <= 64);
/// The widest field, in columns. The skyline keeps 1 value for each column.
const MAX_COLS: usize = 1024;
/// The clocks start again after this many seconds, so their steps stay small. The value is a multiple of `BLINK`.
const CLOCK_WRAP: f32 = 4096.0;

/// The part of the height of the tower where the lattice body ends and the spire starts.
const BODY: f32 = 0.64;
/// The part of the height of the tower where the main deck is.
const DECK: f32 = 0.36;

/// 1 radio ring.
#[derive(Clone, Copy)]
struct Ring {
    /// The seconds since the beat. A ring that is `LIFE` seconds old is gone.
    age: f32,
    /// The light of the ring, from the bass of its beat. 0 is no ring.
    power: f32,
    /// The width of the ring in cells, from the bass of its beat.
    width: f32,
}

const NO_RING: Ring = Ring {
    age: LIFE,
    power: 0.0,
    width: 1.0,
};

/// 1 puff of the cloud mass: a ball of cloud.
#[derive(Clone, Copy)]
struct Puff {
    /// The middle, in columns and in rows, and how near the ball is to the eye, in cells.
    x: f32,
    y: f32,
    z: f32,
    /// The radius in cells, and the height of the puff as a part of its width.
    r: f32,
    flat: f32,
    /// The light of the puff: 1 in the cloud mass, less in a far bank.
    light: f32,
    /// The phase of the slow drift of the puff, as a part of a turn.
    phase: f32,
}

const NO_PUFF: Puff = Puff {
    x: 0.0,
    y: 0.0,
    z: 0.0,
    r: 0.0,
    flat: 1.0,
    light: 1.0,
    phase: 0.0,
};

/// The places of the picture on a field of `cols` by `rows` cells.
#[derive(Clone, Copy)]
struct Geo {
    cols: f32,
    rows: f32,
    /// The size of the picture in cells: the rows, or less on a narrow field.
    s: f32,
    /// The middle column of the tower.
    cx: f32,
    /// The row of the foot of the tower, and the rows from the foot to the beacon.
    base: f32,
    height: f32,
    /// The half width of the foot of the tower, in cells.
    foot: f32,
    /// The row where the far city stands.
    far: f32,
    /// The usual row of the roofs of the near city.
    near: f32,
}

impl Geo {
    fn new(cols: usize, rows: usize, room: Room) -> Geo {
        let (c, r) = (cols as f32, rows as f32);
        let s = r.min(c * 0.625);
        // With 1 column of parts under the tower, the tower and the city stand higher, so the parts cover only the
        // city.
        let tall = room == Room::Tall;
        let (base, top) = if tall {
            (0.62 * r, 0.08 * r)
        } else {
            (0.86 * r, 0.16 * r)
        };
        Geo {
            cols: c,
            rows: r,
            s,
            cx: c * 0.5,
            base,
            height: base - top,
            foot: (0.085 * s).max(2.0),
            far: if tall { 0.58 * r } else { 0.775 * r },
            near: if tall { 0.66 * r } else { 0.87 * r },
        }
    }

    /// The column and the row of the beacon.
    fn beacon(&self) -> (f32, f32) {
        (self.cx, self.base - self.height)
    }

    /// The half width of the tower at the height `y`, where 0 is the foot and 1 the beacon.
    fn half(&self, y: f32) -> f32 {
        if y < BODY {
            // The legs of the tower curve in, as the legs of a lattice tower do.
            let s = 1.0 - y / BODY;
            0.9 + (self.foot - 0.9) * (0.75 * s * s + 0.25 * s)
        } else {
            0.45 + 0.45 * (1.0 - (y - BODY) / (1.0 - BODY))
        }
    }

    /// The scale of the details: 1 on a field of 150 rows.
    fn unit(&self) -> f32 {
        (self.s / 150.0).max(0.5)
    }
}

/// How much room the field gives the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Room {
    /// The parts stand in the 2 bottom corners.
    Wide,
    /// The parts stand in 1 column under the tower.
    Tall,
    /// The layout of Music.
    Small,
}

/// The room of a field of `cols` by `rows` cells.
pub fn room(cols: u32, rows: u32) -> Room {
    if cols >= OWN_COLS && rows >= OWN_ROWS {
        Room::Wide
    } else if cols >= TALL_COLS && rows >= TALL_ROWS {
        Room::Tall
    } else {
        Room::Small
    }
}

/// The inks of a theme.
struct Skin {
    /// The body of a near building and its roof line.
    near: u8,
    roof: u8,
    /// The dither of the body of a far building, 0 to 1, and its ink.
    far_fill: f32,
    far: u8,
    /// The haze over the city and the streaks of cloud in the sky.
    haze: u8,
    /// The core and the halo of the flash of the beacon.
    core: u8,
    halo: u8,
    /// The 3 steps of the cloud mass, from the dark side to the side that the glow lights, and the light of the
    /// cloud.
    cloud: [u8; 3],
    cloud_gain: f32,
    /// The 3 steps of a ring, from its faint tail to its front.
    ring: [u8; 3],
}

const DARK: Skin = Skin {
    near: ink::GROUND,
    roof: ink::DIM,
    far_fill: 0.32,
    far: ink::BLUE_DIM,
    haze: ink::BLUE_DIM,
    core: ink::CREST,
    halo: ink::HOVER,
    cloud: [ink::BLUE_DIM, ink::BLUE, ink::HOVER],
    cloud_gain: 1.0,
    ring: [ink::BLUE_DIM, ink::BLUE, ink::CYAN],
};

/// On a light theme the ground is light and the foreground is dark. The city is a pale tint with a darker roof line,
/// and the flash is a hue, not the dark foreground.
const PALE: Skin = Skin {
    near: ink::DIM,
    roof: ink::MID,
    far_fill: 0.45,
    far: ink::BLUE_DIM,
    haze: ink::BLUE_DIM,
    core: ink::ORANGE,
    halo: ink::YELLOW,
    cloud: [ink::BLUE_DIM, ink::BLUE_DIM, ink::BLUE],
    cloud_gain: 0.9,
    ring: [ink::BLUE_DIM, ink::BLUE, ink::CYAN],
};

pub struct Relay {
    /// The radio rings in the sky.
    rings: [Ring; RINGS],
    /// The seconds since the last flash of the beacon, and the count of the flashes.
    since: f32,
    pub flashes: u32,
    /// The light of the last flash. It falls in about 0.2 second.
    flash: f32,
    /// The bass, smoothed, and the glow that it gives the cloud mass. The glow rises fast and falls slowly.
    bass: f32,
    glow: f32,
    /// The level meter of the mids on the tower, its peak mark, and the seconds that the peak mark still holds.
    meter: f32,
    peak: f32,
    hold: f32,
    /// The treble and the loudness, smoothed.
    treble: f32,
    loud: f32,
    /// The seconds that the plugin ran, for the blink.
    clock: f32,
    /// The phase of the twinkle of the windows. The treble makes it run faster.
    twinkle: f32,
    /// The drift of the clouds, in turns.
    drift: f32,
    /// The seed of the city of the item, and whether the plugin saw an item.
    seed: u32,
    started: bool,
    /// How much of the lights of the city show, 0 to 1. A new item lets them go out, and the next lights come on.
    fade: f32,
    /// The theme is light.
    pale: bool,
    /// The hue of the tower.
    hue: u8,
    /// The field, the seed and the room of the skyline and the cloud below.
    built: (usize, usize, u32, bool),
    /// The skyline: the top row of the building at each column, the first column of that building, and its number.
    /// A column with no near building has the top row `i16::MAX`.
    near_top: [i16; MAX_COLS],
    near_x0: [i16; MAX_COLS],
    near_id: [u16; MAX_COLS],
    far_top: [i16; MAX_COLS],
    far_x0: [i16; MAX_COLS],
    far_id: [u16; MAX_COLS],
    /// The puffs of the clouds at rest, and the middle column of the cloud mass.
    puffs: [Puff; PUFFS],
    mass_x: f32,
}

/// The seed of the city of an item: a hash of its title and its artist.
fn seed_of(input: &Input) -> u32 {
    let mut seed = 0x811c_9dc5u32;
    for text in [input.title.as_str(), "\n", input.artist.as_str()] {
        for byte in text.bytes() {
            seed = (seed ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
    }
    hash(seed)
}

/// The mean level of the bands from `from` to `to`, as parts of the spectrum.
fn part_of(levels: &[f32], from: f32, to: f32) -> f32 {
    let n = levels.len();
    let (a, b) = (
        (from * n as f32) as usize,
        ((to * n as f32) as usize).min(n),
    );
    if a >= b {
        return 0.0;
    }
    levels[a..b].iter().sum::<f32>() / (b - a) as f32
}

/// The ink of a light `v` from 0 to 1 on a ramp of 3 steps over the ground, with the ordered dither.
fn ramp(v: f32, steps: &[u8; 3], col: i32, row: i32) -> u8 {
    let v = clamp(v, 0.0, 0.999) * 3.0;
    let low = floor(v);
    match (low as usize, lit(v - low, col, row)) {
        (0, false) => ink::GROUND,
        (0, true) => steps[0],
        (k, false) => steps[k - 1],
        (k, true) => steps[k],
    }
}

/// The ink of a lit window. `h` is the hash of the window, and `bright` makes it the full hue.
fn window_ink(h: u32, bright: bool) -> u8 {
    let pick = unit(hash2(h, 0x3a));
    let hue = if pick < 0.5 {
        ink::YELLOW
    } else if pick < 0.72 {
        ink::ORANGE
    } else if pick < 0.88 {
        ink::CYAN
    } else {
        ink::MAGENTA
    };
    if bright { hue } else { ink::dim(hue) }
}

impl Relay {
    /// Make the skyline and the cloud mass of a field and a seed.
    fn build(&mut self, cols: usize, rows: usize, geo: &Geo) {
        let key = (
            cols,
            rows,
            self.seed,
            room(cols as u32, rows as u32) == Room::Tall,
        );
        if self.built == key {
            return;
        }
        self.built = key;
        let (r, u) = (geo.rows, geo.unit());
        let cols = cols.min(MAX_COLS);
        // The far city: narrow buildings, close together. A few tall towers stand over the others.
        let (mut col, mut k) = (0usize, 0u32);
        while col < cols {
            let h = hash2(self.seed ^ 0xfa12_0000, k);
            let w = (((3.0 + 6.0 * unit(h)) * u) as usize).max(2);
            let lift = if unit(hash2(h, 1)) > 0.88 {
                0.08 + 0.07 * unit(hash2(h, 2))
            } else {
                let v = unit(hash2(h, 2));
                0.012 + 0.06 * v * v
            };
            let top = (geo.far - lift * r) as i16;
            for c in col..(col + w).min(cols) {
                (self.far_top[c], self.far_x0[c], self.far_id[c]) = (top, col as i16, k as u16);
            }
            col += w;
            k += 1;
        }
        // The near city: wider blocks with gaps between them. The roofs are lower near the tower, so more of the
        // tower shows.
        let (mut col, mut k) = (0usize, 0u32);
        while col < cols {
            let h = hash2(self.seed ^ 0x0ea1_0000, k);
            if k > 0 && unit(hash2(h, 3)) < 0.2 {
                let gap = (((1.0 + 3.0 * unit(hash2(h, 4))) * u) as usize).max(1);
                for c in col..(col + gap).min(cols) {
                    (self.near_top[c], self.near_x0[c], self.near_id[c]) =
                        (i16::MAX, col as i16, k as u16);
                }
                col += gap;
                k += 1;
                continue;
            }
            let w = (((8.0 + 14.0 * unit(h)) * u) as usize).max(4);
            let mid = (col as f32 + w as f32 * 0.5 - geo.cx) / (geo.cols * 0.5);
            let low = 1.0 - smooth(0.0, 0.35, abs(mid));
            let top = (geo.near + r * (0.06 * unit(hash2(h, 5)) - 0.035 + 0.045 * low)) as i16;
            for c in col..(col + w).min(cols) {
                (self.near_top[c], self.near_x0[c], self.near_id[c]) = (top, col as i16, k as u16);
            }
            col += w;
            k += 1;
        }
        // The cloud mass: a broad base over the far city, a column, and a wide head near the top of the sky.
        let gx = geo.cx + (unit(self.seed ^ 0xc10d) - 0.5) * 0.10 * geo.cols;
        let (bottom, top) = (geo.far - 0.03 * r, 0.03 * r);
        let s = geo.s;
        for i in 0..PUFFS {
            let h = hash2(self.seed ^ 0xc10d_0000, i as u32);
            let puff = if i >= MASS {
                // A far bank of flat clouds at 1 side, behind the cloud mass. It is dim, so the rings stand out.
                let side = if i < MASS + BANK { -1.0 } else { 1.0 };
                let k = ((i - MASS) % BANK) as f32 / (BANK - 1) as f32;
                let x = geo.cx + side * geo.cols * (0.26 + 0.2 * k + 0.04 * unit(hash2(h, 1)));
                let y = r
                    * (0.36
                        + 0.1 * unit(hash2(self.seed, 0xba00 + (i - MASS) as u32 / BANK as u32))
                        + 0.05 * unit(hash2(h, 2)));
                let radius = s * (0.055 + 0.04 * unit(hash2(h, 3)));
                let z = -2.0 * s + unit(hash2(h, 4)) * radius;
                Puff {
                    x,
                    y,
                    z,
                    r: radius,
                    flat: 0.42,
                    light: 0.55,
                    phase: unit(hash2(h, 5)),
                }
            } else if i < BIG {
                // The group of a large puff: 0 the base, 1 the column, 2 the head.
                let (lo, hi, spread, size) = match i * 3 / BIG {
                    0 => (0.0, 0.25, 0.30, 0.075),
                    1 => (0.25, 0.6, 0.13, 0.085),
                    _ => (0.6, 1.0, 0.20, 0.08),
                };
                let t = mix(lo, hi, unit(hash2(h, 1)));
                let radius = s * (size + 0.04 * unit(hash2(h, 2)));
                let x = gx + (unit(hash2(h, 3)) * 2.0 - 1.0) * spread * s;
                let y = mix(bottom - 0.4 * radius, top + radius, t);
                Puff {
                    x,
                    y,
                    z: unit(hash2(h, 4)) * 0.6 * radius,
                    r: radius,
                    flat: 1.0,
                    light: 1.0,
                    phase: unit(hash2(h, 5)),
                }
            } else {
                // A small puff sits on the top of a large puff, so the cloud has the lumps of a cauliflower.
                let parent = self.puffs[i % BIG];
                let a = TAU * (0.56 + 0.38 * unit(hash2(h, 1)));
                let (ax, ay) = (sin(a + TAU * 0.25), sin(a));
                let radius = parent.r * (0.32 + 0.2 * unit(hash2(h, 2)));
                let out = parent.r - 0.55 * radius;
                Puff {
                    x: parent.x + ax * out,
                    y: parent.y + ay * out,
                    z: parent.z + 0.25 * parent.r,
                    r: radius,
                    flat: 1.0,
                    light: 1.0,
                    phase: parent.phase,
                }
            };
            self.puffs[i] = puff;
        }
        let (left, right) = self.puffs[..MASS]
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| {
                (a.min(p.x - p.r), b.max(p.x + p.r))
            });
        self.mass_x = 0.5 * (left + right);
    }

    /// Move the state by the time of 1 frame.
    fn step(&mut self, input: &Input) {
        let still = input.has(flag::STILL);
        let dt = input.dt;
        self.pale = input.light();
        let want = seed_of(input);
        if !self.started {
            (self.seed, self.started) = (want, true);
            self.fade = if still { 1.0 } else { 0.0 };
            self.hue = Relay::hue_of(want);
        }
        if want != self.seed {
            // The lights of the last city go out, and its cloud and its buildings fade. Then the next city is there,
            // and its lights come on.
            self.fade = if still { 0.0 } else { self.fade - dt * 2.0 };
            if self.fade <= 0.0 {
                (self.seed, self.hue) = (want, Relay::hue_of(want));
                self.fade = if still { 1.0 } else { 0.0 };
            }
        } else if self.fade < 1.0 {
            self.fade = if still {
                1.0
            } else {
                (self.fade + dt * 0.7).min(1.0)
            };
        }
        if still {
            // A still frame has no time and no bands. It shows 3 rings, a lit cloud and a tower that is half lit.
            (self.bass, self.glow, self.treble, self.loud, self.flash) =
                (0.5, 0.55, 0.35, 0.5, 0.7);
            (self.meter, self.peak, self.hold) = (0.56, 0.7, 0.0);
            for (k, ring) in self.rings.iter_mut().enumerate() {
                *ring = if k < 3 {
                    Ring {
                        age: 0.22 + 0.55 * k as f32,
                        power: 0.95 - 0.1 * k as f32,
                        width: 2.5,
                    }
                } else {
                    NO_RING
                };
            }
            return;
        }
        let levels = input.levels();
        let (bass, mid, treble) = (
            part_of(levels, 0.0, 0.14),
            part_of(levels, 0.14, 0.5),
            part_of(levels, 0.5, 1.0),
        );
        self.bass += (bass - self.bass) * clamp(dt * 14.0, 0.0, 1.0);
        self.treble += (treble - self.treble) * clamp(dt * 10.0, 0.0, 1.0);
        self.loud += (input.loudness - self.loud) * clamp(dt * 6.0, 0.0, 1.0);
        // The glow of the cloud follows the bass at once when it rises, and falls in about 1 second.
        let want_glow = clamp(bass * 1.4, 0.0, 1.0);
        self.glow = if want_glow > self.glow {
            self.glow + (want_glow - self.glow) * clamp(dt * 16.0, 0.0, 1.0)
        } else {
            (self.glow - dt * 0.9).max(want_glow)
        };
        // The meter of the tower rises at once and falls 1 segment at a time. The peak mark holds, then falls.
        let want_meter = clamp(mid * 1.5, 0.0, 1.0);
        self.meter = if want_meter > self.meter {
            self.meter + (want_meter - self.meter) * clamp(dt * 20.0, 0.0, 1.0)
        } else {
            (self.meter - dt * 1.1).max(want_meter)
        };
        if self.meter >= self.peak {
            (self.peak, self.hold) = (self.meter, 0.6);
        } else if self.hold > 0.0 {
            self.hold -= dt;
        } else {
            self.peak = (self.peak - dt * 0.5).max(self.meter);
        }
        // The rings grow older. A beat flashes the beacon and sends a ring, at most each `GAP` seconds.
        for ring in self.rings.iter_mut() {
            ring.age = (ring.age + dt).min(LIFE);
        }
        self.since = (self.since + dt).min(10.0);
        self.flash = (self.flash - dt * 5.0).max(0.0);
        if input.beat() && self.since >= GAP {
            self.since = 0.0;
            self.flash = 1.0;
            self.flashes += 1;
            let kick = clamp(bass * 1.3, 0.0, 1.0);
            let mut oldest = 0;
            for (k, ring) in self.rings.iter().enumerate() {
                if ring.age > self.rings[oldest].age {
                    oldest = k;
                }
            }
            self.rings[oldest] = Ring {
                age: 0.0,
                power: 0.45 + 0.6 * kick,
                width: 1.0 + 3.0 * kick,
            };
        }
        // The clocks. The treble makes the windows twinkle faster, and the loudness moves the clouds faster.
        self.clock += dt;
        if self.clock >= CLOCK_WRAP {
            self.clock -= CLOCK_WRAP;
        }
        self.twinkle += dt * (0.6 + 9.0 * self.treble);
        if self.twinkle >= CLOCK_WRAP {
            self.twinkle -= CLOCK_WRAP;
        }
        self.drift += dt * (1.0 + 2.0 * self.loud) / 90.0;
        if self.drift >= 1.0 {
            self.drift -= 1.0;
        }
    }

    /// The hue of the tower of an item.
    fn hue_of(seed: u32) -> u8 {
        if unit(hash2(seed, 0x70e2)) < 0.7 {
            ink::RED
        } else {
            ink::MAGENTA
        }
    }

    /// The puffs of the cloud mass at this moment: each puff drifts slowly round its place.
    fn live_puffs(&self, size: f32) -> [Puff; PUFFS] {
        let mut live = self.puffs;
        for puff in live.iter_mut() {
            let a = TAU * (self.drift + puff.phase);
            puff.x += 2.0 * size * sin(a);
            puff.y += 0.8 * size * sin(2.0 * a + 1.3);
            puff.r *= 1.0 + 0.04 * sin(3.0 * a + 0.7);
        }
        live
    }

    /// The light of the clouds at a cell, 0 to 1, or `None` where the sky has no cloud. `row` is the mask of the
    /// puffs that reach the row of the cell. `centre` is the middle and the radius of the glow inside the cloud.
    fn cloud(
        &self,
        live: &[Puff; PUFFS],
        row: u64,
        x: f32,
        y: f32,
        centre: (f32, f32, f32),
    ) -> Option<f32> {
        let mut best = f32::MIN;
        let (mut normal, mut light) = ((0.0, 0.0, 0.0), 1.0);
        let mut mask = row;
        while mask != 0 {
            let puff = &live[mask.trailing_zeros() as usize];
            mask &= mask - 1;
            let (dx, dy) = (x - puff.x, (y - puff.y) / puff.flat);
            let (d2, r2) = (dx * dx + dy * dy, puff.r * puff.r);
            if d2 >= r2 {
                continue;
            }
            let h = sqrt(r2 - d2);
            if puff.z + h > best {
                best = puff.z + h;
                (normal, light) = ((dx / puff.r, dy / puff.r, h / puff.r), puff.light);
            }
        }
        if best == f32::MIN {
            return None;
        }
        // The sky lights the clouds from above at the left, and the edge of a lump is dark, so the lumps stand apart.
        // The glow inside shows most where a puff is thin.
        let shade = clamp(
            -0.4 * normal.0 - 0.75 * normal.1 + 0.52 * normal.2,
            0.0,
            1.0,
        );
        let thin = 1.0 - normal.2;
        let edge = 0.4 + 0.6 * sqrt(normal.2);
        let (gx, gy, gr) = centre;
        let (dx, dy) = (x - gx, y - gy);
        let near = clamp(1.0 - sqrt(dx * dx + dy * dy) / gr, 0.0, 1.0);
        let inside = self.glow * near * (0.5 + 0.5 * thin);
        let rest = (0.06 + 0.46 * shade) * edge;
        Some((light * rest + 0.8 * inside) * self.fade)
    }

    /// The light of the rings at a cell `d` cells from the beacon, 0 to about 1.
    fn ring(&self, d: f32, speed: f32, size: f32) -> f32 {
        let mut best = 0.0f32;
        for ring in &self.rings {
            if ring.power <= 0.0 || ring.age >= LIFE {
                continue;
            }
            let width = ring.width * size;
            let behind = ring.age * speed - d;
            if !(-0.5..=width).contains(&behind) {
                continue;
            }
            // The front of the ring is bright, and its tail fades. An old ring fades.
            let life = 1.0 - ring.age / LIFE;
            let front = 1.0 - 0.6 * clamp(behind / width, 0.0, 1.0);
            best = best.max(ring.power * life * (0.4 + 0.6 * life) * front);
        }
        best
    }

    /// The ink of the tower at a cell `dx` columns from its middle, or `None`. `y` is the height of the row, 0 at the
    /// foot and 1 at the beacon.
    fn tower(&self, geo: &Geo, dx: f32, y: f32, row: i32) -> Option<u8> {
        if !(0.0..=1.0).contains(&y) {
            return None;
        }
        let w = geo.half(y);
        let adx = abs(dx);
        let span = y * SEGMENTS as f32;
        let seg = (span as usize).min(SEGMENTS - 1);
        let seg_rows = geo.height / SEGMENTS as f32;
        // The first row of each segment is a brace across the tower.
        let brace = fract(span) * seg_rows < 1.0;
        let deck_rows = (2.0 * geo.unit()).max(2.0) + 1.0;
        let deck = y >= DECK && (y - DECK) * geo.height < deck_rows;
        let top_deck = y >= BODY - 1.5 / geo.height && y < BODY + 0.5 / geo.height;
        let on = if deck {
            adx <= geo.half(DECK) + 1.6 * geo.unit()
        } else if top_deck {
            adx <= geo.half(BODY) + 1.2
        } else if adx > w + 0.5 {
            false
        } else if y >= BODY {
            // The spire: a gap between 2 segments shows the steps of the meter.
            !brace || seg_rows < 3.0
        } else if w < 2.5 {
            true
        } else if adx > w - (0.1 * w).max(1.0) || brace {
            // The 2 legs and the braces.
            true
        } else if seg == 0 {
            // The foot stands on 2 legs with an open arch between them.
            false
        } else {
            // The X of the lattice in each segment.
            let target = (2.0 * fract(span) - 1.0) * w;
            let tol = 0.5 * (2.0 * w / seg_rows).max(1.0) + 0.05;
            abs(dx - target) < tol || abs(dx + target) < tol
        };
        if !on {
            return None;
        }
        let lit_segs = (self.meter * self.fade * SEGMENTS as f32 + 0.5) as usize;
        let lit_here = seg < lit_segs;
        let peak = ((self.peak * SEGMENTS as f32) as usize).min(SEGMENTS - 1);
        if self.peak * self.fade > 0.04 && seg == peak {
            return Some(ink::FG);
        }
        if deck && !self.pale && (row & 1) == 0 && adx < geo.half(DECK) {
            // The windows of the main deck.
            return Some(if lit_here {
                ink::YELLOW
            } else {
                ink::YELLOW_DIM
            });
        }
        Some(if lit_here {
            self.hue
        } else {
            ink::dim(self.hue)
        })
    }

    /// The ink of the beacon at a cell `(dx, dy)` from it, or `None`.
    fn beacon(&self, dx: f32, dy: f32, size: f32, skin: &Skin) -> Option<u8> {
        let (adx, ady) = (abs(dx), abs(dy));
        if self.flash > 0.0 {
            let f = self.flash;
            let d = sqrt(dx * dx + dy * dy) / size;
            if d < 0.7 + 1.6 * f {
                return Some(skin.core);
            }
            if d < 1.2 + 3.4 * f {
                return Some(skin.halo);
            }
            // A short cross of light: wide to the sides, short up and down.
            if (ady < 0.5 && adx < size * 9.0 * f) || (adx < 0.5 && ady < size * 5.0 * f) {
                return Some(skin.halo);
            }
        }
        let on = fract(self.clock / BLINK) * BLINK < BLINK_ON;
        if on && adx < 0.5 + 0.6 * size && ady < 0.5 + 0.6 * size {
            return Some(ink::RED);
        }
        None
    }

    /// The part of the windows of a floor that have a light. Some buildings are dark, and some floors are lit along
    /// their whole length.
    fn share(building: u32, floor: i32) -> f32 {
        let lights = unit(hash2(building, 0x5a));
        let row = unit(hash2(building, 0x100 + floor as u32));
        if row < 0.12 {
            0.9
        } else if row < 0.45 {
            0.05
        } else {
            0.55 * lights * lights
        }
    }

    /// The light of the mist round the lit part of the tower, 0 to 1, at a cell `dx` columns from its middle and at
    /// the height `y`.
    fn mist(&self, geo: &Geo, dx: f32, y: f32) -> f32 {
        let meter = self.meter * self.fade;
        let top = meter + 0.06;
        if y < -0.05 || y > top {
            return 0.0;
        }
        // The mist is wide and dense at the foot, and thin near the top of the lit part.
        let low = 1.0 - smooth(0.0, top, y);
        let out = abs(dx) - geo.half(y.max(0.0));
        let reach = (2.0 + 8.0 * meter) * geo.unit() * (0.3 + 0.7 * low);
        if out <= 0.0 || out >= reach {
            return 0.0;
        }
        let near = 1.0 - out / reach;
        near * near * (0.15 + 0.4 * meter) * low * self.fade
    }

    /// The ink of a window with the hash `h`, or `None` when it is dark. `share` is the part of the windows that
    /// have a light. The treble makes the lit windows twinkle to the full hue.
    fn window(&self, h: u32, share: f32, twinkle: f32) -> Option<u8> {
        if unit(h) >= share || unit(hash2(h, 0x0f)) >= self.fade {
            return None;
        }
        let wave = noise(self.twinkle + 37.0 * unit(hash2(h, 0x71)), hash2(h, 0x72));
        let bright = twinkle > 0.02 && wave > 1.0 - 0.75 * twinkle;
        Some(window_ink(h, bright))
    }
}

impl Visualizer for Relay {
    const INFO: &'static str = "name = \"Relay\"\n\
        version = \"1.0.0\"\n\
        about = \"A broadcast tower over a city at night. Each beat sends a radio ring across the sky.\"\n";

    fn new() -> Relay {
        Relay {
            rings: [NO_RING; RINGS],
            since: 10.0,
            flashes: 0,
            flash: 0.0,
            bass: 0.0,
            glow: 0.0,
            meter: 0.0,
            peak: 0.0,
            hold: 0.0,
            treble: 0.0,
            loud: 0.0,
            clock: 0.0,
            twinkle: 0.0,
            drift: 0.0,
            seed: 0,
            started: false,
            fade: 0.0,
            pale: false,
            hue: ink::RED,
            built: (0, 0, 0, false),
            near_top: [0; MAX_COLS],
            near_x0: [0; MAX_COLS],
            near_id: [0; MAX_COLS],
            far_top: [0; MAX_COLS],
            far_x0: [0; MAX_COLS],
            far_id: [0; MAX_COLS],
            puffs: [NO_PUFF; PUFFS],
            mass_x: 0.0,
        }
    }

    fn layout(&self, input: &Input) -> Layout {
        match room(input.cols, input.rows) {
            // The tower has the middle of the screen. The parts stand in the 2 bottom corners, in front of the city.
            Room::Wide => Layout::standard()
                .place(Part::Cover, Place::BottomLeft)
                .place(Part::Words, Place::BottomLeft)
                .place(Part::Time, Place::BottomRight)
                .place(Part::Transport, Place::BottomRight)
                .place(Part::Next, Place::BottomRight)
                .cover_cells(COVER),
            // The parts stand in 1 column under the tower. The field has no room for the cover.
            Room::Tall => Layout::standard()
                .hide(Part::Cover)
                .place(Part::Words, Place::Bottom)
                .place(Part::Time, Place::Bottom)
                .place(Part::Transport, Place::Bottom)
                .place(Part::Next, Place::Bottom),
            Room::Small => Layout::standard(),
        }
    }

    fn draw(&mut self, input: &Input, _cover: Option<Cover<'_>>, canvas: &mut Canvas<'_>) {
        let (cols, rows) = (canvas.cols(), canvas.rows());
        if cols < 8 || rows < 8 {
            canvas.clear(ink::GROUND);
            return;
        }
        self.step(input);
        let geo = Geo::new(cols, rows, room(cols as u32, rows as u32));
        self.build(cols, rows, &geo);
        let skin = if self.pale { &PALE } else { &DARK };
        let u = geo.unit();
        let live = self.live_puffs(u);
        let (bx, by) = geo.beacon();
        // The rings reach the far corners of the sky at the end of their life.
        let reach = sqrt((geo.cols * 0.5) * (geo.cols * 0.5) + (geo.far - by) * (geo.far - by));
        let speed = reach / LIFE;
        let centre = (self.mass_x, mix(by, geo.far, 0.4), 0.6 * geo.s);
        let flash_reach = (1.2 + 3.4 * self.flash).max(9.0 * self.flash) * u + 1.5;
        let twinkle = clamp(self.treble * 1.6, 0.0, 1.0);
        let out = canvas.cells();
        for row in 0..rows {
            let ri = row as i32;
            let yc = row as f32 + 0.5;
            let y = (geo.base - yc) / geo.height;
            let dy = yc - by;
            // The haze over the far city. The glow of the cloud lights it a little.
            let haze =
                0.2 * smooth(geo.far - 0.1 * geo.rows, geo.far, yc) * (0.8 + 0.5 * self.glow);
            // The puffs that reach this row, and the half width of the tower with its decks in this row.
            let mut puffs = 0u64;
            for (i, puff) in live.iter().enumerate() {
                if abs(yc - puff.y) < puff.r * puff.flat {
                    puffs |= 1 << i;
                }
            }
            let tower_reach = if (0.0..=1.0).contains(&y) {
                geo.half(y) + 1.6 * u + 2.0
            } else {
                -1.0
            };
            for col in 0..cols.min(MAX_COLS) {
                let ci = col as i32;
                let xc = col as f32 + 0.5;
                let dx = xc - bx;
                let near_top = i32::from(self.near_top[col]);
                let cell = if ri >= near_top {
                    // The near city: dark blocks with a roof line and windows.
                    let x0 = i32::from(self.near_x0[col]);
                    let (wc, wr) = (ci - x0 - 1, ri - near_top - 2);
                    let next = if col + 1 < cols {
                        i32::from(self.near_x0[col + 1])
                    } else {
                        -1
                    };
                    if !lit(self.fade, ci, ri) {
                        ink::GROUND
                    } else if ri == near_top {
                        skin.roof
                    } else if wc >= 0 && wr >= 0 && wc % 3 == 0 && wr % 3 == 0 && next == x0 {
                        let id = u32::from(self.near_id[col]) ^ self.seed;
                        let h = hash2(id, ((wc as u32) << 12) ^ wr as u32);
                        self.window(h, Relay::share(id, wr / 3), twinkle)
                            .unwrap_or(skin.near)
                    } else {
                        skin.near
                    }
                } else if let Some(cell) = (abs(dx) < flash_reach && abs(dy) < flash_reach)
                    .then(|| self.beacon(dx, dy, u, skin))
                    .flatten()
                {
                    cell
                } else if let Some(cell) = (abs(xc - geo.cx) < tower_reach)
                    .then(|| self.tower(&geo, xc - geo.cx, y, ri))
                    .flatten()
                {
                    cell
                } else if ri >= i32::from(self.far_top[col]) {
                    // The far city: hazy towers with small windows. A red light blinks on the roof of a tall tower.
                    let top = i32::from(self.far_top[col]);
                    let x0 = i32::from(self.far_x0[col]);
                    let id = self.far_id[col];
                    let (wc, wr) = (ci - x0 - 1, ri - top - 1);
                    let next = if col + 1 < cols {
                        i32::from(self.far_x0[col + 1])
                    } else {
                        -1
                    };
                    let tall = geo.far - top as f32 > 0.075 * geo.rows;
                    let body = if lit(self.mist(&geo, xc - geo.cx, y), ci, ri) {
                        ink::dim(self.hue)
                    } else if lit(skin.far_fill * self.fade, ci, ri) {
                        skin.far
                    } else {
                        ink::GROUND
                    };
                    if tall && ri == top && ci == x0 + 1 {
                        let blink = fract((self.clock + 0.37 * f32::from(id % 7)) / BLINK) * BLINK
                            < BLINK_ON;
                        if blink { ink::RED } else { body }
                    } else if wc >= 0 && wr >= 0 && wc % 2 == 0 && wr % 2 == 0 && next == x0 {
                        let id = u32::from(id) ^ self.seed ^ 0x5eed;
                        let h = hash2(id, ((wc as u32) << 12) ^ wr as u32);
                        self.window(h, 0.5 * Relay::share(id, wr / 2), twinkle)
                            .unwrap_or(body)
                    } else {
                        body
                    }
                } else {
                    let wave = self.ring(sqrt(dx * dx + dy * dy), speed, u);
                    let cloud = self.cloud(&live, puffs, xc, yc, centre);
                    if wave > 0.66 {
                        // The front of a ring is bright in the open sky and in the cloud.
                        skin.ring[2]
                    } else if let Some(v) = cloud {
                        // A ring lights the cloud that it crosses.
                        let v = skin.cloud_gain * v + 0.55 * wave;
                        if lit(self.mist(&geo, xc - geo.cx, y), ci, ri) {
                            ink::dim(self.hue)
                        } else {
                            ramp(v, &skin.cloud, ci, ri)
                        }
                    } else if wave > 0.02 && ramp(wave, &skin.ring, ci, ri) != ink::GROUND {
                        ramp(wave, &skin.ring, ci, ri)
                    } else if lit(self.mist(&geo, xc - geo.cx, y), ci, ri) {
                        ink::dim(self.hue)
                    } else if lit(haze, ci, ri) {
                        skin.haze
                    } else {
                        ink::GROUND
                    }
                };
                out[row * cols + col] = cell;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_vis::{INPUT_SIZE, frame};

    /// An input for a field of `cols` by `rows` cells where each band has the level `level`.
    fn input(cols: u32, rows: u32, level: f32) -> Input {
        let mut input = Input::from_bytes(&[0; INPUT_SIZE]);
        (input.cols, input.rows, input.bands, input.dt) = (cols, rows, 48, 1.0 / 60.0);
        input.flags = flag::PLAYING | flag::ITEM;
        (input.loudness, input.levels, input.peaks) = (level, [level; 64], [level; 64]);
        (input.elapsed, input.duration) = (60.0, 240.0);
        input.title.set("Paper Satellites");
        input.artist.set("Hollow Coast");
        input
    }

    /// An input where only the bands from the part `from` to the part `to` of the spectrum have the level `level`.
    fn bands(cols: u32, rows: u32, from: f32, to: f32, level: f32) -> Input {
        let mut input = input(cols, rows, 0.0);
        for band in (from * 48.0) as usize..(to * 48.0) as usize {
            (input.levels[band], input.peaks[band]) = (level, level);
        }
        input.loudness = input.levels[..48].iter().sum::<f32>() / 48.0;
        input
    }

    fn beat(input: &Input) -> Input {
        let mut beat = *input;
        beat.flags |= flag::BEAT;
        beat
    }

    /// The cells after `frames` frames of the same input.
    fn run(vis: &mut Relay, input: &Input, frames: usize) -> Vec<u8> {
        let mut cells = vec![0u8; (input.cols * input.rows) as usize];
        for _ in 0..frames {
            frame(vis, input, &[], &mut cells);
        }
        cells
    }

    fn count(cells: &[u8], inks: &[u8]) -> usize {
        cells.iter().filter(|c| inks.contains(c)).count()
    }

    /// The cells of the region from `(c0, r0)` to `(c1, r1)` of a field that is `cols` wide.
    fn region(
        cells: &[u8],
        cols: usize,
        (c0, r0, c1, r1): (usize, usize, usize, usize),
    ) -> Vec<u8> {
        (r0..r1)
            .flat_map(|r| cells[r * cols + c0..r * cols + c1].to_vec())
            .collect()
    }

    const RING: [u8; 3] = [ink::BLUE_DIM, ink::BLUE, ink::CYAN];
    /// The inks that a ring can give the cloud and the haze that it crosses.
    const HAZE: [u8; 2] = [ink::GROUND, ink::HOVER];
    const WINDOWS: [u8; 4] = [ink::YELLOW, ink::ORANGE, ink::CYAN, ink::MAGENTA];
    const DIM_WINDOWS: [u8; 4] = [
        ink::YELLOW_DIM,
        ink::ORANGE_DIM,
        ink::CYAN_DIM,
        ink::MAGENTA_DIM,
    ];

    fn hue() -> u8 {
        Relay::hue_of(seed_of(&input(240, 150, 0.0)))
    }

    #[test]
    fn a_tower_stands_in_the_middle_above_a_city_under_a_cloud_mass() {
        let cells = run(&mut Relay::new(), &input(240, 150, 0.0), 120);
        let tower = [hue(), ink::dim(hue()), ink::FG];
        // The tower is in the middle columns, from the top of the sky to the city.
        let middle = region(&cells, 240, (105, 20, 135, 130));
        assert!(count(&middle, &tower) > 250, "{}", count(&middle, &tower));
        let side = region(&cells, 240, (0, 20, 60, 110));
        assert!(count(&side, &tower) < 10);
        // The cloud fills the sky behind it, and the city has windows.
        let sky = region(&cells, 240, (40, 0, 200, 110));
        assert!(
            count(&sky, &[ink::BLUE, ink::BLUE_DIM]) > 2500,
            "{}",
            count(&sky, &[ink::BLUE, ink::BLUE_DIM])
        );
        let city = region(&cells, 240, (0, 115, 240, 150));
        assert!(
            count(&city, &DIM_WINDOWS) > 60,
            "{}",
            count(&city, &DIM_WINDOWS)
        );
    }

    /// The cells where a run with a beat differs from the same run with no beat, with their distance from the
    /// beacon. 2 plugins get the same input, and only the first gets the beat after 2 seconds. Then both get the
    /// same input for `after` frames.
    fn ring_cells(calm: &Input, after: usize) -> Vec<(u8, f32)> {
        let (mut a, mut b) = (Relay::new(), Relay::new());
        run(&mut a, calm, 120);
        run(&mut b, calm, 120);
        run(&mut a, &beat(calm), 1);
        run(&mut b, calm, 1);
        let (with, without) = (run(&mut a, calm, after), run(&mut b, calm, after));
        let cols = calm.cols as usize;
        let room = room(calm.cols, calm.rows);
        let (bx, by) = Geo::new(cols, calm.rows as usize, room).beacon();
        let place = |i: usize| ((i % cols) as f32 + 0.5 - bx, (i / cols) as f32 + 0.5 - by);
        with.iter()
            .zip(&without)
            .enumerate()
            .filter(|(_, (x, y))| x != y)
            .map(|(i, (x, _))| (*x, sqrt(place(i).0 * place(i).0 + place(i).1 * place(i).1)))
            .collect()
    }

    #[test]
    fn a_beat_flashes_the_beacon_and_sends_a_ring_that_grows_and_fades() {
        let calm = input(240, 150, 0.3);
        let mut vis = Relay::new();
        run(&mut vis, &calm, 120);
        let (bx, by) = Geo::new(240, 150, Room::Wide).beacon();
        let flash = run(&mut vis, &beat(&calm), 1);
        assert_eq!(flash[by as usize * 240 + bx as usize], ink::CREST);
        // The ring is at 2 places after half a second and after 1 second, and it is gone after 2.3 seconds.
        let mean = |cells: &[(u8, f32)]| {
            cells.iter().map(|c| c.1).sum::<f32>() / cells.len().max(1) as f32
        };
        let (half, one) = (ring_cells(&calm, 30), ring_cells(&calm, 60));
        let (a, b) = (mean(&half), mean(&one));
        assert!(
            half.len() > 100 && a > 20.0 && b > a + 20.0,
            "{} {a} {b}",
            half.len()
        );
        assert!(
            half.iter()
                .all(|c| RING.contains(&c.0) || HAZE.contains(&c.0))
        );
        assert!(ring_cells(&calm, 140).is_empty());
    }

    #[test]
    fn the_bass_of_a_beat_makes_its_ring_wider_and_brighter() {
        let ring = |level: f32| {
            let cells = ring_cells(&bands(240, 150, 0.0, 0.14, level), 20);
            (
                cells.len(),
                cells.iter().filter(|c| c.0 == ink::CYAN).count(),
            )
        };
        let (soft, hard) = (ring(0.15), ring(0.9));
        assert!(
            hard.0 > soft.0 * 2 && hard.1 > soft.1 + 100,
            "{soft:?} {hard:?}"
        );
    }

    #[test]
    fn the_bass_lights_the_cloud_fast_and_the_light_falls_slowly() {
        let glow = |cells: &[u8]| count(&region(cells, 240, (40, 0, 200, 110)), &DARK.cloud[1..]);
        let mut vis = Relay::new();
        let quiet = input(240, 150, 0.0);
        let dark = glow(&run(&mut vis, &quiet, 120));
        let lit_up = glow(&run(&mut vis, &bands(240, 150, 0.0, 0.14, 0.9), 6));
        assert!(lit_up > dark + 400, "{dark} {lit_up}");
        // A quarter of a second after the bass stops, the cloud still glows. After 2 seconds the glow is gone.
        let later = glow(&run(&mut vis, &quiet, 15));
        assert!(later * 2 > lit_up, "{lit_up} {later}");
        let gone = glow(&run(&mut vis, &quiet, 105));
        assert!(gone < dark + 50, "{dark} {gone}");
    }

    #[test]
    fn the_mids_light_the_tower_from_the_foot_upward() {
        let hue = hue();
        // The highest row of the lit tower.
        let reach = |input: &Input| {
            let cells = run(&mut Relay::new(), input, 60);
            (0..150)
                .find(|r| cells[r * 240 + 105..r * 240 + 135].contains(&hue))
                .unwrap_or(150)
        };
        let (low, high) = (
            reach(&bands(240, 150, 0.14, 0.5, 0.25)),
            reach(&bands(240, 150, 0.14, 0.5, 0.6)),
        );
        let geo = Geo::new(240, 150, Room::Wide);
        assert!(
            low < 150 && low as f32 > geo.base - 0.5 * geo.height,
            "{low}"
        );
        assert!(high + 20 < low, "{low} {high}");
        // The bass alone does not light the tower.
        assert_eq!(reach(&bands(240, 150, 0.0, 0.14, 1.0)), 150);
    }

    #[test]
    fn the_treble_makes_the_windows_twinkle() {
        let city = |cells: &[u8]| region(cells, 240, (0, 112, 240, 150));
        let mut vis = Relay::new();
        let quiet = city(&run(&mut vis, &input(240, 150, 0.0), 120));
        assert_eq!(count(&quiet, &WINDOWS), 0);
        let treble = bands(240, 150, 0.5, 1.0, 0.8);
        let a = city(&run(&mut vis, &treble, 60));
        let b = city(&run(&mut vis, &treble, 6));
        assert!(count(&a, &WINDOWS) > 15, "{}", count(&a, &WINDOWS));
        let changed = a.iter().zip(&b).filter(|(x, y)| x != y).count();
        assert!(changed > 5, "{changed}");
    }

    #[test]
    fn each_item_has_its_own_city() {
        let first = input(240, 150, 0.0);
        let cells = run(&mut Relay::new(), &first, 120);
        let mut second = first;
        second.title.set("Undertow");
        let other = run(&mut Relay::new(), &second, 120);
        let city = |cells: &[u8]| region(cells, 240, (0, 100, 240, 150));
        assert_ne!(city(&cells), city(&other));
    }

    #[test]
    fn a_new_item_switches_the_lights_off_and_the_next_lights_come_on() {
        let first = input(240, 150, 0.0);
        let mut vis = Relay::new();
        let lights = |cells: &[u8]| count(&region(cells, 240, (0, 112, 240, 150)), &DIM_WINDOWS);
        let before = lights(&run(&mut vis, &first, 120));
        let mut second = first;
        second.title.set("Undertow");
        let dark = lights(&run(&mut vis, &second, 28));
        let after = lights(&run(&mut vis, &second, 150));
        assert!(
            dark * 4 < before && after * 2 > before,
            "{before} {dark} {after}"
        );
    }

    #[test]
    fn with_no_music_the_beacon_blinks_and_the_clouds_drift() {
        let quiet = input(240, 150, 0.0);
        let mut vis = Relay::new();
        let (bx, by) = Geo::new(240, 150, Room::Wide).beacon();
        let at = by as usize * 240 + bx as usize;
        let sky = |c: &[u8]| region(c, 240, (40, 0, 200, 100));
        let first = run(&mut vis, &quiet, 1);
        let mut on = usize::from(first[at] == ink::RED);
        let mut last = first.clone();
        for _ in 1..240 {
            last = run(&mut vis, &quiet, 1);
            on += usize::from(last[at] == ink::RED);
        }
        // 2 blinks of 0.3 second in 4 seconds, and no flash.
        assert!((30..=40).contains(&on), "{on}");
        assert_eq!(vis.flashes, 0);
        // The clouds moved in 4 seconds.
        let moved = sky(&first)
            .iter()
            .zip(sky(&last))
            .filter(|(a, b)| **a != *b)
            .count();
        assert!(moved > 200, "{moved}");
    }

    #[test]
    fn two_flashes_are_a_third_of_a_second_apart_or_more() {
        let calm = input(240, 150, 0.6);
        let mut vis = Relay::new();
        // A beat in each frame for 2 seconds.
        run(&mut vis, &beat(&calm), 120);
        assert_eq!(vis.flashes, 6);
    }

    #[test]
    fn a_flash_changes_less_than_a_quarter_of_the_field() {
        for (cols, rows) in [(240, 150), (190, 96), (140, 150), (120, 80), (427, 240)] {
            let loud = input(cols, rows, 1.0);
            let mut vis = Relay::new();
            let before = run(&mut vis, &loud, 60);
            let after = run(&mut vis, &beat(&loud), 1);
            let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
            assert!(
                changed * 4 < (cols * rows) as usize,
                "{cols} by {rows}: {changed}"
            );
        }
    }

    #[test]
    fn a_still_frame_shows_the_picture_and_does_not_move() {
        let mut still = input(240, 150, 0.0);
        still.flags |= flag::STILL;
        (still.dt, still.bands) = (0.0, 0);
        let mut vis = Relay::new();
        let cells = run(&mut vis, &still, 1);
        assert!(
            count(&cells, &[ink::CYAN]) > 100,
            "{}",
            count(&cells, &[ink::CYAN])
        );
        assert!(count(&cells, &[vis.hue]) > 100);
        assert_eq!(cells, run(&mut vis, &still, 1));
    }

    #[test]
    fn a_light_theme_has_a_flash_in_a_hue() {
        let mut calm = input(240, 150, 0.3);
        calm.flags |= flag::LIGHT;
        let mut vis = Relay::new();
        run(&mut vis, &calm, 60);
        let (bx, by) = Geo::new(240, 150, Room::Wide).beacon();
        let flash = run(&mut vis, &beat(&calm), 1);
        assert_eq!(flash[by as usize * 240 + bx as usize], ink::ORANGE);
    }

    #[test]
    fn each_room_has_its_layout() {
        let layout = |cols: u32, rows: u32| Relay::new().layout(&input(cols, rows, 0.5));
        let wide = layout(240, 150);
        assert_eq!(wide.slot, [7, 7, 9, 9, 9, 1, 0, 0]);
        assert_eq!((wide.cover, wide.flags), (COVER, Layout::CALM));
        assert_eq!(layout(140, 150).slot[..5], [0, 8, 8, 8, 8]);
        assert_eq!(layout(OWN_COLS - 1, 90), Layout::standard());
        assert_eq!(layout(60, 150), Layout::standard());
    }

    #[test]
    fn a_very_small_field_and_a_very_large_field_draw() {
        for (cols, rows) in [
            (1, 1),
            (3, 40),
            (12, 8),
            (9, 9),
            (1024, 1024),
            (1024, 9),
            (40, 1024),
        ] {
            let mut input = input(cols, rows, 0.8);
            input.flags |= flag::BEAT;
            let cells = run(&mut Relay::new(), &input, 3);
            assert!(
                cells.iter().all(|c| usize::from(*c) < ink::COUNT),
                "{cols} by {rows}"
            );
        }
    }
}
