//! Embeds the French translations: the `.po` catalogs of `locale/` (those
//! of the Django applications, kept as they are, and nabweb-rs's), merged
//! as Django does (`src/catalogs.rs`), become sorted tables in
//! `$OUT_DIR/catalog.rs` (read by `src/i18n.rs`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

#[path = "src/catalogs.rs"]
mod catalogs;
#[path = "src/po.rs"]
#[allow(dead_code)]
mod po;

type Error = Box<dyn std::error::Error>;

fn main() -> Result<(), Error> {
    let crate_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let mut messages = BTreeMap::new();
    let mut plurals = BTreeMap::new();
    for catalog in catalogs::FRENCH_CATALOGS {
        let path = crate_dir.join(catalog);
        println!("cargo::rerun-if-changed={}", path.display());
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let parsed = po::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        // The first catalog that translates a message wins.
        for (id, text) in parsed.messages {
            messages.entry(id).or_insert(text);
        }
        for plural in parsed.plurals {
            plurals.entry(plural.singular.clone()).or_insert(plural);
        }
    }

    let mut code = String::from("/// French messages, sorted by msgid.\n");
    code.push_str("pub static FRENCH: &[(&str, &str)] = &[\n");
    for (id, text) in &messages {
        writeln!(code, "    ({id:?}, {text:?}),")?;
    }
    code.push_str("];\n\n/// French plural messages (singular, plural, one, many), sorted.\n");
    code.push_str("pub static FRENCH_PLURALS: &[(&str, &str, &str, &str)] = &[\n");
    for plural in plurals.values() {
        let [one, many] = plural.forms.as_slice() else {
            return Err(format!("{:?}: two plural forms expected", plural.singular).into());
        };
        writeln!(
            code,
            "    ({:?}, {:?}, {one:?}, {many:?}),",
            plural.singular, plural.plural
        )?;
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR")?).join("catalog.rs");
    std::fs::write(out, code)?;
    Ok(())
}
