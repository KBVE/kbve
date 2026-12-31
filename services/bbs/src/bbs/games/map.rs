use crate::bbs::render::{Ink, Screen, Term, truncate, wrap_lines};

/// What a single map cell shows. Front ends decide the glyph; the caller
/// decides which cells exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Unknown,
    Discovered,
    Visited,
    Cleared,
    Current,
    Boss,
    Shop,
    Shrine,
    Exit,
}

/// Which way a corridor leaves a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Links {
    pub north: bool,
    pub south: bool,
    pub east: bool,
    pub west: bool,
}

impl Links {
    pub const NONE: Links = Links {
        north: false,
        south: false,
        east: false,
        west: false,
    };
}

/// A rectangular slice of the dungeon ready to draw.
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<(Cell, Links)>,
}

impl Grid {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![(Cell::Unknown, Links::NONE); width * height],
        }
    }

    pub fn set(&mut self, x: usize, y: usize, cell: Cell, links: Links) {
        if x < self.width && y < self.height {
            let i = y * self.width + x;
            self.cells[i] = (cell, links);
        }
    }

    fn at(&self, x: usize, y: usize) -> (Cell, Links) {
        if x >= self.width || y >= self.height {
            return (Cell::Unknown, Links::NONE);
        }
        self.cells
            .get(y * self.width + x)
            .copied()
            .unwrap_or((Cell::Unknown, Links::NONE))
    }

    /// A corridor is drawn when either end knows about it: an unmapped room
    /// has no exits of its own yet, but the walked room beside it does.
    fn east_of(&self, x: usize, y: usize) -> bool {
        self.at(x, y).1.east || self.at(x + 1, y).1.west
    }

    fn south_of(&self, x: usize, y: usize) -> bool {
        self.at(x, y).1.south || self.at(x, y + 1).1.north
    }
}

fn ascii_glyph(cell: Cell) -> char {
    match cell {
        Cell::Unknown => ' ',
        Cell::Discovered => '?',
        Cell::Visited => '.',
        Cell::Cleared => ' ',
        Cell::Current => '@',
        Cell::Boss => 'B',
        Cell::Shop => '$',
        Cell::Shrine => '+',
        Cell::Exit => '>',
    }
}

/// PETSCII screen codes for the same cells, using the C64 graphics set:
/// filled/hollow circles and shifted letters that render upright.
fn petscii_byte(cell: Cell) -> u8 {
    match cell {
        Cell::Unknown => 0x20,
        Cell::Discovered => 0xD7,
        Cell::Visited => 0x2E,
        Cell::Cleared => 0xDB,
        Cell::Current => 0xD1,
        Cell::Boss => b'B' + 0x80,
        Cell::Shop => b'$',
        Cell::Shrine => 0xDB,
        Cell::Exit => b'>',
    }
}

fn ink_for(cell: Cell) -> Ink {
    match cell {
        Cell::Current => Ink::Prompt,
        Cell::Boss => Ink::Warn,
        Cell::Shop | Cell::Shrine => Ink::Accent,
        Cell::Exit => Ink::Accent,
        Cell::Cleared => Ink::Body,
        Cell::Visited => Ink::Dim,
        Cell::Discovered | Cell::Unknown => Ink::Dim,
    }
}

fn cell_width(term: Term) -> usize {
    match term {
        Term::Petscii => 2,
        Term::Ansi => 5,
    }
}

/// The room under the caller, for the panel beside the map.
pub struct Here {
    pub name: String,
    pub kind: &'static str,
    pub exits: String,
    pub cleared: bool,
}

const PANEL_WIDTH: usize = 24;
const GUTTER: &str = " | ";
/// Below this a panel beside the map would cost it most of its columns.
const PANEL_MIN: usize = 72;
/// Banner and the blank under it, the rules and Back row around the map, and
/// the blank plus prompt line. The status strip is counted by the caller.
const CHROME_ROWS: usize = 9;

fn wide(screen: &Screen) -> bool {
    screen.term == Term::Ansi && screen.width >= PANEL_MIN
}

/// How many cells either side of the caller fit: across from the width left
/// once the panel is placed, down from the height left once the chrome and
/// any legend below are. A window that does not fit scrolls the banner away.
pub fn spans(screen: &Screen, status_rows: usize, max_span: i16) -> (i16, i16) {
    let mut cols = screen.width.saturating_sub(2);
    let mut rows = screen
        .height_hint()
        .saturating_sub(CHROME_ROWS + status_rows);
    if wide(screen) {
        cols = cols.saturating_sub(PANEL_WIDTH + GUTTER.len());
    } else {
        rows = rows.saturating_sub(legend_rows(screen) + 1);
    }
    let across = (cols / cell_width(screen.term)).max(1);
    let sx = (((across - 1) / 2) as i16).clamp(1, max_span + 2);
    let sy = ((rows.saturating_sub(1) / 4) as i16).clamp(1, max_span);
    (sx, sy)
}

type Run = (Ink, String);

fn box_for(cell: Cell) -> String {
    match cell {
        Cell::Unknown => "   ".to_string(),
        Cell::Discovered => " ? ".to_string(),
        _ => format!("[{}]", ascii_glyph(cell)),
    }
}

/// The grid as coloured runs, one entry per terminal row.
fn ansi_rows(grid: &Grid) -> Vec<Vec<Run>> {
    let mut rows = Vec::new();
    for y in 0..grid.height {
        let mut row: Vec<Run> = vec![(Ink::Body, " ".to_string())];
        for x in 0..grid.width {
            let (cell, _) = grid.at(x, y);
            row.push((ink_for(cell), box_for(cell)));
            let east = if grid.east_of(x, y) { "--" } else { "  " };
            row.push((Ink::Dim, east.to_string()));
        }
        rows.push(row);
        if y + 1 < grid.height {
            let mut under: Vec<Run> = vec![(Ink::Body, " ".to_string())];
            for x in 0..grid.width {
                let south = if grid.south_of(x, y) {
                    " |   "
                } else {
                    "     "
                };
                under.push((Ink::Dim, south.to_string()));
            }
            rows.push(under);
        }
    }
    rows
}

fn panel_rows(here: &Here) -> Vec<Run> {
    let room = PANEL_WIDTH - 1;
    let mut out: Vec<Run> = vec![(Ink::Accent, "HERE".to_string())];
    for line in wrap_lines(&here.name, room).into_iter().take(2) {
        out.push((Ink::Body, line));
    }
    out.push((Ink::Dim, here.kind.to_string()));
    out.push((Ink::Body, truncate(&format!("exits  {}", here.exits), room)));
    out.push(if here.cleared {
        (Ink::Prompt, "cleared".to_string())
    } else {
        (Ink::Warn, "not cleared".to_string())
    });
    out.push((Ink::Body, String::new()));
    out.push((Ink::Accent, "LEGEND".to_string()));
    for pair in LEGEND.chunks(2) {
        let text = pair
            .iter()
            .map(|(cell, label)| format!("{} {label:<8}", box_for(*cell)))
            .collect::<String>();
        out.push((Ink::Dim, text.trim_end().to_string()));
    }
    out
}

const LEGEND: &[(Cell, &str)] = &[
    (Cell::Current, "you"),
    (Cell::Boss, "boss"),
    (Cell::Shop, "shop"),
    (Cell::Shrine, "rest"),
    (Cell::Exit, "city"),
    (Cell::Visited, "seen"),
    (Cell::Cleared, "cleared"),
    (Cell::Discovered, "unmapped"),
];

/// The map screen: the grid with the panel beside it where there is room,
/// otherwise the grid with the legend under it.
pub fn draw_view(screen: &mut Screen, grid: &Grid, here: &Here) {
    if !wide(screen) {
        draw(screen, grid);
        screen.nl();
        legend(screen);
        return;
    }
    let map = ansi_rows(grid);
    let map_width = 1 + grid.width * cell_width(Term::Ansi);
    let panel = panel_rows(here);
    for i in 0..map.len().max(panel.len()) {
        let mut used = 0;
        if let Some(row) = map.get(i) {
            for (ink, text) in row {
                screen.ink(*ink).text(text);
                used += text.len();
            }
        }
        screen
            .text(&" ".repeat(map_width.saturating_sub(used)))
            .ink(Ink::Dim)
            .text(GUTTER);
        if let Some((ink, text)) = panel.get(i) {
            screen.ink(*ink).text(text);
        }
        screen.reset().nl();
    }
}

/// Draw the grid. ANSI gets boxed rooms with corridor runs between them;
/// PETSCII keeps one cell per two columns so the map stays inside 40.
pub fn draw(screen: &mut Screen, grid: &Grid) {
    if screen.term == Term::Ansi {
        for row in ansi_rows(grid) {
            for (ink, text) in row {
                screen.ink(ink).text(&text);
            }
            screen.reset().nl();
        }
        return;
    }
    for y in 0..grid.height {
        screen.text(" ");
        for x in 0..grid.width {
            let (cell, _) = grid.at(x, y);
            screen.ink(ink_for(cell));
            screen.raw(&[petscii_byte(cell)]);
            screen.raw(&[if grid.east_of(x, y) { 0xC0 } else { 0x20 }]);
        }
        screen.reset().nl();

        if y + 1 < grid.height {
            screen.text(" ");
            for x in 0..grid.width {
                screen.ink(Ink::Dim);
                screen.raw(&[if grid.south_of(x, y) { 0xDD } else { 0x20 }, 0x20]);
            }
            screen.reset().nl();
        }
    }
}

fn legend_entry(cell: Cell, term: Term) -> usize {
    let label = LEGEND
        .iter()
        .find(|(c, _)| *c == cell)
        .map_or("", |(_, l)| l);
    match term {
        Term::Petscii => label.len() + 3,
        Term::Ansi => label.len() + 5,
    }
}

fn legend_rows(screen: &Screen) -> usize {
    let mut rows = 1;
    let mut used = 0;
    for (cell, _) in LEGEND {
        let entry = legend_entry(*cell, screen.term);
        if used > 0 && used + entry > screen.width {
            rows += 1;
            used = 0;
        }
        used += entry;
    }
    rows
}

/// Glyph key, wrapped to the terminal so 40 columns gets two lines rather
/// than a broken one.
pub fn legend(screen: &mut Screen) {
    let mut used = 0usize;
    for (cell, label) in LEGEND {
        let entry = legend_entry(*cell, screen.term);
        if used > 0 && used + entry > screen.width {
            screen.nl();
            used = 0;
        }
        screen.ink(ink_for(*cell));
        match screen.term {
            Term::Petscii => {
                screen.raw(&[petscii_byte(*cell)]);
                screen.ink(Ink::Dim).text(&format!("={label} "));
            }
            Term::Ansi => {
                screen.text(&box_for(*cell));
                screen.ink(Ink::Dim).text(&format!(" {label} "));
            }
        }
        used += entry;
    }
    screen.reset().nl();
}
