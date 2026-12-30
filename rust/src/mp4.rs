//! Swaps the first video frames of an MP4 file for others without copying the rest of the file.

use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

type Result<T> = std::result::Result<T, String>;

fn io<T>(result: std::io::Result<T>) -> Result<T> {
    result.map_err(|e| e.to_string())
}

fn number(data: &[u8], at: usize) -> Result<u32> {
    let bytes = data.get(at..at + 4).ok_or("Unexpected end of an MP4 table")?;
    Ok(u32::from_be_bytes(bytes.try_into().unwrap()))
}

/// The entries of a table that starts at `at`, each with `N` numbers.
fn entries<const N: usize>(data: &[u8], at: usize, count: u32) -> Result<Vec<[u32; N]>> {
    let bytes = data.get(at..at + count as usize * N * 4).ok_or("Unexpected end of an MP4 table")?;
    let read = |entry: &[u8]| std::array::from_fn(|i| u32::from_be_bytes(entry[i * 4..i * 4 + 4].try_into().unwrap()));
    Ok(bytes.chunks_exact(N * 4).map(read).collect())
}

struct Atom {
    kind: [u8; 4],
    /// Empty when the atom holds other atoms.
    data: Vec<u8>,
    atoms: Vec<Atom>,
}

impl Atom {
    fn parse(mut data: &[u8]) -> Result<Vec<Atom>> {
        let mut atoms = Vec::new();
        while !data.is_empty() {
            let size = number(data, 0)? as usize;
            if size < 8 || size > data.len() {
                return Err("Unexpected MP4 layout".into());
            }
            let kind = data[4..8].try_into().unwrap();
            let body = &data[8..size];
            atoms.push(if [b"moov", b"trak", b"mdia", b"minf", b"stbl"].contains(&&kind) {
                Atom { kind, data: Vec::new(), atoms: Atom::parse(body)? }
            } else {
                Atom { kind, data: body.to_vec(), atoms: Vec::new() }
            });
            data = &data[size..];
        }
        Ok(atoms)
    }

    fn write(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend([0; 4]);
        out.extend(self.kind);
        out.extend(&self.data);
        self.atoms.iter().for_each(|atom| atom.write(out));
        let size = (out.len() - start) as u32;
        out[start..start + 4].copy_from_slice(&size.to_be_bytes());
    }

    fn find(&mut self, path: &[&[u8; 4]]) -> Result<&mut Atom> {
        let Some((first, rest)) = path.split_first() else { return Ok(self) };
        let name = String::from_utf8_lossy(*first).into_owned();
        self.atoms.iter_mut().find(|a| a.kind == **first).ok_or(format!("No {name} in the file"))?.find(rest)
    }

    fn table(&mut self, name: &[u8; 4]) -> Result<&mut Vec<u8>> {
        Ok(&mut self.find(&[b"mdia", b"minf", b"stbl", name])?.data)
    }

    fn video(&mut self) -> Result<&mut Atom> {
        let is_video =
            |a: &mut Atom| a.find(&[b"mdia", b"hdlr"]).is_ok_and(|h| h.data.get(8..12) == Some(b"vide".as_slice()));
        self.atoms.iter_mut().find_map(|a| is_video(a).then_some(a)).ok_or("No video in the file".into())
    }
}

/// Position and content of the index of a file.
fn index(file: &mut File) -> Result<(u64, Atom)> {
    let end = io(file.metadata())?.len();
    let mut at = 0;
    while at + 16 <= end {
        let mut head = [0; 16];
        io(file.seek(SeekFrom::Start(at)).and_then(|_| file.read_exact(&mut head)))?;
        let size = match number(&head, 0)? {
            0 => end - at,
            1 => u64::from_be_bytes(head[8..].try_into().unwrap()),
            size => size as u64,
        };
        if size < 8 || size > end - at {
            break;
        }
        if &head[4..8] == b"moov" {
            let mut data = vec![0; size as usize];
            io(file.seek(SeekFrom::Start(at)).and_then(|_| file.read_exact(&mut data)))?;
            return Ok((at, Atom::parse(&data)?.remove(0)));
        }
        at += size;
    }
    Err("No index in the file".into())
}

/// The sample tables of a track, with one value per frame.
struct Frames {
    offsets: Vec<u64>,
    sizes: Vec<u32>,
    durations: Vec<u32>,
    /// Numbers of the key frames, counted from 1.
    keys: Vec<u32>,
}

impl Frames {
    fn read(track: &mut Atom) -> Result<Frames> {
        if track.table(b"ctts").is_ok() {
            return Err("Reordered frames are not supported".into());
        }
        let data = track.table(b"stsz")?;
        let (same, count) = (number(data, 4)?, number(data, 8)?);
        let sizes = if same > 0 {
            vec![same; count as usize]
        } else {
            entries::<1>(data, 12, count)?.into_iter().map(|[size]| size).collect()
        };
        let chunks: Vec<u64> = if let Ok(data) = track.table(b"co64") {
            entries::<2>(data, 8, number(data, 4)?)?.into_iter().map(|[h, l]| (h as u64) << 32 | l as u64).collect()
        } else {
            let data = track.table(b"stco")?;
            entries::<1>(data, 8, number(data, 4)?)?.into_iter().map(|[at]| at as u64).collect()
        };
        let data = track.table(b"stsc")?;
        let runs = entries::<3>(data, 8, number(data, 4)?)?;
        let mut offsets = Vec::with_capacity(sizes.len());
        let mut run = 0;
        for (i, &chunk) in chunks.iter().enumerate() {
            while runs.get(run + 1).is_some_and(|next| next[0] as usize <= i + 1) {
                run += 1;
            }
            let mut at = chunk;
            for _ in 0..runs.get(run).ok_or("No frames in the file")?[1] {
                let Some(&size) = sizes.get(offsets.len()) else { break };
                offsets.push(at);
                at += size as u64;
            }
        }
        let data = track.table(b"stts")?;
        let durations: Vec<u32> = entries::<2>(data, 8, number(data, 4)?)?
            .into_iter()
            .flat_map(|[count, duration]| std::iter::repeat_n(duration, count as usize))
            .collect();
        let data = track.table(b"stss")?;
        let keys = entries::<1>(data, 8, number(data, 4)?)?.into_iter().map(|[key]| key).collect();
        if offsets.len() != sizes.len() || durations.len() != sizes.len() {
            return Err("The tables of the file do not match".into());
        }
        Ok(Frames { offsets, sizes, durations, keys })
    }

    fn write(&self, track: &mut Atom) -> Result<()> {
        let table = |count: usize, values: &mut dyn Iterator<Item = u32>| {
            let mut data = vec![0; 4];
            data.extend((count as u32).to_be_bytes());
            values.for_each(|v| data.extend(v.to_be_bytes()));
            data
        };
        let count = self.sizes.len();
        let mut sizes = table(0, &mut std::iter::empty());
        sizes.extend(table(count, &mut self.sizes.iter().copied()).split_off(4));
        *track.table(b"stsz")? = sizes;
        let runs: Vec<&[u32]> = self.durations.chunk_by(|a, b| a == b).collect();
        *track.table(b"stts")? = table(runs.len(), &mut runs.iter().flat_map(|run| [run.len() as u32, run[0]]));
        *track.table(b"stss")? = table(self.keys.len(), &mut self.keys.iter().copied());
        // One frame per chunk
        *track.table(b"stsc")? = table(1, &mut [1, 1, 1].into_iter());
        let stbl = track.find(&[b"mdia", b"minf", b"stbl"])?;
        stbl.atoms.retain(|a| &a.kind != b"stco" && &a.kind != b"co64");
        let data = table(count, &mut self.offsets.iter().flat_map(|&at| [(at >> 32) as u32, at as u32]));
        stbl.atoms.push(Atom { kind: *b"co64", data, atoms: Vec::new() });
        Ok(())
    }
}

/// Shows the video of `start` instead of the first `cut` frames. The rest of the video and the sound stay in place.
/// New data only goes to the end of the file, and the new index takes over last. After an error the file is unchanged.
pub fn replace_start(path: &Path, start: &Path, cut: usize) -> Result<()> {
    let mut file = io(OpenOptions::new().read(true).write(true).open(path))?;
    let length = io(file.metadata())?.len();
    append(&mut file, length, start, cut).inspect_err(|_| {
        let _ = file.set_len(length);
    })
}

fn append(file: &mut File, length: u64, start: &Path, cut: usize) -> Result<()> {
    let (old_index, mut moov) = index(file)?;
    let mut source = io(File::open(start))?;
    let (_, mut start_moov) = index(&mut source)?;
    let (track, start_track) = (moov.video()?, start_moov.video()?);
    let old = Frames::read(track)?;
    let mut new = Frames::read(start_track)?;

    // The scale of the times is behind two dates, which are longer in version 1.
    let scale = |track: &mut Atom| {
        let data = &track.find(&[b"mdia", b"mdhd"])?.data;
        number(data, if data.first() == Some(&1) { 20 } else { 12 })
    };
    let same_scale = scale(track)? == scale(start_track)?;
    let span: u64 = old.durations.iter().take(cut).map(|&d| d as u64).sum();
    let count = new.sizes.len();
    let before_last: u64 = new.durations.iter().take(count.saturating_sub(1)).map(|&d| d as u64).sum();
    if !same_scale || count == 0 || cut >= old.sizes.len() || before_last >= span {
        return Err("The two parts do not fit together".into());
    }
    new.durations[count - 1] = (span - before_last) as u32;

    let bytes: u64 = new.sizes.iter().map(|&size| size as u64).sum();
    io(file.seek(SeekFrom::Start(length)))?;
    let mut out = BufWriter::with_capacity(1 << 18, &mut *file);
    io(out.write_all(&[&[0, 0, 0, 1], b"mdat".as_slice(), &(bytes + 16).to_be_bytes()].concat()))?;
    io(source.rewind())?;
    let mut reader = BufReader::with_capacity(1 << 18, source);
    let (mut from, mut to) = (0, length + 16);
    for (offset, &size) in new.offsets.iter_mut().zip(&new.sizes) {
        io(reader.seek_relative(*offset as i64 - from as i64))?;
        if io(std::io::copy(&mut (&mut reader).take(size as u64), &mut out))? != size as u64 {
            return Err("The new start is incomplete".into());
        }
        from = *offset + size as u64;
        *offset = to;
        to += size as u64;
    }

    new.offsets.extend(&old.offsets[cut..]);
    new.sizes.extend(&old.sizes[cut..]);
    new.durations.extend(&old.durations[cut..]);
    new.keys.extend(old.keys.iter().filter(|&&key| key as usize > cut).map(|key| key - cut as u32 + count as u32));
    new.write(track)?;
    *track.table(b"stsd")? = start_track.table(b"stsd")?.clone();
    // The shown width and height are the last two numbers of the track header.
    let shown = start_track.find(&[b"tkhd"])?.data.clone();
    let header = &mut track.find(&[b"tkhd"])?.data;
    let (at, shown_at) = (header.len().saturating_sub(8), shown.len().saturating_sub(8));
    header.truncate(at);
    header.extend(&shown[shown_at..]);

    let mut data = Vec::new();
    moov.kind = *b"free";
    moov.write(&mut data);
    io(out.write_all(&data).and_then(|_| out.flush()))?;
    drop(out);
    io(file.sync_data())?;
    // From here on the file is good with either index.
    io(file.seek(SeekFrom::Start(to + 4)).and_then(|_| file.write_all(b"moov")))?;
    io(file.seek(SeekFrom::Start(old_index + 4)).and_then(|_| file.write_all(b"free")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes(), kind.as_slice(), body].concat()
    }

    fn table(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_be_bytes()).collect()
    }

    /// A file with one video track. The frames sit in chunks of two.
    fn file(name: &str, shown: u32, frames: &[&[u8]], durations: &[u32], keys: &[u32]) -> std::path::PathBuf {
        let count = frames.len() as u32;
        let sizes: Vec<u32> = [0, 0, count].into_iter().chain(frames.iter().map(|f| f.len() as u32)).collect();
        let (mut chunks, mut at) = (vec![0, count.div_ceil(2)], 16);
        for pair in frames.chunks(2) {
            chunks.push(at);
            at += pair.concat().len() as u32;
        }
        let times: Vec<u32> = [0, count].into_iter().chain(durations.iter().flat_map(|&d| [1, d])).collect();
        let keys: Vec<u32> = [0, keys.len() as u32].into_iter().chain(keys.iter().copied()).collect();
        let stbl = [
            atom(b"stsd", &shown.to_be_bytes()),
            atom(b"stts", &table(&times)),
            atom(b"stss", &table(&keys)),
            atom(b"stsz", &table(&sizes)),
            atom(b"stsc", &table(&[0, 1, 1, 2, 1])),
            atom(b"stco", &table(&chunks)),
        ]
        .concat();
        let minf = atom(b"minf", &atom(b"stbl", &stbl));
        let hdlr = atom(b"hdlr", &[[0; 8].as_slice(), b"vide"].concat());
        let mdia = atom(b"mdia", &[atom(b"mdhd", &table(&[0, 0, 0, 90_000, 0])), hdlr, minf].concat());
        let trak = atom(b"trak", &[atom(b"tkhd", &table(&[7, shown, shown])), mdia].concat());
        let data = [atom(b"free", b""), atom(b"mdat", &frames.concat()), atom(b"moov", &trak)].concat();
        let path = std::env::temp_dir().join(format!("{}-{name}.mp4", std::process::id()));
        fs::write(&path, data).unwrap();
        path
    }

    fn read(path: &Path) -> (Vec<Vec<u8>>, Vec<u32>, Vec<u32>, u32) {
        let data = fs::read(path).unwrap();
        let (_, mut moov) = index(&mut File::open(path).unwrap()).unwrap();
        let track = moov.video().unwrap();
        let shown = number(&track.find(&[b"tkhd"]).unwrap().data, 4).unwrap();
        assert_eq!(number(track.table(b"stsd").unwrap(), 0).unwrap(), shown);
        let frames = Frames::read(track).unwrap();
        let bytes = frames.offsets.iter().zip(&frames.sizes).map(|(&o, &s)| data[o as usize..][..s as usize].to_vec());
        (bytes.collect(), frames.durations, frames.keys, shown)
    }

    #[test]
    fn replaces_the_start() {
        let main = file("main", 9, &[b"aa", b"b", b"ccc", b"D", b"EE"], &[10, 20, 30, 40, 50], &[1, 4]);
        // One frame less than before. Its times still have to add up to the old ones.
        let start = file("start", 16, &[b"xxxx", b"y"], &[25, 1], &[1]);
        let frames = |list: &[&[u8]]| list.iter().map(|f| f.to_vec()).collect::<Vec<_>>();
        assert_eq!(read(&main), (frames(&[b"aa", b"b", b"ccc", b"D", b"EE"]), vec![10, 20, 30, 40, 50], vec![1, 4], 9));

        replace_start(&main, &start, 3).unwrap();
        assert_eq!(read(&main), (frames(&[b"xxxx", b"y", b"D", b"EE"]), vec![25, 35, 40, 50], vec![1, 3], 16));
        fs::remove_file(main).unwrap();
        fs::remove_file(start).unwrap();
    }

    #[test]
    fn leaves_the_file_alone_after_an_error() {
        let main = file("kept", 9, &[b"aa", b"b", b"ccc"], &[10, 20, 30], &[1]);
        let start = file("late", 16, &[b"xxxx", b"y"], &[500, 1], &[1]);
        let before = fs::read(&main).unwrap();
        assert!(replace_start(&main, &start, 2).is_err()); // longer than the part it replaces
        assert!(replace_start(&main, &start, 3).is_err()); // nothing left after it
        // A start whose last bytes are missing fails after data was already added.
        let short = file("short", 16, &[b"xxxx", b"y"], &[5, 1], &[1]);
        let mut data = fs::read(&short).unwrap();
        let at = data.windows(4).position(|w| w == b"stco").unwrap() + 12;
        data[at..at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        fs::write(&short, data).unwrap();
        assert!(replace_start(&main, &short, 2).is_err());
        assert_eq!(fs::read(&main).unwrap(), before);
        for path in [main, start, short] {
            fs::remove_file(path).unwrap();
        }
    }
}
