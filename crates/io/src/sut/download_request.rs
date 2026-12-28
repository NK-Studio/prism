//! Command files that ask CLIP STUDIO to download a material of its own catalog, as CLIP STUDIO
//! PAINT does. Written from the layout recorded in `docs/sut-analysis.md` ("Asking CLIP STUDIO to
//! download one material"); not a documented interface, so callers must cope with no answer.
use std::path::{Path, PathBuf};

/// The extension CLIP STUDIO knows its command files by.
const EXTENSION: &str = "lipcommand";
const STRING: u8 = 0x06;
const DICTIONARY: u8 = 0x49;
/// Longest material id accepted.
const MAX_ID: usize = 128;

/// An integer: how many bytes, then the bytes, most significant first.
fn int(out: &mut Vec<u8>, n: usize) {
    let bytes = n.to_be_bytes();
    let skip = bytes.iter().take(bytes.len() - 1).take_while(|b| **b == 0).count();
    out.push((bytes.len() - skip) as u8);
    out.extend(bytes.iter().skip(skip));
}

fn text(out: &mut Vec<u8>, s: &str) {
    int(out, s.len());
    out.extend_from_slice(s.as_bytes());
}

/// A dictionary without attributes; each entry is its name and its encoded value.
fn dictionary(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    int(&mut out, 0);
    int(&mut out, entries.len());
    for (name, value) in entries {
        text(&mut out, name);
        out.extend_from_slice(value);
    }
    out
}

fn string_value(s: &str) -> Vec<u8> {
    let mut out = vec![STRING];
    text(&mut out, s);
    out
}

/// The command file asking for the material `uuid` (`CatalogUuid`, its folder's name).
pub fn command(uuid: &str) -> Result<Vec<u8>, String> {
    // The id is one field of a comma-separated command, and the file's name.
    if uuid.is_empty() || uuid.len() > MAX_ID || !uuid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("not a CLIP STUDIO material id".into());
    }
    let request = dictionary(&[("commandtype", string_value("export")), ("outputfilepath", string_value(&format!("CloudSyncDownload,{uuid},1")))]);
    let len = u32::try_from(request.len()).map_err(|_| "CLIP STUDIO command too long".to_string())?;
    let mut value = vec![DICTIONARY];
    value.extend(len.to_be_bytes());
    value.extend(request);
    Ok(dictionary(&[(EXTENSION, value)]))
}

/// Write one command file per material into `dir` (created when missing), in order.
pub fn write(dir: &Path, uuids: &[String]) -> Result<Vec<PathBuf>, String> {
    let files = uuids.iter().map(|id| Ok((dir.join(format!("{id}.{EXTENSION}")), command(id)?))).collect::<Result<Vec<_>, String>>()?;
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(failed)?;
    for (path, bytes) in &files {
        std::fs::write(path, bytes).map_err(failed)?;
    }
    Ok(files.into_iter().map(|(path, _)| path).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes CLIP STUDIO 5.0.4 accepted on 2026-12-29.
    #[test]
    fn a_command_is_what_clip_studio_accepted() {
        let hex = "01000101010a6c6970636f6d6d616e64490000006501000102010b636f6d6d616e64747970650601066578706f7274010e6f757470757466696c6570617468060138\
                   436c6f756453796e63446f776e6c6f61642c633831636163396566372d653634352d626639322d666334652d393232366138353838382c31";
        let got: String = command("c81cac9ef7-e645-bf92-fc4e-9226a85888").unwrap().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, hex);
    }

    #[test]
    fn integers_use_as_many_bytes_as_they_need() {
        for (n, want) in [(0, vec![1, 0]), (255, vec![1, 255]), (256, vec![2, 1, 0]), (0x1_0203, vec![3, 1, 2, 3])] {
            let mut out = Vec::new();
            int(&mut out, n);
            assert_eq!(out, want);
        }
    }

    #[test]
    fn ids_that_could_leave_their_field_or_folder_are_refused() {
        let long = "a".repeat(MAX_ID + 1);
        for id in ["", "a,b", "../a", "a/b", "a b", "가", long.as_str()] {
            assert!(command(id).is_err(), "{id}");
        }
        let dir = std::env::temp_dir().join(format!("prism-csp-request-{}", std::process::id()));
        assert!(write(&dir, &["good".into(), "../bad".into()]).is_err());
        assert!(!dir.exists(), "nothing is written when one id is refused");
        let files = write(&dir, &["one".into(), "two".into()]).unwrap();
        assert_eq!(files, [dir.join("one.lipcommand"), dir.join("two.lipcommand")]);
        assert_eq!(std::fs::read(&files[1]).unwrap(), command("two").unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
