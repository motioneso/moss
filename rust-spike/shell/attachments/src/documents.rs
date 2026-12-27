//! Document libraries run only in a short-lived copy of the server. A timed-out thread
//! cannot be cancelled; killing and reaping a child actually stops hostile parser work.
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const PDF: &str = "application/pdf";
pub const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const DEADLINE: Duration = Duration::from_secs(5);
pub(super) const MAX_PAGES: usize = 200;
const MAX_EXPANDED: usize = 32 * 1024 * 1024;
const MAX_TEXT: usize = 4 * 1024 * 1024;
const MAX_WIRE: usize = MAX_TEXT * 6 + 1024;
const TRUNCATED: &str = "\n\n[truncated: document text exceeds the extraction safety limit]";

pub fn supported(mime: &str) -> bool {
    matches!(mime, PDF | DOCX)
}
pub fn valid(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        PDF => bytes.starts_with(b"%PDF"),
        DOCX => bytes.starts_with(b"PK\x03\x04") && request("sniff-docx", bytes).is_ok(),
        _ => false,
    }
}
pub fn extract(mime: &str, bytes: &[u8]) -> String {
    let kind = if mime == PDF { "pdf" } else { "docx" };
    request(kind, bytes).unwrap_or_else(|_| {
        format!(
            "[{} text extraction failed for this attachment]",
            kind.to_uppercase()
        )
    })
}

fn command(kind: &str) -> Result<Command, ()> {
    let mut cmd = Command::new(std::env::current_exe().map_err(|_| ())?);
    // No account credentials or document bytes in environment or argv. Libraries' stderr
    // (including panic messages) is discarded, not forwarded to diagnostics.
    cmd.env_clear();
    #[cfg(not(test))]
    cmd.args(["--attachment-parser", kind]);
    #[cfg(test)]
    cmd.args([
        "--exact",
        "documents::tests::parser_child",
        "--ignored",
        "--nocapture",
    ])
    .env("MOSS_ATTACHMENT_TEST_KIND", kind);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok(cmd)
}
fn request(kind: &str, bytes: &[u8]) -> Result<String, ()> {
    exchange(command(kind)?, bytes, DEADLINE)
}

fn exchange(mut cmd: Command, bytes: &[u8], budget: Duration) -> Result<String, ()> {
    if bytes.len() > super::MAX_DOCUMENT {
        return Err(());
    }
    let started = Instant::now();
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let mut input = child.stdin.take().ok_or(())?;
    let output = child.stdout.take().ok_or(())?;
    std::thread::scope(|scope| {
        // Drain both pipes concurrently: neither a full input nor a full output can
        // prevent the parent enforcing the deadline. The worker never creates children.
        let writer = scope.spawn(move || input.write_all(bytes));
        let reader = scope.spawn(move || {
            let mut data = Vec::new();
            output
                .take(MAX_WIRE as u64 + 1)
                .read_to_end(&mut data)
                .map(|_| data)
        });
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if started.elapsed() < budget => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        writer.join().map_err(|_| ())?.map_err(|_| ())?;
        let data = reader.join().map_err(|_| ())?.map_err(|_| ())?;
        if !status.is_some_and(|s| s.success()) || data.len() > MAX_WIRE {
            return Err(());
        }
        #[cfg(test)]
        let data = &data[data.iter().position(|b| *b == 0x1e).ok_or(())?..];
        let data = data.strip_prefix(b"\x1e").ok_or(())?;
        serde_json::from_slice(data).map_err(|_| ())
    })
}

/// Called before server configuration, credentials, logging or the async runtime opens.
/// Returns false for a normal server start. No helper executable needs packaging.
pub fn worker_main() -> bool {
    if std::env::args().nth(1).as_deref() != Some("--attachment-parser") {
        return false;
    }
    let kind = std::env::args().nth(2).unwrap_or_default();
    worker(&kind);
}
fn worker(kind: &str) -> ! {
    #[cfg(unix)]
    {
        // A library abort must not spill document memory into a core file outside the vault.
        let limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) } != 0 {
            std::process::exit(1);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // A compressed stream can expand before the library yields. Bound address space
        // as a second Linux safeguard; all platforms retain the parent's kill deadline.
        let limit = libc::rlimit {
            rlim_cur: 512 * 1024 * 1024,
            rlim_max: 512 * 1024 * 1024,
        };
        if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
            std::process::exit(1);
        }
    }
    let mut bytes = Vec::new();
    let result = std::io::stdin()
        .take(super::MAX_DOCUMENT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())
        .and_then(|_| {
            if bytes.len() <= super::MAX_DOCUMENT {
                parse(kind, &bytes)
            } else {
                Err(())
            }
        });
    match result {
        Ok(text)
            if std::io::stdout().write_all(b"\x1e").is_ok()
                && serde_json::to_writer(std::io::stdout(), &text).is_ok() =>
        {
            std::process::exit(0)
        }
        _ => std::process::exit(1),
    }
}

fn parse(kind: &str, bytes: &[u8]) -> Result<String, ()> {
    match kind {
        "sniff-docx" => {
            word_entry(bytes)?;
            Ok(String::new())
        }
        "docx" => word_text(bytes),
        "pdf" => pdf_text(bytes),
        _ => Err(()),
    }
}

fn word_entry(bytes: &[u8]) -> Result<zip::ZipArchive<std::io::Cursor<&[u8]>>, ()> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| ())?;
    if zip.len() > 4096 {
        return Err(());
    }
    let entry = zip.by_name("word/document.xml").map_err(|_| ())?;
    if entry.is_dir() || entry.size() > MAX_EXPANDED as u64 {
        return Err(());
    }
    drop(entry);
    Ok(zip)
}
fn word_text(bytes: &[u8]) -> Result<String, ()> {
    use quick_xml::events::Event;
    let mut zip = word_entry(bytes)?;
    let entry = zip.by_name("word/document.xml").map_err(|_| ())?;
    let mut xml = String::new();
    entry
        .take(MAX_EXPANDED as u64 + 1)
        .read_to_string(&mut xml)
        .map_err(|_| ())?;
    if xml.len() > MAX_EXPANDED {
        return Err(());
    }
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut text = LimitedText::default();
    let (mut in_text, mut document, mut depth) = (false, false, 0usize);
    loop {
        match reader.read_event().map_err(|_| ())? {
            Event::Start(e) => {
                depth += 1;
                if depth > 256 {
                    return Err(());
                }
                match e.local_name().as_ref() {
                    "document" => document = true,
                    "t" => in_text = true,
                    _ => {}
                }
            }
            Event::End(e) => {
                depth = depth.checked_sub(1).ok_or(())?;
                match e.local_name().as_ref() {
                    "t" => in_text = false,
                    "p" => {
                        let _ = text.write_all(b"\n\n");
                    }
                    "tc" => {
                        let _ = text.write_all(b"\t");
                    }
                    _ => {}
                }
            }
            Event::Empty(e) => match e.local_name().as_ref() {
                "tab" => {
                    let _ = text.write_all(b"\t");
                }
                "br" | "cr" => {
                    let _ = text.write_all(b"\n");
                }
                _ => {}
            },
            Event::Text(e) if in_text => {
                let _ = text.write_all(e.as_ref().as_bytes());
            }
            Event::GeneralRef(e) if in_text => {
                let entity = format!("&{};", e.as_ref());
                let decoded = quick_xml::escape::unescape(&entity).map_err(|_| ())?;
                let _ = text.write_all(decoded.as_bytes());
            }
            Event::CData(e) if in_text => {
                let _ = text.write_all(e.as_ref().as_bytes());
            }
            Event::DocType(_) => return Err(()), // never expand entities
            Event::Eof => break,
            _ => {}
        }
        if text.full {
            break;
        }
    }
    if !document || depth != 0 && !text.full {
        return Err(());
    }
    Ok(text.finish())
}

#[derive(Default)]
struct LimitedText {
    bytes: Vec<u8>,
    full: bool,
}
impl Write for LimitedText {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let remaining = MAX_TEXT.saturating_sub(self.bytes.len());
        self.bytes
            .extend_from_slice(&bytes[..bytes.len().min(remaining)]);
        if bytes.len() > remaining {
            self.full = true;
            return Err(std::io::Error::other("text limit"));
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl LimitedText {
    fn finish(self) -> String {
        let end = std::str::from_utf8(&self.bytes)
            .err()
            .map_or(self.bytes.len(), |e| e.valid_up_to());
        let mut text = String::from_utf8_lossy(&self.bytes[..end]).into_owned();
        if self.full {
            text.push_str(TRUNCATED);
        }
        text
    }
}
fn pdf_text(bytes: &[u8]) -> Result<String, ()> {
    let doc = pdf_extract::Document::load_mem(bytes).map_err(|_| ())?;
    if doc.is_encrypted() || doc.get_pages().len() > MAX_PAGES {
        return Err(());
    }
    let mut text = LimitedText::default();
    let writer: &mut dyn Write = &mut text;
    let result = pdf_extract::output_doc(&doc, &mut pdf_extract::PlainTextOutput::new(writer));
    if result.is_err() && !text.full {
        return Err(());
    }
    Ok(text.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "private parser subprocess entry; not a standalone test"]
    fn parser_child() {
        let kind = std::env::var("MOSS_ATTACHMENT_TEST_KIND").unwrap();
        if kind == "stall" {
            std::thread::sleep(Duration::from_secs(60));
        }
        worker(&kind);
    }
    #[test]
    fn nonreturning_parser_is_killed_and_reaped_at_deadline() {
        let start = Instant::now();
        assert!(exchange(
            command("stall").unwrap(),
            b"input",
            Duration::from_millis(100)
        )
        .is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn pdf_page_budget_stops_before_any_page_text_is_extracted() {
        use pdf_extract::{dictionary, Document, Object};
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::new();
        for _ in 0..=MAX_PAGES {
            let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(),0.into(),100.into(),100.into()] });
            kids.push(Object::Reference(page));
        }
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => (MAX_PAGES + 1) as i64 }));
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", root);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        assert_eq!(request("pdf", &bytes), Err(()));
    }

    #[test]
    fn declared_word_expansion_is_rejected_before_inflation() {
        assert!(word_entry(include_bytes!("fixtures/huge.docx")).is_err());
    }

    #[test]
    fn word_text_pages_beyond_module_cap_and_handles_entities_and_breaks() {
        let xml = format!("<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>{}&amp;😀needle</w:t><w:tab/><w:br/></w:r></w:p></w:body></w:document>", "a".repeat(18_000));
        let bytes = word_zip(&xml);
        let text = request("docx", &bytes).unwrap();
        assert!(text.ends_with("&😀needle\t\n\n\n"));
        let meta = super::super::Meta {
            id: "test".into(),
            file_name: "words.docx".into(),
            mime_type: DOCX.into(),
            size_bytes: bytes.len(),
            created_at: String::new(),
            sent_at: None,
        };
        let result = super::super::content::read(
            &meta,
            &bytes,
            &serde_json::json!({"offset":18000,"limit":4}),
        )
        .unwrap();
        assert_eq!(result["text"], "&😀n");
        assert_eq!(result["nextOffset"], 18004);
        let search =
            super::super::content::read(&meta, &bytes, &serde_json::json!({"search":"needle"}))
                .unwrap();
        assert_eq!(search["matches"][0]["offset"], 18003);
    }

    fn word_zip(xml: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn broken_word_xml_returns_explicit_failure_and_text_limit_is_visible() {
        let bad = word_zip("not WordprocessingML");
        assert!(valid(DOCX, &bad));
        assert_eq!(
            extract(DOCX, &bad),
            "[DOCX text extraction failed for this attachment]"
        );
        let xml = format!("<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:document>", "a".repeat(MAX_TEXT + 100));
        let text = request("docx", &word_zip(&xml)).unwrap();
        assert_eq!(text.len(), MAX_TEXT + TRUNCATED.len());
        assert!(text.ends_with(TRUNCATED));
    }
}
