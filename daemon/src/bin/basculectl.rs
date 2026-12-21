// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! basculectl: support tool (§3.11).
//!
//! Exit codes: 0 success, 1 error, 2 permission denied, 3 nothing pending.
//! Output in English, or in French when the locale is French (`LC_ALL`, `LC_MESSAGES`, LANG).

use std::collections::HashMap;
use std::process::ExitCode;

use bascule::{iface, settings, state, system};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use zbus::{OwnedVariant, Variant};

const EXIT_OK: u8 = 0;
const EXIT_ERROR: u8 = 1;
const EXIT_DENIED: u8 = 2;
const EXIT_NOTHING: u8 = 3;

/// `println!` that ends quietly when standard output is closed (`basculectl config | grep -q …`,
/// `| head`): `println!` would panic there, and `panic = "abort"` would dump core.
macro_rules! out {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(e) = writeln!(std::io::stdout(), $($arg)*) {
            if e.kind() != std::io::ErrorKind::BrokenPipe {
                eprintln!("{}: {e}", tr("Error", "Erreur"));
                std::process::exit(EXIT_ERROR.into());
            }
            std::process::exit(EXIT_OK.into());
        }
    }};
}

/// French output when the message locale is French (first set of `LC_ALL`, `LC_MESSAGES`, LANG;
/// LANGUAGE, a list of preferred languages, comes first when set).
fn french() -> bool {
    let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    let lang = var("LANGUAGE")
        .and_then(|l| l.split(':').next().map(str::to_owned))
        .or_else(|| var("LC_ALL"))
        .or_else(|| var("LC_MESSAGES"))
        .or_else(|| var("LANG"))
        .unwrap_or_default();
    lang.starts_with("fr")
}

/// Text in the output language.
fn tr(en: &'static str, fr: &'static str) -> &'static str {
    if french() { fr } else { en }
}

/// Message of a named daemon error in French (the daemon answers in English).
fn french_error(name: &str) -> Option<&'static str> {
    Some(match name.rsplit('.').next()? {
        "TooManyRequests" => "Trop de demandes : réessayez plus tard.",
        "NotAuthorized" => "Action réservée au groupe du support.",
        "InvalidReason" => "Motif attendu : numéro de ticket (ex. INC-123456).",
        "NothingPending" => "Aucune mise à jour ou échéance en cours.",
        "OutOfWindow" => "La date doit être postérieure à l'échéance en cours (pour rapprocher : reboot-soon).",
        "AlreadyExtended" => "Une dérogation a déjà été accordée pour cette échéance.",
        _ => return None,
    })
}

/// Methods of the interface; properties are read in one call (`GetAll`), whatever their list.
#[zbus::proxy(
    interface = "fr.giubai.Bascule1",
    default_service = "fr.giubai.Bascule1",
    default_path = "/fr/giubai/Bascule1"
)]
trait Bascule {
    fn get_history(&self) -> zbus::Result<Vec<HashMap<String, OwnedVariant>>>;
    fn extend(&self, until: u64, reason: &str) -> zbus::Result<()>;
    fn reboot_soon(&self, reason: &str) -> zbus::Result<()>;
}

/// `--version`: version, copyright, license and absence of warranty (GPL v3, §0 and §5 d).
const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    "\nCopyright (C) 2026 Anthony Bailly\n",
    "License GPLv3+: GNU GPL version 3 or later <https://gnu.org/licenses/gpl.html>.\n",
    "This is free software: you are free to change and redistribute it.\n",
    "There is NO WARRANTY, to the extent permitted by law.\n",
    "Source: https://github.com/giubai-git/bascule",
);

#[derive(Parser)]
#[command(
    name = "basculectl",
    about = "System updates: status and support actions (Bascule).",
    version,
    long_version = LONG_VERSION
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Status, deadline, schedule, check
    Status {
        /// JSON output (stable fields)
        #[arg(long)]
        json: bool,
    },
    /// Update history
    History {
        /// JSON output (stable fields)
        #[arg(long)]
        json: bool,
    },
    /// Effective daemon settings
    Config {
        /// JSON output (stable fields)
        #[arg(long)]
        json: bool,
    },
    /// Extension: pushes the deadline back (support group)
    Extend {
        // Help text given as an attribute: rustdoc would read the brackets as a link
        #[arg(value_parser = parse_date, help = "YYYY-MM-DD [HH:MM]")]
        date: u64,
        /// Ticket number (e.g. INC-123456)
        #[arg(long)]
        reason: String,
    },
    /// Restart within the notice delay (support group)
    RebootSoon {
        /// Ticket number (e.g. INC-123456)
        #[arg(long)]
        reason: String,
    },
}

fn parse_date(value: &str) -> Result<u64, String> {
    let tz = system::read_local_tz().unwrap_or(jiff::tz::TimeZone::UTC);
    let civil = ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"]
        .iter()
        .find_map(|f| jiff::civil::DateTime::strptime(f, value).ok())
        .or_else(|| jiff::civil::Date::strptime("%Y-%m-%d", value).ok().map(|d| d.at(0, 0, 0, 0)));
    civil
        .and_then(|c| tz.to_ambiguous_zoned_datetime(c).compatible().ok())
        .map(|z| system::non_negative(z.timestamp().as_second()))
        .ok_or_else(|| tr("expected date: YYYY-MM-DD [HH:MM]", "date attendue : AAAA-MM-JJ [HH:MM]").to_owned())
}

/// D-Bus value -> JSON, whatever its type (dictionaries and lists of dictionaries included:
/// `items` of `Release` and of the history).
fn plain(v: &Variant<'_>) -> Value {
    match v {
        Variant::Bool(b) => json!(b),
        Variant::U8(n) => json!(n),
        Variant::I16(n) => json!(n),
        Variant::U16(n) => json!(n),
        Variant::I32(n) => json!(n),
        Variant::U32(n) => json!(n),
        Variant::I64(n) => json!(n),
        Variant::U64(n) => json!(n),
        Variant::F64(n) => json!(n),
        Variant::Str(s) => json!(s.as_str()),
        Variant::Signature(s) => json!(s.to_string()),
        Variant::ObjectPath(p) => json!(p.as_str()),
        Variant::Variant(inner) => plain(inner),
        Variant::Array(a) => Value::Array(a.inner().iter().map(plain).collect()),
        Variant::Dict(d) => Value::Object(
            d.iter()
                .map(|(k, v)| {
                    (if let Variant::Str(s) = k { s.as_str().to_owned() } else { format!("{k:?}") }, plain(v))
                })
                .collect(),
        ),
        Variant::Structure(s) => Value::Array(s.fields().iter().map(plain).collect()),
        Variant::Fd(_) => Value::Null,
    }
}

fn plain_dict(d: &HashMap<String, OwnedVariant>) -> Value {
    Value::Object(d.iter().map(|(k, v)| (k.clone(), plain(v))).collect())
}

fn local(ts: u64) -> String {
    if ts == 0 {
        return "—".into();
    }
    let t = i64::try_from(ts)
        .ok()
        .and_then(|s| jiff::Timestamp::from_second(s).ok())
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    t.to_zoned_datetime(system::read_local_tz().unwrap_or(jiff::tz::TimeZone::UTC))
        .strftime(tr("%Y-%m-%d %H:%M", "%d/%m/%Y %H:%M"))
        .to_string()
}

async fn proxy() -> zbus::Result<BasculeProxy<'static>> {
    BasculeProxy::new(&system::connect().await?).await
}

/// Every published property, in one call (`--json`: property names as keys).
async fn properties() -> zbus::Result<Value> {
    let props = zbus::fdo::PropertiesProxy::builder(&system::connect().await?)
        .destination(iface::BUS_NAME)
        .path(iface::OBJECT_PATH)
        .build()
        .await?;
    let all = props.get_all(zbus::names::InterfaceName::from_static_str_unchecked(iface::INTERFACE)).await?;
    Ok(plain_dict(&all.into_iter().collect()))
}

async fn status(json_out: bool) -> zbus::Result<u8> {
    let data = properties().await?;
    let at = |k: &str| local(data[k].as_u64().unwrap_or(0));
    if json_out {
        out!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
    } else {
        let rel = &data["Release"];
        let pending = data["Pending"].as_bool().unwrap_or(false);
        let line = |en: &'static str, fr: &'static str, value: &str| out!("{:<18}: {value}", tr(en, fr));
        let phase = data["Phase"].as_str().unwrap_or("");
        line(
            "Pending",
            "En attente",
            &format!("{} (phase {phase})", if pending { tr("yes", "oui") } else { tr("no", "non") }),
        );
        let security = if rel["security"].as_bool().unwrap_or(false) { tr(" (security)", " (sécurité)") } else { "" };
        line(
            "Version",
            "Version",
            &format!("{}{security}", rel["version"].as_str().filter(|v| !v.is_empty()).unwrap_or("—")),
        );
        line("Since", "Depuis", &at("PendingSince"));
        line("Deadline", "Échéance", &at("Deadline"));
        line("Planned restart", "Redémarrage prévu", &at("RebootAt"));
        line("Schedule", "Planification", &at("Scheduled"));
        line("Extension", "Dérogation", &at("ExtendedUntil"));
        line("Check", "Contrôle", data["BootCheck"].as_str().unwrap_or(""));
        let enforced = data["Enforced"].as_bool().unwrap_or(true);
        line("Mode", "Mode", if enforced { tr("enforced", "appliqué") } else { "observation" });
        if let Err(reason) = system::read_local_tz() {
            let hint = tr("hours in UTC, see the tz-fallback event", "heures en UTC, voir l'événement tz-fallback");
            line("Time zone", "Fuseau", &format!("{} ({reason}): {hint}", tr("unreadable", "illisible")));
        }
    }
    Ok(if data["Pending"].as_bool().unwrap_or(false) { EXIT_OK } else { EXIT_NOTHING })
}

async fn history(json_out: bool) -> zbus::Result<u8> {
    let entries: Vec<Value> = proxy().await?.get_history().await?.iter().map(plain_dict).collect();
    if json_out {
        out!("{}", serde_json::to_string_pretty(&entries).unwrap_or_default());
        return Ok(EXIT_OK);
    }
    for e in &entries {
        let id = e["id"].as_str().unwrap_or("");
        out!(
            "{}  {:<14} {:<12} {}",
            local(e["time"].as_u64().unwrap_or(0)),
            e["version"].as_str().filter(|v| !v.is_empty()).unwrap_or("—"),
            e["reason"].as_str().unwrap_or(""),
            id.rsplit('/').next().unwrap_or(id)
        );
        for note in e["items"].as_array().into_iter().flatten() {
            out!("    • {}", note["title"].as_str().unwrap_or(""));
            if let Some(d) = note["description"].as_str().filter(|d| !d.is_empty()) {
                out!("      {d}");
            }
        }
    }
    Ok(EXIT_OK)
}

fn config(json_out: bool) -> u8 {
    let path = system::test_env("BASCULE_CONFIG").unwrap_or_else(|| settings::CONFIG_PATH.into());
    let (s, problems) = settings::parse(state::read_bytes(&path, state::MAX_FILE_BYTES).as_deref());
    let data = json!({ "settings": settings::as_json(&s), "invalid": problems });
    if json_out {
        out!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
    } else {
        for (section, values) in data["settings"].as_object().into_iter().flatten() {
            out!("[{section}]");
            for (key, value) in values.as_object().into_iter().flatten() {
                out!("  {key} = {value}");
            }
        }
        if !problems.is_empty() {
            out!(
                "{}: {}",
                tr("Faulty keys (defaults used)", "Clés fautives (valeurs par défaut)"),
                problems.join(", ")
            );
        }
    }
    EXIT_OK
}

/// Support action: named daemon error -> exit code.
fn act(result: zbus::Result<()>) -> u8 {
    match result {
        Ok(()) => EXIT_OK,
        Err(zbus::Error::MethodError(name, message, _)) => {
            let text = (if french() { french_error(name.as_str()) } else { None }).map(str::to_owned);
            eprintln!("{}", text.or(message).unwrap_or_else(|| name.to_string()));
            match name.as_str() {
                n if n.ends_with(".NotAuthorized") => EXIT_DENIED,
                n if n.ends_with(".NothingPending") => EXIT_NOTHING,
                _ => EXIT_ERROR,
            }
        }
        Err(e) => {
            eprintln!("{}: {e}", tr("Error", "Erreur"));
            EXIT_ERROR
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match cli.cmd {
        Cmd::Status { json } => status(json).await,
        Cmd::History { json } => history(json).await,
        Cmd::Config { json } => Ok(config(json)),
        Cmd::Extend { date, reason } => match proxy().await {
            Ok(p) => Ok(act(p.extend(date, &reason).await)),
            Err(e) => Err(e),
        },
        Cmd::RebootSoon { reason } => match proxy().await {
            Ok(p) => Ok(act(p.reboot_soon(&reason).await)),
            Err(e) => Err(e),
        },
    };
    ExitCode::from(code.unwrap_or_else(|e| {
        eprintln!("{}: {e}", tr("Error", "Erreur"));
        EXIT_ERROR
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn command_line() {
        Cli::command().debug_assert();
        let long = Cli::command().render_long_version();
        assert!(long.starts_with(concat!("basculectl ", env!("CARGO_PKG_VERSION"), "\n")));
        assert!(long.contains("GPLv3+") && long.contains("NO WARRANTY"));
    }
}
