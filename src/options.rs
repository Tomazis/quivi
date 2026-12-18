use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const FIT: [&str; 5] = [
    "Fit window",
    "Fit width",
    "Fit height",
    "Zoom 100%",
    "Custom width",
];
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub thumbnails: bool,
    pub hidden: bool,
    pub start: String,
    pub fit: usize,
    pub width: u32,
    pub custom: bool,
    pub background: [u8; 3],
    pub auto_open: bool,
    pub remember: bool,
    pub fullscreen: bool,
    pub hide_bars: bool,
    pub rtl: bool,
    pub scroll_across: bool,
    pub single: bool,
    pub jump: bool,
    pub consume: bool,
    pub portable: bool,
    pub autoplay: bool,
    pub language: usize,
    pub keys: BTreeMap<String, String>,
    pub mouse: [String; 5],
    pub threshold: f32,
    pub left_pan: bool,
    pub favorites: Vec<PathBuf>,
    pub marks: Vec<PathBuf>,
    pub zoom_click: bool,
    pub cache: usize,
    pub hide_files: bool,
    pub spread: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            thumbnails: true,
            hidden: false,
            start: String::new(),
            fit: 0,
            width: 1200,
            custom: false,
            background: [17, 19, 23],
            auto_open: true,
            remember: false,
            fullscreen: false,
            hide_bars: false,
            rtl: false,
            scroll_across: false,
            single: false,
            jump: false,
            consume: false,
            portable: false,
            autoplay: true,
            language: 0,
            keys: default_keys(),
            mouse: [
                "None",
                "None",
                "Context menu",
                "Previous image",
                "Next image",
            ]
            .map(String::from),
            threshold: 5.,
            left_pan: true,
            favorites: vec![],
            marks: vec![],
            zoom_click: false,
            cache: 256,
            hide_files: false,
            spread: false,
        }
    }
}
fn default_keys() -> BTreeMap<String, String> {
    [
        ("Right", "Next image"),
        ("Space", "Next image"),
        ("Left", "Previous image"),
        ("Home", "First image"),
        ("End", "Last image"),
        ("Ctrl+O", "Open files..."),
        ("F4", "Options..."),
        ("F5", "Refresh"),
        ("F11", "Full screen"),
        ("C", "Canvas"),
        ("M", "Metadata"),
        ("A", "Add image to layout"),
        ("0", "Reset zoom and position"),
        ("Plus", "Zoom in"),
        ("Equals", "Zoom in"),
        ("Minus", "Zoom out"),
        ("Ctrl+W", "Fit width"),
        ("Ctrl+H", "Fit height"),
        ("Ctrl+B", "Fit window"),
        ("Ctrl+E", "Show spread"),
        ("Ctrl+L", "Rotate clockwise"),
        ("Ctrl+K", "Rotate counter clockwise"),
        ("Enter", "Open selected directory"),
        ("Backspace", "Open parent"),
        ("Ctrl+Home", "Open previous sibling"),
        ("Ctrl+End", "Open next sibling"),
        ("P", "Play / pause"),
        ("Ctrl+Delete", "Delete"),
        ("Ctrl+N", "Move..."),
        ("Tab", "File list"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect()
}
pub fn chord(key: Key, m: Modifiers) -> String {
    format!(
        "{}{}{}{}",
        if m.ctrl { "Ctrl+" } else { "" },
        if m.alt { "Alt+" } else { "" },
        if m.shift && key != Key::Plus {
            "Shift+"
        } else {
            ""
        },
        key.name()
    )
}
fn path(portable: bool) -> Option<PathBuf> {
    if portable {
        Some(
            std::env::current_exe()
                .ok()?
                .with_file_name("quivi-settings.json"),
        )
    } else {
        Some(preference()?.with_file_name("settings.json"))
    }
}
pub fn load() -> Options {
    for portable in [true, false] {
        if let Some(mut o) = path(portable)
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Options>(&b).ok())
        {
            o.fit = o.fit.min(FIT.len() - 1);
            o.cache = o.cache.clamp(1, 10000);
            o.portable = portable;
            return o;
        }
    }
    let mut o = Options::default();
    if let Some(p) = preference() {
        o.zoom_click = std::fs::read_to_string(&p).ok().as_deref() == Some("zoom");
        if let Some(n) = std::fs::read_to_string(p.with_file_name("canvas-cache.txt"))
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
        {
            o.cache = n.clamp(1, 10000)
        }
    }
    o
}
impl Options {
    pub fn save(&self) -> Result<()> {
        let path = path(self.portable).ok_or("Settings folder not found")?;
        let dir = path.parent().unwrap();
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.persist(path)?;
        Ok(())
    }
}
const LANG: [&str; 7] = [
    "English",
    "Deutsch",
    "Polski",
    "Português (Brasil)",
    "Русский",
    "Español (Chile)",
    "Español (México)",
];
macro_rules! po {
    ($code:literal) => {
        include_str!(concat!("../localization/", $code, "/LC_MESSAGES/quivi.po"))
    };
}
pub fn tr(lang: usize, label: &str) -> String {
    use std::sync::OnceLock;
    static MAP: OnceLock<Vec<BTreeMap<String, String>>> = OnceLock::new();
    if lang == 0 {
        return label.into();
    }
    let tables = MAP.get_or_init(|| {
        [
            po!("de_DE"),
            po!("pl_PL"),
            po!("pt_BR"),
            po!("ru_RU"),
            po!("es_CL"),
            po!("es_MX"),
        ]
        .iter()
        .map(|src| {
            let mut map = BTreeMap::new();
            let mut key = String::new();
            for line in src.lines() {
                if let Some(s) = line.strip_prefix("msgid ") {
                    key = s.trim_matches('"').replace('&', "");
                }
                if let Some(s) = line.strip_prefix("msgstr ") {
                    let v = s.trim_matches('"').replace('&', "");
                    if !key.is_empty() && !v.is_empty() {
                        map.insert(key.clone(), v);
                    }
                }
            }
            map
        })
        .collect()
    });
    let key = match label {
        "Next image" => "Select/Open next",
        "Previous image" => "Select/Open previous",
        "Open folder..." => "Open directory...",
        "Copy image" => "Copy",
        "Copy file path" => "Copy path",
        _ => label,
    };
    tables
        .get(lang - 1)
        .and_then(|m| m.get(key))
        .cloned()
        .unwrap_or_else(|| label.into())
}
#[derive(Default)]
pub struct Dialog {
    pub draft: Option<Options>,
    tab: usize,
    command: String,
    capture: bool,
}
impl State {
    pub fn tr(&self, label: &str) -> String {
        tr(self.opts.language, label)
    }
    pub fn persist(&mut self) {
        self.opts.fullscreen = self.opts.remember && self.full;
        if self.opts != self.saved {
            match self.opts.save() {
                Ok(()) => {
                    if self.saved.portable && !self.opts.portable {
                        if let Some(p) = path(true) {
                            if let Err(e) = std::fs::remove_file(p) {
                                self.message = e.to_string()
                            }
                        }
                    }
                }
                Err(e) => self.message = format!("Could not save settings. {e}"),
            }
            self.saved = self.opts.clone();
        }
    }
    pub fn options_dialog(&mut self, ctx: &Context) {
        if !self.settings {
            self.dialog = Dialog::default();
            return;
        }
        let dialog = &mut self.dialog;
        let o = dialog.draft.get_or_insert_with(|| self.opts.clone());
        let lang = o.language;
        let t = |s: &str| tr(lang, s);
        let mut apply = false;
        let mut cancel = false;
        Window::new(if lang == 0 {
            "Settings".into()
        } else {
            t("Options...")
        })
        .id(Id::new("options"))
        .open(&mut self.settings)
        .collapsible(false)
        .default_width(510.)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["Viewing", "Keys", "Mouse", "Language"].iter().enumerate() {
                    if ui.selectable_value(&mut dialog.tab, i, t(label)).clicked() {
                        dialog.capture = false
                    }
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt(dialog.tab)
                .max_height((ctx.screen_rect().height() - 190.).max(190.))
                .show(ui, |ui| {
                    settings_tab(
                        ui,
                        ctx,
                        o,
                        dialog.tab,
                        &mut dialog.command,
                        &mut dialog.capture,
                    );
                });
            ui.separator();
            ui.horizontal(|ui| {
                apply = ui.button(t("OK")).clicked();
                cancel = ui.button(t("Cancel")).clicked();
            });
        });
        if apply {
            let refresh = o.hidden != self.opts.hidden;
            self.opts = o.clone();
            self.zoom_click = o.zoom_click;
            self.canvas_cache.limit = o.cache;
            self.fit = o.fit;
            self.reset();
            self.player = Default::default();
            if refresh {
                self.rescan()
            }
        }
        if apply || cancel || !self.settings {
            self.settings = false;
            self.dialog = Dialog::default()
        }
    }
}
fn settings_tab(
    ui: &mut Ui,
    ctx: &Context,
    o: &mut Options,
    tab: usize,
    command_name: &mut String,
    capture: &mut bool,
) {
    let lang = o.language;
    let t = |s: &str| tr(lang, s);
    match tab {
        0 => {
            ui.horizontal(|ui| {
                ComboBox::from_label(t("Fit"))
                    .selected_text(t(FIT[o.fit]))
                    .show_ui(ui, |ui| {
                        for (i, label) in FIT.iter().enumerate() {
                            ui.selectable_value(&mut o.fit, i, t(label));
                        }
                    });
                if o.fit == 4 {
                    ui.add(DragValue::new(&mut o.width).range(1..=50000).suffix(" px"));
                }
            });
            ui.label(t("Start directory"));
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut o.start);
                if ui.button(t("Browse...")).clicked() {
                    if let Some(dir) = FileDialog::new().pick_folder() {
                        o.start = dir.display().to_string()
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut o.custom, t("Background color"));
                if ui.color_edit_button_srgb(&mut o.background).changed() {
                    o.custom = true
                }
            });
            ui.separator();
            for (flag, label) in [
                (&mut o.thumbnails, "Thumbnails"),
                (&mut o.hidden, "Hidden files"),
                (&mut o.autoplay, "Play animated images automatically"),
                (&mut o.hide_bars, "Hide menu and status on full screen"),
                (
                    &mut o.auto_open,
                    "Open first image of the folder automatically",
                ),
                (
                    &mut o.portable,
                    "Portable mode (save settings inside the program folder)",
                ),
                (&mut o.remember, "Remember full screen on close"),
                (&mut o.rtl, "View images right-to-left"),
                (
                    &mut o.scroll_across,
                    "Scroll pages with the wheel, then across at the edge (Ctrl+wheel to zoom)",
                ),
                (&mut o.consume, "Delete placeholders when opening"),
                (&mut o.single, "Only allow a single placeholder"),
                (
                    &mut o.jump,
                    "Automatically jump to placeholder page on open",
                ),
            ] {
                ui.checkbox(flag, t(label));
            }
            ui.separator();
            ui.strong("Double-click an open image to");
            ui.radio_value(&mut o.zoom_click, false, "Return to canvas");
            ui.radio_value(&mut o.zoom_click, true, "Toggle between 2× and fit");
            ui.horizontal(|ui| {
                ui.strong("Canvas cache");
                ui.add(
                    DragValue::new(&mut o.cache)
                        .range(1..=10000)
                        .suffix(" images"),
                );
            });
            ui.weak("Visible images stay loaded. Texture budget: 512 MiB.");
        }
        1 => {
            if (*command_name).is_empty() {
                (*command_name) = "Next image".into()
            }
            ui.strong(t("Commands"));
            ScrollArea::vertical()
                .id_salt("commands")
                .max_height(190.)
                .show(ui, |ui| {
                    for &(group, commands) in crate::commands::MENU {
                        for &command in commands.iter().filter(|c| !c.is_empty()) {
                            if ui
                                .selectable_value(
                                    &mut (*command_name),
                                    command.into(),
                                    format!("{}  /  {}", t(group), t(command)),
                                )
                                .clicked()
                            {
                                *capture = false
                            }
                        }
                    }
                });
            ui.separator();
            let mut remove = None;
            for (k, _) in o.keys.iter().filter(|(_, v)| **v == (*command_name)) {
                ui.horizontal(|ui| {
                    ui.label(k);
                    if ui.button(t("Remove")).clicked() {
                        remove = Some(k.clone())
                    }
                });
            }
            if let Some(k) = remove {
                o.keys.remove(&k);
            }
            if ui
                .button(if *capture {
                    "Press a key…".into()
                } else {
                    t("New shortcut")
                })
                .clicked()
            {
                *capture = true
            }
            if *capture {
                if let Some(k) = ctx.input(|i| {
                    i.events.iter().find_map(|e| {
                        if let Event::Key {
                            key,
                            modifiers,
                            pressed: true,
                            repeat: false,
                            ..
                        } = e
                        {
                            Some(chord(*key, *modifiers))
                        } else {
                            None
                        }
                    })
                }) {
                    if !matches!(k.as_str(), "Escape" | "Ctrl+C" | "Ctrl+V") {
                        o.keys.insert(k, (*command_name).clone());
                    }
                    *capture = false;
                }
            }
            ui.weak("Assigning a shortcut replaces its previous action. Ctrl+C and Ctrl+V are reserved.");
            if ui.button(t("Reset all to defaults")).clicked() {
                o.keys = default_keys()
            }
        }
        2 => {
            for (i, label) in [
                "Left click",
                "Middle click",
                "Right click",
                "Aux1 click",
                "Aux2 click",
            ]
            .iter()
            .enumerate()
            {
                ComboBox::from_label(t(label))
                    .selected_text(t(&o.mouse[i]))
                    .show_ui(ui, |ui| {
                        for &action in [
                            "None",
                            "Context menu",
                            "Next image",
                            "Previous image",
                            "Canvas",
                            "Full screen",
                            "Zoom in",
                            "Zoom out",
                            "Reset zoom and position",
                            "Play / pause",
                            "Metadata",
                            "Open parent",
                            "Open next sibling",
                            "Open previous sibling",
                        ]
                        .iter()
                        {
                            if action != "Context menu" || i == 2 {
                                ui.selectable_value(&mut o.mouse[i], action.into(), t(action));
                            }
                        }
                    });
            }
            ui.checkbox(&mut o.left_pan, "Pan with the left mouse button");
            ui.horizontal(|ui| {
                ui.label(t("Threshold:"));
                ui.add(
                    DragValue::new(&mut o.threshold)
                        .range(0.0..=50.)
                        .suffix(" px"),
                );
            });
            ui.weak("Ctrl-drag an image to transfer the file. Middle-drag always pans.");
        }
        _ => {
            for (i, label) in LANG.iter().enumerate() {
                ui.radio_value(&mut o.language, i, *label);
            }
            ui.weak("Quivi translations cover classic commands. Untranslated labels use English.");
        }
    }
}
