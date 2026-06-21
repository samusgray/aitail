use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

/// Tails an append-only file, yielding complete lines as they appear.
pub struct LineTailer {
    path: PathBuf,
    offset: u64,
    partial: String,
}

impl LineTailer {
    pub fn new(path: PathBuf) -> Self {
        LineTailer { path, offset: 0, partial: String::new() }
    }

    /// Rewind to the start of the file (used on focus change / replay).
    pub fn reset(&mut self) {
        self.offset = 0;
        self.partial.clear();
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
        p.push(format!("atail_test_{}_{}.jsonl", name, std::process::id()));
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
    fn resets_when_file_shrinks() {
        let path = temp_path("shrink");
        std::fs::write(&path, "aaaa\nbbbb\n").unwrap();
        let mut tailer = LineTailer::new(path.clone());
        assert_eq!(tailer.poll().unwrap(), vec!["aaaa", "bbbb"]);

        std::fs::write(&path, "x\n").unwrap(); // truncated/rotated
        assert_eq!(tailer.poll().unwrap(), vec!["x"]);

        std::fs::remove_file(&path).unwrap();
    }
}
