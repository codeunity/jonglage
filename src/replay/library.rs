//! Lightweight session cards. Read the capture clock, not the timestamp of a
//! subsequent copy, and leave the large packet stream for the selected take.
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use time::OffsetDateTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub(super) enum Kind {
    Video,
    Tracking,
    Auto,
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub date: String,
    pub time: String,
    pub title: String,
    pub kind: Kind,
    pub duration: Option<f64>,
    pub start: Option<i64>,
    pub estimated: bool,
}

pub(super) fn entries(paths: Vec<PathBuf>) -> Vec<Entry> {
    let mut list: Vec<_> = paths.into_iter().map(inspect).collect();
    list.sort_unstable_by(|a, b| {
        b.start
            .cmp(&a.start)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.path.cmp(&b.path))
    });
    // A user may keep both an original recording and a reprocessed take,
    // or two copies in different folders. Never hide either one.
    let mut copies = HashMap::new();
    for entry in &mut list {
        let n = copies
            .entry((entry.date.clone(), entry.time.clone(), entry.title.clone()))
            .or_insert(0);
        *n += 1;
        if *n > 1 {
            entry.title.push_str(&format!(" ({n})"));
        }
    }
    list
}

fn inspect(path: PathBuf) -> Entry {
    let filename = path.file_name().unwrap_or_default().to_string_lossy();
    let lower = filename.to_ascii_lowercase();
    let zip = lower.ends_with(".zip");
    let stem = if zip {
        &filename[..filename.len() - 4]
    } else if lower.ends_with(".tracking.jsonl") {
        &filename[..filename.len() - ".tracking.jsonl".len()]
    } else {
        &filename
    };
    let generated = stem
        .strip_prefix("auto-")
        .or_else(|| stem.strip_prefix("jonglage-"))
        .and_then(|s| {
            let (timestamp, suffix) = s.split_once('-').unwrap_or((s, ""));
            (timestamp.len() == 13 && suffix.bytes().all(|b| b.is_ascii_digit())).then_some(())?;
            timestamp.parse::<i64>().ok()
        });
    let mut kind = if zip {
        Kind::Video
    } else if stem.starts_with("auto-") && generated.is_some() {
        Kind::Auto
    } else {
        Kind::Tracking
    };
    let (at, duration) = measure(&path, zip, &mut kind).unwrap_or_default();
    let start = at.or(generated);
    let (date, time) = start
        .and_then(labels)
        .unwrap_or_else(|| ("Date unknown".into(), String::new()));
    let title = if generated.is_some() || stem.is_empty() {
        match kind {
            Kind::Auto => "Auto-save",
            Kind::Video => "Video session",
            Kind::Tracking => "Tracking",
        }
        .to_owned()
    } else {
        stem.replace('_', " ")
    };
    Entry {
        estimated: super::estimate::Plan::available(&path, at),
        path,
        date,
        time,
        title,
        kind,
        duration,
        start,
    }
}

fn measure(path: &Path, zip: bool, kind: &mut Kind) -> Option<(Option<i64>, Option<f64>)> {
    let file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if !zip {
        return Some(bookends(file, len));
    }
    let mut archive = zip::ZipArchive::new(file).ok()?;
    if !archive
        .file_names()
        .any(|name| name.to_ascii_lowercase().ends_with(".mp4"))
    {
        *kind = Kind::Tracking;
    }
    let index = archive
        .file_names()
        .position(|name| name.ends_with(".tracking.jsonl"))?;
    let log = archive.by_index_raw(index).ok()?;
    let size = log.size();
    if log.encrypted()
        || log.compression() != zip::CompressionMethod::Stored
        || log.compressed_size() != size
        || log.data_start().checked_add(size)? > len
    {
        return None;
    }
    drop(log);
    // The native recorder stores the log verbatim. This member-relative
    // reader cannot wander into the movie or a neighbouring file.
    Some(bookends(archive.by_index_seek(index).ok()?, size))
}

#[derive(Deserialize)]
struct Timestamp {
    at: f64,
}

fn timestamp(line: &[u8]) -> Option<f64> {
    let at = serde_json::from_slice::<Timestamp>(line).ok()?.at;
    (at >= 0. && at.is_finite()).then_some(at)
}

fn bookends(mut reader: impl Read + Seek, len: u64) -> (Option<i64>, Option<f64>) {
    const HEAD: u64 = 2048;
    const TAIL: u64 = 64 * 1024;
    let mut buf = Vec::new();
    if reader
        .by_ref()
        .take(len.min(HEAD))
        .read_to_end(&mut buf)
        .is_err()
    {
        return (None, None);
    }
    let Some(start) = buf.split(|&b| b == b'\n').find_map(timestamp) else {
        return (None, None);
    };
    let at = Some(start.round() as i64);
    let offset = len.saturating_sub(TAIL);
    if len > HEAD {
        buf.clear();
        if reader.seek(SeekFrom::Start(offset)).is_err()
            || reader.take(len - offset).read_to_end(&mut buf).is_err()
        {
            return (at, None);
        }
    }
    // The last line can be incomplete while auto-save is flushing. Discard
    // the first fragment if we started reading in the middle of a row.
    let mut lines = buf.split(|&b| b == b'\n');
    let _ = lines.next();
    let duration = lines
        .rev()
        .find_map(timestamp)
        .filter(|end| *end >= start)
        .map(|end| end - start);
    (at, duration)
}

// Use the rules on the day of play (including daylight saving) rather than
// the current UTC offset. The stored start and duration stay in UTC.
fn labels(ms: i64) -> Option<(String, String)> {
    let utc = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()?;
    let mut label = " UTC";
    let mut fields = [
        utc.year() as u16,
        utc.month() as u16,
        0,
        utc.day().into(),
        utc.hour().into(),
        utc.minute().into(),
        utc.second().into(),
        utc.millisecond(),
    ];
    if let Some(local) = local_time(fields) {
        fields = local;
        label = "";
    }
    let [year, month, _, day, hour, minute, second, _] = fields;
    let name = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .get(usize::from(month).checked_sub(1)?)?;
    Some((
        format!("{day} {name} {year}"),
        format!("{hour:02}:{minute:02}:{second:02}{label}"),
    ))
}

#[cfg(windows)]
fn local_time(utc: [u16; 8]) -> Option<[u16; 8]> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTimeEx(
            zone: *const std::ffi::c_void,
            utc: *const [u16; 8],
            out: *mut [u16; 8],
        ) -> i32;
    }
    let mut out = [0; 8];
    // SAFETY: SYSTEMTIME is eight contiguous WORDs in the order above.
    // Both buffers live through the call. Null selects the user's zone.
    let ok = unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut out) };
    (ok != 0).then_some(out)
}
#[cfg(not(windows))]
fn local_time(_: [u16; 8]) -> Option<[u16; 8]> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{Cursor, Write},
    };

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "jonglage-records-{:016x}",
                getrandom::u64().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn sorts_capture_time_not_export_order_and_keeps_styled_variants() {
        let dir = Scratch::new();
        let early = dir.0.join("auto-1704067200000.tracking.jsonl");
        let later = dir.0.join("jonglage-1704067800000.zip");
        let copy = dir.0.join("Practice - Styled.tracking.jsonl");
        let log=b"{\"at\":1704067800000.0122,\"type\":\"start\"}\n{\"at\":1704067923456.3362,\"type\":\"stop\"}\n";
        let mut archive = zip::ZipWriter::new(File::create(&later).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        archive.start_file("clip.mp4", options).unwrap();
        archive.write_all(&[0; 8192]).unwrap();
        archive.start_file("clip.tracking.jsonl", options).unwrap();
        archive.write_all(log).unwrap();
        archive.start_file("extra.txt", options).unwrap();
        archive
            .write_all(b"{\"at\":1704068123456.3362,\"type\":\"stop\"}\n")
            .unwrap();
        archive.finish().unwrap();
        fs::write(&copy, log).unwrap();
        fs::write(&early, b"{\"at\":1704067200000,\"type\":\"start\"}\n").unwrap();
        let list = entries(vec![early, copy, later]);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].kind, Kind::Video);
        assert_eq!(list[0].start, Some(1704067800000));
        assert_eq!(list[0].duration, list[1].duration);
        assert!((list[0].duration.unwrap() - 123456.324).abs() < 0.01);
        assert_eq!(list[1].title, "Practice - Styled");
        assert_eq!(list[1].kind, Kind::Tracking);
        assert_eq!(list[2].kind, Kind::Auto);
        assert_eq!(list[2].duration, None);
    }
    #[test]
    fn incomplete_capture_rounds_the_header_and_skips_a_partial_last_line() {
        let log=b"{\"type\":\"start\",\"at\":1200.75}\n{\"type\":\"ball\",\"at\":3980.5,\"value\":null}\n{\"at\":401";
        assert_eq!(
            bookends(Cursor::new(log), log.len() as u64),
            (Some(1201), Some(2779.75))
        );
        assert_eq!(bookends(Cursor::new([]), 0), (None, None));
    }
    #[test]
    fn large_log_skips_middle_packets_and_respects_the_length_snapshot() {
        let mut buf = b"{\"at\":900,\"type\":\"start\"}\n".to_vec();
        buf.resize(160_000, b'x');
        buf.extend_from_slice(b"\n{\"at\":7600,\"type\":\"stop\"}\n");
        let len = buf.len() as u64;
        buf.extend_from_slice(b"{\"at\":12000,\"type\":\"stop\"}\n");
        assert_eq!(bookends(Cursor::new(buf), len), (Some(900), Some(6700.)));
    }
    #[test]
    fn unknown_and_duplicate_names_stay_distinguishable() {
        let dir = Scratch::new();
        let list = entries(vec![
            dir.0.join("unreadable.zip"),
            dir.0.join("auto-1704067200000.tracking.jsonl"),
            dir.0.join("auto-1704067200000-2.tracking.jsonl"),
        ]);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].start, Some(1704067200000));
        assert_ne!(list[0].title, list[1].title);
        assert_eq!(list[2].date, "Date unknown");
        assert_eq!(list[2].title, "unreadable");
    }
    #[test]
    fn tracking_zip_uses_header_and_footer_inside_the_stored_member() {
        let dir = Scratch::new();
        let path = dir.0.join("jonglage-1704067200000.zip");
        let mut archive = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        archive.start_file("clip.tracking.jsonl", options).unwrap();
        archive
            .write_all(b"{\"at\":1704067800000,\"type\":\"start\"}\n")
            .unwrap();
        archive.write_all(&[b'x'; 80000]).unwrap();
        archive
            .write_all(b"\n{\"at\":1704067810030,\"type\":\"stop\"}\n")
            .unwrap();
        archive.finish().unwrap();
        let entry = inspect(path);
        assert_eq!(entry.start, Some(1704067800000));
        assert_eq!(entry.duration, Some(10030.));
        assert_eq!(entry.kind, Kind::Tracking);
    }
}
