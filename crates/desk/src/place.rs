//! Which icon is where: columns and rows, kept in a file, and taken over from Explorer the first time.
use smooth_platform::util;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

pub type Cell = (i32, i32);
pub type Places = HashMap<String, Cell>;

fn file() -> PathBuf {
    util::data_dir().join("desktop.txt")
}
/// And whether they are Explorer's, whose cells may have another size.
pub fn load() -> (Places, bool) {
    match std::fs::read_to_string(file()) {
        Ok(s) => (parse(&s), false),
        Err(_) => (util::reg_bytes(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\Shell\Bags\1\Desktop", "IconLayouts").and_then(|b| explorers(&b)).unwrap_or_default(), true),
    }
}
/// Take places over to a grid with more columns: what was on the right stays on the right.
pub fn spread(p: &mut Places, cols: i32) {
    let had = p.values().map(|c| c.0 + 1).max().unwrap_or(cols);
    for c in p.values_mut().filter(|c| c.0 * 2 >= had && had < cols) {
        c.0 += cols - had;
    }
}
pub fn save(p: &Places) {
    let mut lines: Vec<String> = p.iter().map(|(n, (c, r))| format!("{c}\t{r}\t{n}\n")).collect();
    lines.sort();
    let (to, new) = (file(), file().with_extension("new"));
    let _ = std::fs::create_dir_all(util::data_dir());
    // Never half a file, whatever happens.
    let _ = std::fs::write(&new, lines.concat()).and_then(|_| std::fs::rename(&new, to));
}
fn parse(s: &str) -> Places {
    let line = |l: &str| {
        let mut p = l.splitn(3, '\t');
        let cell = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
        Some((p.next()?.to_string(), cell))
    };
    s.lines().filter_map(line).collect()
}

/// What Explorer has saved: all names, then for the last used screen size the column and row of each.
fn explorers(b: &[u8]) -> Option<Places> {
    let int = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
    let float = |at: usize| Some(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let mut names = vec![];
    let mut at = 32;
    for _ in 0..int(24)? {
        let end = at + 8 + int(at)? * 2;
        let name: Vec<u16> = b.get(at + 8..end)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        // Behind the name come a mark that no name can have and some flags.
        names.push(util::text(&name).split('>').next()?.to_string());
        at = end;
    }
    let mut out = Places::new();
    for i in 0..int(at + 52)? {
        let e = at + 58 + i * 10;
        let name = names.get(int(e)? & 0xFFFF)?;
        out.insert(name.clone(), (float(e + 2)? as i32, float(e + 6)? as i32));
    }
    Some(out)
}

fn all((cols, rows): Cell) -> impl Iterator<Item = Cell> {
    (0..cols).flat_map(move |c| (0..rows).map(move |r| (c, r)))
}
/// The free cell next to another one. More icons than cells: the rest share the last one.
fn free(taken: &HashSet<Cell>, grid: Cell, near: Cell) -> Cell {
    let far = |c: &Cell| (c.0 - near.0).pow(2) + (c.1 - near.1).pow(2);
    all(grid).filter(|c| !taken.contains(c)).min_by_key(far).unwrap_or((grid.0 - 1, grid.1 - 1))
}

/// A cell for each name: the one it had, if that is there and free, or else the first free one, for new names the one
/// next to `near`. `places` is only added to, so that all come back to their cells after a while on a smaller screen.
pub fn arrange(names: &[String], places: &mut Places, grid: Cell, near: Option<Cell>) -> Vec<Cell> {
    let mut taken = HashSet::new();
    let had = |n: &String| places.get(n).copied().filter(|c| (0..grid.0).contains(&c.0) && (0..grid.1).contains(&c.1) && taken.insert(*c));
    let mut out: Vec<Option<Cell>> = names.iter().map(had).collect();
    for (n, o) in names.iter().zip(&mut out).filter(|(_, o)| o.is_none()) {
        let new = !places.contains_key(n);
        let cell = match near.filter(|_| new) {
            Some(near) => free(&taken, grid, near),
            None => all(grid).find(|c| !taken.contains(c)).unwrap_or((grid.0 - 1, grid.1 - 1)),
        };
        taken.insert(cell);
        if new {
            places.insert(n.clone(), cell);
        }
        *o = Some(cell);
    }
    out.into_iter().flatten().collect()
}

/// Move some of the icons. Those in the way go to the next free cell.
pub fn shift(cells: &[Cell], which: &[usize], by: Cell, grid: Cell) -> Vec<Cell> {
    let mut out = cells.to_vec();
    let mut taken = HashSet::new();
    for i in which {
        let to = ((cells[*i].0 + by.0).clamp(0, grid.0 - 1), (cells[*i].1 + by.1).clamp(0, grid.1 - 1));
        out[*i] = if taken.contains(&to) { free(&taken, grid, to) } else { to };
        taken.insert(out[*i]);
    }
    let (away, stay): (Vec<usize>, Vec<usize>) = (0..cells.len()).filter(|i| !which.contains(i)).partition(|i| taken.contains(&cells[*i]));
    taken.extend(stay.iter().map(|i| cells[*i]));
    for i in away {
        out[i] = free(&taken, grid, cells[i]);
        taken.insert(out[i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn icons_keep_their_cells() {
        let mut p = Places::from([("a".into(), (3, 1)), ("far".into(), (9, 9))]);
        assert_eq!(arrange(&names(&["a", "far", "new"]), &mut p, (4, 2), Some((3, 1))), [(3, 1), (0, 0), (2, 1)]);
        assert_eq!(p["far"], (9, 9), "comes back on the larger screen");
        assert_eq!(p["new"], (2, 1));
        assert_eq!(arrange(&names(&["x", "y", "z"]), &mut Places::new(), (1, 2), None), [(0, 0), (0, 1), (0, 1)]);
    }

    #[test]
    fn moved_icons_push_others_aside() {
        let c = [(0, 0), (0, 1), (2, 0)];
        assert_eq!(shift(&c, &[0], (1, 0), (3, 2)), [(1, 0), (0, 1), (2, 0)]);
        assert_eq!(shift(&c, &[0, 1], (2, 0), (3, 2)), [(2, 0), (2, 1), (1, 0)], "together, and the one there makes room");
        assert_eq!(shift(&c, &[0, 1], (0, 5), (3, 2)), [(0, 1), (0, 0), (2, 0)], "not off the screen, nor on top of each other");
    }

    #[test]
    fn a_finer_grid_keeps_both_sides() {
        let mut p = Places::from([("left".into(), (1, 2)), ("right".into(), (9, 0))]);
        spread(&mut p, 15);
        assert_eq!((p["left"], p["right"]), ((1, 2), (14, 0)));
        spread(&mut p, 10);
        assert_eq!(p["right"], (14, 0), "not on a smaller one, where it may come back from");
    }
    #[test]
    fn places_survive_the_file() {
        let p = parse("1\t2\tA b.lnk\nbroken\n3\t4\t::{645FF040}\n");
        assert_eq!((p.len(), p["A b.lnk"], p["::{645FF040}"]), (2, (1, 2), (3, 4)));
    }

    #[test]
    fn explorers_layout_is_understood() {
        let mut b = vec![0u8; 24];
        b.extend(2u64.to_le_bytes());
        for n in ["a.lnk>  \0", "::{1}>\\ \0"] {
            let n: Vec<u16> = n.encode_utf16().collect();
            b.extend((n.len() as u64).to_le_bytes());
            b.extend(n.iter().flat_map(|c| c.to_le_bytes()));
        }
        b.extend([0; 52]);
        b.extend(2u32.to_le_bytes().into_iter().chain([0, 0]));
        for (i, c, r) in [(1u16, 4f32, 5f32), (0, 0.0, 2.0)] {
            b.extend(i.to_le_bytes().into_iter().chain(c.to_le_bytes()).chain(r.to_le_bytes()));
        }
        assert_eq!(explorers(&b), Some(Places::from([("::{1}".into(), (4, 5)), ("a.lnk".into(), (0, 2))])));
        assert_eq!(explorers(&b[..b.len() - 1]), None);
    }
}
