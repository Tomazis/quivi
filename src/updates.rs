use super::*;
use std::os::windows::process::CommandExt;
use std::process::Command;
const RELEASES: &str = "https://github.com/Tomazis/quivi/releases";
type Check = std::result::Result<Option<String>, String>;
#[derive(Default)]
pub struct Updates {
    pub open: bool,
    started: bool,
    pending: Option<mpsc::Receiver<Check>>,
    result: Option<Check>,
}
fn version(tag: &str) -> Option<Vec<u32>> {
    tag.trim_start_matches("rust-")
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}
fn latest(data: &[u8]) -> Check {
    let entries: Vec<serde_json::Value> =
        serde_json::from_slice(data).map_err(|error| error.to_string())?;
    let installed = version(env!("CARGO_PKG_VERSION")).unwrap();
    Ok(entries
        .iter()
        .filter(|entry| entry["prerelease"] == false && entry["draft"] == false)
        .filter(|entry| {
            entry["assets"].as_array().is_some_and(|assets| {
                assets
                    .iter()
                    .any(|asset| asset["name"] == "Quivi-Setup.exe")
            })
        })
        .filter_map(|entry| entry["tag_name"].as_str())
        .filter_map(|tag| Some((version(tag)?, tag)))
        .filter(|(number, _)| number > &installed)
        .max()
        .map(|(_, tag)| tag.to_owned()))
}
fn fetch() -> Check {
    let curl = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or("Windows directory unavailable")?
        .join("System32/curl.exe");
    let output = Command::new(curl)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "15",
            "--max-filesize",
            "4000000",
            "https://api.github.com/repos/Tomazis/quivi/releases",
        ])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    latest(&output.stdout)
}
impl Updates {
    pub fn check(&mut self, ctx: &Context, interactive: bool) {
        self.open |= interactive;
        if self.pending.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        self.result = None;
        let context = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(fetch());
            context.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &Context, opts: &mut options::Options) {
        if !self.started {
            self.started = true;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if opts.automatic_updates && now.saturating_sub(opts.checked_at) > 86400 {
                opts.checked_at = now;
                self.check(ctx, false)
            }
        }
        if let Some(Ok(result)) = self.pending.as_ref().map(|receiver| receiver.try_recv()) {
            self.open |= matches!(result, Ok(Some(_)));
            self.result = Some(result);
            self.pending = None;
        }
        let translate = |label| options::tr(opts.language, label);
        Window::new(translate("Check for updates"))
            .open(&mut self.open)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("Quivi {}", env!("CARGO_PKG_VERSION")));
                match &self.result {
                    None => {
                        ui.spinner();
                    }
                    Some(Ok(Some(tag))) => {
                        ui.hyperlink_to(
                            format!("{} {tag}", translate("Download")),
                            format!("{RELEASES}/download/{tag}/Quivi-Setup.exe"),
                        );
                    }
                    Some(Ok(None)) => {
                        ui.label(translate("No newer Windows release found."));
                    }
                    Some(Err(message)) => {
                        ui.label(translate("Update check failed."));
                        ui.label(message);
                    }
                }
                ui.hyperlink_to(translate("Releases"), RELEASES);
            });
    }
}
#[test]
fn release_filter() {
    let releases=br#"[{"draft":false,"prerelease":false,"tag_name":"v9.10.0","assets":[{"name":"Quivi-Setup.exe"}]},{"tag_name":"v99.1.1","assets":[]}]"#;
    assert_eq!(latest(releases).unwrap().as_deref(), Some("v9.10.0"));
}
