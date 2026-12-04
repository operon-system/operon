//! `opn secret` — Local encrypted Secret Store (AES-256-GCM).
//!
//! Location: `~/.operon/system/secrets.json` (resolved from `DATA_DIR`).

use crate::cli::SecretSubcommands;
use crate::core::secrets::SecretStore;
use crate::ui::card::Card;

/// Reads a secret value from a file (`@path`) or stdin (`-`).
///
/// Multi-line secrets — a Google service-account JSON being the motivating case — are
/// painful (and unsafe: shell history, `ps` output) to pass as a command-line argument.
fn resolve_secret_input(value: &str) -> Result<String, Box<dyn std::error::Error>> {
    if value == "-" {
        let mut buf = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)?;
        return Ok(buf.trim_end().to_string());
    }
    if let Some(path) = value.strip_prefix('@') {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read secret file '{path}': {e}"))?;
        return Ok(content.trim_end().to_string());
    }
    Ok(value.to_string())
}

pub async fn handle(cmd: SecretSubcommands) -> Result<(), Box<dyn std::error::Error>> {
    let store = SecretStore::new();

    match cmd {
        SecretSubcommands::Init => {
            store.ensure_key()?;
            let mut card = Card::new("SECRET STORE READY");
            card.with_badge("INITIALIZED");
            card.add_kv("dir", store.dir().display().to_string());
            card.add_kv(
                "store",
                store.dir().join("secrets.json").display().to_string(),
            );
            card.add_kv(
                "store key",
                format!("{} (0600)", store.dir().join(".secret_key").display()),
            );
            card.with_footer("Add: opn secret set <name> <val>");
            card.print();
        }
        SecretSubcommands::Set { name, value } => {
            let value = resolve_secret_input(&value)?;
            store.set(&name, &value)?;
            println!("Secret '{}' stored locally (encrypted).", name);
        }
        SecretSubcommands::List { format } => {
            let names = store.list()?;
            if format.eq_ignore_ascii_case("json") {
                println!("{}", serde_json::to_string_pretty(&names)?);
            } else if names.is_empty() {
                println!("No local secrets in {}.", store.dir().display());
            } else {
                println!(
                    "Local Secret Store — {} entr(ies) in {}:",
                    names.len(),
                    store.dir().display()
                );
                for n in names {
                    println!("  • {}  →  ********", n);
                }
            }
        }
        SecretSubcommands::Rm { name } => {
            println!(
                "{}",
                if store.remove(&name)? {
                    format!("Secret '{}' removed.", name)
                } else {
                    format!("Secret '{}' not found.", name)
                }
            );
        }
        SecretSubcommands::Path => println!("{}", store.dir().join("secrets.json").display()),
    }

    Ok(())
}
