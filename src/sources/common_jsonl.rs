use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

/// Tails an append-only file, yielding complete lines as they appear.
pub struct LineTailer {
    path: PathBuf,
    offset: u64,
    partial: String,
    skip_first_partial: bool,
}

impl LineTailer {
    // reserved: from-start tailing (replay); currently exercised by tests.
    #[allow(dead_code)]
    pub fn new(path: PathBuf) -> Self {
        LineTailer { path, offset: 0, partial: String::new(), skip_first_partial: false }
    }

    /// Start tailing near the end of the file: seek to `len - max_bytes` so we
    /// load recent history without reading gigabytes. The first complete line
    /// yielded by the first poll is likely partial and gets dropped.
    pub fn new_at_tail(path: PathBuf, max_bytes: u64) -> Self {
        let len = File::open(&path)
            .and_then(|f| f.metadata().map(|m| m.len()))
            .unwrap_or(0);
        let offset = len.saturating_sub(max_bytes);
        LineTailer {
            path,
            offset,
            partial: String::new(),
            skip_first_partial: offset > 0,
        }
    }

    /// Rewind to the start of the file (used on focus change / replay).
    pub fn reset(&mut self) {
        self.offset = 0;
        self.partial.clear();
        self.skip_first_partial = false;
    }

    /// Read bytes appended since the last poll, returning complete lines.
    /// If the file shrank (rotation/truncation), restart from offset 0.
    pub fn poll(&mut self) -> std::io::Result<Vec<String>> {
        let mut file = match File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let len = file.metadata()?.len();
        if len < self.offset {
            self.reset();
        }
        if len == self.offset {
            return Ok(vec![]);
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::new();
        let read = file.read_to_end(&mut buf)?;
        self.offset += read as u64;

        // Lossy UTF-8 is fine; harness logs are UTF-8 but tolerate stray bytes.
        self.partial.push_str(&String::from_utf8_lossy(&buf));
        let mut lines = Vec::new();
        while let Some(idx) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=idx).collect();
            let trimmed = line.trim_end_matches(['\n', '\r']).to_string();
            if self.skip_first_partial {
                // The first complete line after a tail-start is likely a partial
                // fragment of a record that began before our seek offset.
                self.skip_first_partial = false;
                continue;
            }
            if !trimmed.is_empty() {
                lines.push(trimmed);
            }
        }
        Ok(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("aitail_test_{}_{}.jsonl", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn emits_only_complete_new_lines() {
        let path = temp_path("tail");
        let mut f = std::fs::File::create(&path).unwrap();
        write!(f, "line one\nline two\npartial").unwrap();
        f.flush().unwrap();

        let mut tailer = LineTailer::new(path.clone());
        assert_eq!(tailer.poll().unwrap(), vec!["line one", "line two"]);
        assert_eq!(tailer.poll().unwrap(), Vec::<String>::new());

        // complete the partial line and add another
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        write!(f, " done\nline four\n").unwrap();
        f.flush().unwrap();
        assert_eq!(tailer.poll().unwrap(), vec!["partial done", "line four"]);

        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn new_at_tail_skips_partial_first_line() {
        let path = temp_path("attail");
        // Long first line so the seek offset lands mid-first-line.
        let first = format!("first line {}", "a".repeat(100));
        let mut f = std::fs::File::create(&path).unwrap();
        write!(f, "{first}\nsecond line\nthird line\n").unwrap();
        f.flush().unwrap();

        // Tail only the last 40 bytes → offset lands inside the first line.
        let mut tailer = LineTailer::new_at_tail(path.clone(), 40);
        let lines = tailer.poll().unwrap();
        // The partial fragment of the first line is dropped; complete lines remain.
        assert!(!lines.iter().any(|l| l.starts_with("first line")));
        assert_eq!(lines, vec!["second line", "third line"]);

        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn resets_when_file_shrinks() {
        let path = temp_path("shrink");
        std::fs::write(&path, "aaaa\nbbbb\n").unwrap();
        let mut tailer = LineTailer::new(path.clone());
        assert_eq!(tailer.poll().unwrap(), vec!["aaaa", "bbbb"]);

        std::fs::write(&path, "x\n").unwrap(); // truncated/rotated
        assert_eq!(tailer.poll().unwrap(), vec!["x"]);

        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn reset_clears_skip_first_partial() {
        let path = temp_path("reset_skip");
        // Write a longer file so offset lands past the start
        let mut f = std::fs::File::create(&path).unwrap();
        write!(f, "first line\nsecond line\nthird line\n").unwrap();
        f.flush().unwrap();

        // Create tailer at tail with small window → offset > 0 and skip_first_partial = true
        let mut tailer = LineTailer::new_at_tail(path.clone(), 10);
        // Do NOT poll yet, so skip_first_partial flag stays armed

        // Truncate the file to something shorter than the offset
        // This will trigger reset() on next poll because len < offset
        std::fs::write(&path, "alpha\nbeta\n").unwrap();

        // Now poll: the internal reset() should clear skip_first_partial
        // so the first line "alpha" should be returned, not dropped
        let lines = tailer.poll().unwrap();
        assert_eq!(lines, vec!["alpha", "beta"]);

        std::fs::remove_file(&path).unwrap();
    }
}
