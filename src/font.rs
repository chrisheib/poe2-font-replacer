use anyhow::{Context, Result, ensure};
use std::collections::HashSet;
use write_fonts::{
    FontBuilder,
    from_obj::ToOwnedTable,
    read::tables::head::MacStyle,
    read::{FontRef, TableProvider},
    tables::name::Name,
    types::{NameId, Tag},
};

pub fn rename_regular(bytes: &[u8]) -> Result<Vec<u8>> {
    let font = FontRef::new(bytes).context("reading single TrueType font")?;
    let head = font.head().context("missing or invalid font head")?;
    ensure!(
        !head.mac_style().contains(MacStyle::BOLD) && !head.mac_style().contains(MacStyle::ITALIC),
        "select a regular font, not a bold or italic face"
    );
    font.glyf().context("font must have TrueType outlines")?;
    font.loca(None)
        .context("missing or invalid glyph locations")?;
    ensure!(
        font.data_for_tag(Tag::new(b"DSIG")).is_none(),
        "signed fonts are not supported"
    );
    let mut tags = HashSet::new();
    for record in font.table_directory().table_records() {
        let tag = record.tag();
        ensure!(tags.insert(tag), "duplicate font table {tag}");
        ensure!(font.data_for_tag(tag).is_some(), "invalid font table {tag}");
    }
    let space = font
        .cmap()
        .context("missing or invalid character map")?
        .map_codepoint(' ')
        .context("font has no space glyph")?;
    ensure!(
        space.to_u32() > 0 && space.to_u32() < u32::from(font.maxp()?.num_glyphs()),
        "invalid space glyph"
    );
    let hmtx = font.hmtx().context("missing or invalid font metrics")?;
    let metrics = hmtx.h_metrics();
    ensure!(!metrics.is_empty(), "font has no horizontal metrics");
    let space_index = usize::try_from(space.to_u32())?.min(metrics.len() - 1);
    ensure!(
        metrics[space_index].advance.get() > 0,
        "space glyph has zero advance"
    );
    let original_name = font.name().context("missing or invalid font name table")?;
    for record in original_name.name_record() {
        record
            .string(original_name.string_data())
            .context("invalid font name record")?;
    }
    if let Some(records) = original_name.lang_tag_record() {
        for record in records {
            record
                .lang_tag(original_name.string_data())
                .context("invalid font language tag")?;
        }
    }
    let name = rename_names(original_name.to_owned_table())?;
    let mut builder = FontBuilder::new();
    builder.add_table(&name).context("writing font names")?;
    builder.copy_missing_tables(font);
    let result = builder.build();
    FontRef::new(&result).context("verifying renamed font")?;
    Ok(result)
}

fn rename_names(mut name: Name) -> Result<Name> {
    for record in &mut name.name_record {
        let value = match record.name_id {
            NameId::FAMILY_NAME | NameId::TYPOGRAPHIC_FAMILY_NAME => "Kanit",
            NameId::SUBFAMILY_NAME | NameId::TYPOGRAPHIC_SUBFAMILY_NAME => "Regular",
            NameId::UNIQUE_ID => "Kanit Replacement Regular",
            NameId::FULL_NAME | NameId::COMPATIBLE_FULL_NAME => "Kanit Regular",
            NameId::POSTSCRIPT_NAME => "Kanit-Regular",
            id if id == NameId::new(21) => "Kanit",
            id if id == NameId::new(22) => "Regular",
            _ => continue,
        };
        record.string.set(value.to_owned());
    }
    ensure!(
        name.name_record
            .iter()
            .any(|r| r.platform_id == 3 && r.name_id == NameId::FAMILY_NAME)
            && name
                .name_record
                .iter()
                .any(|r| r.platform_id == 3 && r.name_id == NameId::POSTSCRIPT_NAME),
        "font is missing required Windows family or PostScript name"
    );
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use write_fonts::tables::name::NameRecord;

    #[test]
    fn renames_family_and_preserves_copyright() {
        let record = |id, value: &str| NameRecord::new(3, 1, 0x409, id, value.to_owned().into());
        let name = Name::new(vec![
            record(NameId::COPYRIGHT_NOTICE, "Copyright holder"),
            record(NameId::FAMILY_NAME, "Original"),
            record(NameId::SUBFAMILY_NAME, "Regular"),
            record(NameId::POSTSCRIPT_NAME, "Original-Regular"),
        ]);
        let renamed = rename_names(name).unwrap();
        assert_eq!(renamed.name_record[0].string.as_ref(), "Copyright holder");
        assert_eq!(renamed.name_record[1].string.as_ref(), "Kanit");
        assert_eq!(renamed.name_record[3].string.as_ref(), "Kanit-Regular");
    }

    #[test]
    fn rejects_invalid_font_and_missing_required_names() {
        assert!(rename_regular(b"not a font").is_err());
        assert!(rename_names(Name::default()).is_err());
    }
}
