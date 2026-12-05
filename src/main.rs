mod auto;
#[allow(dead_code)]
mod bundle;
mod hash;
#[allow(dead_code)]
mod index;

use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::path::Path;

const SETTINGS: &str = "metadata/ui/uisettings.xml";
const UI_BUNDLE: &str = "Folders/metadata/ui";
const EXPECTED_CHANGES: usize = 63;

#[derive(Debug)]
struct AppearsPatched;

impl std::fmt::Display for AppearsPatched {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "UI appears to use Kanit already, but has no verified automatic backup"
        )
    }
}

impl std::error::Error for AppearsPatched {}

fn patch_xml(bytes: &[u8], font: &str) -> Result<Vec<u8>> {
    ensure!(
        !font.is_empty()
            && !font
                .chars()
                .any(|c| c.is_control() || matches!(c, '"' | '<' | '>' | '&')),
        "invalid font family name"
    );
    ensure!(
        bytes.starts_with(&[0xff, 0xfe]) && bytes.len().is_multiple_of(2),
        "unexpected XML encoding"
    );
    let units: Vec<u16> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let xml = String::from_utf16(&units).context("invalid UTF-16 in UI settings")?;
    let mut changed = 0;
    let mut existing_kanit = 0;
    let mut edited = String::new();
    for line in xml.split_inclusive('\n') {
        if line.trim_start().starts_with("<Font ") {
            if line.contains("typeface=\"Kanit\"") {
                existing_kanit += 1;
            }
            let target = format!("typeface=\"{font}\"");
            let updated = line
                .replace("typeface=\"Fontin Smallcaps\"", &target)
                .replace("typeface=\"Fontin\"", &target)
                .replace("typeface=\"Kanit\"", &target);
            if updated != line {
                changed += 1;
            }
            edited.push_str(&updated);
        } else {
            edited.push_str(line);
        }
    }
    if font == "Kanit"
        && changed == 0
        && existing_kanit == EXPECTED_CHANGES
        && xml.contains("</Props>")
    {
        return Err(AppearsPatched.into());
    }
    ensure!(
        changed == EXPECTED_CHANGES,
        "unexpected number of affected font definitions: {changed} (expected {EXPECTED_CHANGES}); the bundle may already be patched or from an unsupported version"
    );
    let mut edited_units = edited.encode_utf16().count();
    if edited_units > units.len() {
        let mut excess = edited_units - units.len();
        let mut compacted = String::new();
        for line in edited.split_inclusive('\n') {
            let indentation = line.len() - line.trim_start_matches([' ', '\t']).len();
            let trimmed = &line[indentation..];
            let removed = if trimmed.starts_with("<Font ") || trimmed.starts_with("</Props>") {
                indentation.min(excess)
            } else {
                0
            };
            compacted.push_str(&line[removed..]);
            excess -= removed;
        }
        edited = compacted;
        edited_units = edited.encode_utf16().count();
    }
    ensure!(edited_units <= units.len(), "modified XML grew");
    let closing = edited
        .rfind("</Props>")
        .context("XML closing tag missing")?;
    edited.insert_str(closing, &" ".repeat(units.len() - edited_units));
    let mut patched = vec![0xff, 0xfe];
    for ch in edited.encode_utf16() {
        patched.extend_from_slice(&ch.to_le_bytes());
    }
    ensure!(patched.len() == bytes.len(), "XML size changed");
    Ok(patched)
}

fn prepare(dir: &Path) -> Result<Vec<u8>> {
    prepare_font(dir, "Kanit")
}

fn prepare_font(dir: &Path, font: &str) -> Result<Vec<u8>> {
    let idx = index::Index::parse(
        &std::fs::read(dir.join("_.index.bin")).context("reading bundle index")?,
    )?;
    let record = idx.paths.get(SETTINGS).context("UI settings missing")?;
    let bundle_name = &idx
        .bundles
        .get(record.bundle as usize)
        .context("invalid UI bundle index")?
        .name;
    ensure!(
        bundle_name == UI_BUNDLE,
        "unexpected source bundle: {bundle_name}"
    );
    let original = std::fs::read(dir.join(format!("{bundle_name}.bundle.bin")))
        .context("reading UI bundle")?;
    let header = bundle::BundleHeader::parse(&original)?;
    let mut contents = bundle::decompress(&original)?;
    let start = record.offset as usize;
    let end = start
        .checked_add(record.size as usize)
        .context("record overflow")?;
    let bytes = contents
        .get(start..end)
        .context("settings out of bounds")?
        .to_vec();
    let patched_xml = patch_xml(&bytes, font)?;
    contents[start..end].copy_from_slice(&patched_xml);

    let gran = header.granularity as usize;
    let first = start / gran;
    let last = (end - 1) / gran;
    let mut result = original[..header.data_offset].to_vec();
    let mut source_offset = header.data_offset;
    let mut chunk_sizes = Vec::new();
    for (i, &size) in header.block_sizes.iter().enumerate() {
        let next = source_offset
            .checked_add(size as usize)
            .context("chunk offset overflow")?;
        let original_chunk = original
            .get(source_offset..next)
            .context("truncated source chunk")?;
        if (first..=last).contains(&i) {
            let end = ((i + 1) * gran).min(contents.len());
            let data = &contents[i * gran..end];
            ensure!(
                original_chunk.len() >= 2 && original_chunk[0] & 0x80 != 0,
                "chunk {i} does not restart its decoder"
            );
            result.extend_from_slice(&[original_chunk[0] | 0x40, original_chunk[1] & 0x7f]);
            result.extend_from_slice(data);
            chunk_sizes.push(u32::try_from(data.len() + 2)?);
        } else {
            result.extend_from_slice(original_chunk);
            chunk_sizes.push(size);
        }
        source_offset = next;
    }
    ensure!(
        source_offset == original.len(),
        "unexpected trailing bundle data"
    );
    let compressed_size = u32::try_from(result.len() - header.data_offset)?;
    result[4..8].copy_from_slice(&compressed_size.to_le_bytes());
    result[28..36].copy_from_slice(&(compressed_size as u64).to_le_bytes());
    for (i, size) in chunk_sizes.iter().enumerate() {
        result[60 + i * 4..64 + i * 4].copy_from_slice(&size.to_le_bytes());
    }
    ensure!(
        bundle::decompress(&result)? == contents,
        "round-trip verification failed"
    );
    ensure!(
        idx.read_file(dir, SETTINGS)? == bytes,
        "index extraction mismatch"
    );
    println!("Prepared {EXPECTED_CHANGES} {font} definitions in blocks {first}..={last}.");
    Ok(result)
}

fn main() -> Result<()> {
    let mut args = std::env::args_os();
    let program = args.next().unwrap_or_default();
    let usage = format!(
        "usage: {} [--font FAMILY] BUNDLES2_DIRECTORY OUTPUT_BUNDLE\n\
         With no arguments, find a Steam installation and patch it with a backup.",
        Path::new(&program).display()
    );
    let Some(first) = args.next() else {
        return auto::run();
    };
    if first == "--help" || first == "-h" {
        println!("{usage}");
        return Ok(());
    }
    let (font, dir) = if first == "--font" {
        let font = args.next().context(usage.clone())?;
        let font = font
            .into_string()
            .map_err(|_| anyhow::anyhow!("font name is not UTF-8"))?;
        (font, args.next().context(usage.clone())?)
    } else {
        ("Kanit".to_owned(), first)
    };
    let output = args.next().context(usage.clone())?;
    ensure!(args.next().is_none(), "{usage}");
    let result = prepare_font(Path::new(&dir), &font)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)
        .with_context(|| format!("creating new output {}", Path::new(&output).display()))?;
    file.write_all(&result).context("writing output bundle")?;
    println!(
        "Wrote {} bytes to {}.",
        result.len(),
        Path::new(&output).display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(xml: &str) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    fn decode(bytes: &[u8]) -> String {
        let units: Vec<_> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn changes_only_font_typefaces_and_preserves_length() {
        let line = "  <Font typeface=\"Fontin\" />\r\n";
        let smallcaps = "  <Font typeface=\"Fontin Smallcaps\" />\r\n";
        let xml = format!(
            "<Props>\r\n<InstalledFont typeface=\"Fontin\" />\r\n{}{}{}</Props>",
            line.repeat(62),
            smallcaps,
            "<Other typeface=\"Fontin\" />\r\n"
        );
        let original = encode(&xml);
        let patched = patch_xml(&original, "Kanit").unwrap();
        let expected = xml
            .replace(line, &line.replace("Fontin", "Kanit"))
            .replace(smallcaps, &smallcaps.replace("Fontin Smallcaps", "Kanit"));
        let padded = expected.replace(
            "</Props>",
            &format!(
                "{}{}",
                " ".repeat((original.len() - encode(&expected).len()) / 2),
                "</Props>"
            ),
        );
        assert_eq!(decode(&patched), padded);
        assert_eq!(patched.len(), original.len());
    }

    #[test]
    fn rejects_unexpected_or_already_patched_settings() {
        assert!(
            patch_xml(
                &encode("<Props><Font typeface=\"Fontin\" /></Props>"),
                "Kanit"
            )
            .is_err()
        );
        assert!(patch_xml(b"not UTF-16", "Kanit").is_err());
        let xml = format!(
            "<Props>\n{}</Props>",
            "<Font typeface=\"Kanit\" />\n".repeat(63)
        );
        assert!(
            patch_xml(&encode(&xml), "Kanit")
                .unwrap_err()
                .is::<AppearsPatched>()
        );
    }

    #[test]
    fn replaces_kanit_with_longer_font_without_changing_xml_size() {
        let xml = format!(
            "<Props>\n{}</Props>",
            "        <Font typeface=\"Kanit\" />\n".repeat(63)
        );
        let original = encode(&xml);
        let patched = patch_xml(&original, "Courier New").unwrap();
        assert_eq!(patched.len(), original.len());
        assert_eq!(
            decode(&patched).matches("typeface=\"Courier New\"").count(),
            63
        );
        assert!(!decode(&patched).contains("typeface=\"Kanit\""));
    }

    #[test]
    fn rejects_invalid_font_names_and_insufficient_space() {
        let xml = format!(
            "<Props>\n{}</Props>",
            "<Font typeface=\"Kanit\" />\n".repeat(63)
        );
        assert!(patch_xml(&encode(&xml), "Bad\"Font").is_err());
        assert!(patch_xml(&encode(&xml), "Courier New").is_err());
    }
}
