use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const FIT: [&str; 9] = [
    "Fit window",
    "Fit width",
    "Fit height",
    "Zoom 100%",
    "Custom width",
    "Fit window if larger",
    "Fit width if larger",
    "Fit height if larger",
    "Custom width if larger",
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
    pub columns: usize,
    pub checkerboard: bool,
    pub webtoon: bool,
    pub nearest_first: bool,
    pub full_zoom_percent: u32,
    pub switch_zoom_percent: u32,
    pub preview_mib: usize,
    pub preview_side: u32,
    pub hide_files: bool,
    #[serde(default)]
    pub shortcuts_version: u8,
    pub automatic_updates: bool,
    pub checked_at: u64,
    pub move_to: Option<PathBuf>,
    pub separate: bool,
    pub theme: usize,
    pub controls_delay: u32,
    pub cursor_delay: u32,
    pub minimap: bool,
    pub toolbar: bool,
    pub spread: bool,
    pub half_width: bool,
}
impl Options {
    pub fn initial_fit(&self) -> usize {
        if self.half_width {
            1
        } else {
            self.fit
        }
    }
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
            columns: 0,
            checkerboard: true,
            webtoon: false,
            nearest_first: true,
            full_zoom_percent: 150,
            switch_zoom_percent: 200,
            preview_mib: 128,
            preview_side: 320,
            hide_files: false,
            shortcuts_version: 2,
            automatic_updates: false,
            checked_at: 0,
            move_to: None,
            separate: false,
            theme: 2,
            controls_delay: 3,
            cursor_delay: 0,
            minimap: true,
            toolbar: true,
            spread: false,
            half_width: false,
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
        ("Delete", "Delete"),
        ("Ctrl+A", "Select all"),
        ("Ctrl+Shift+N", "New folder"),
        ("F2", "Rename..."),
        ("Ctrl+N", "Move..."),
        ("Tab", "File list"),
    ]
    .into_iter()
    .map(|(shortcut, command)| (shortcut.into(), command.into()))
    .collect()
}
pub fn chord(key: Key, modifiers: Modifiers) -> String {
    format!(
        "{}{}{}{}",
        if modifiers.ctrl { "Ctrl+" } else { "" },
        if modifiers.alt { "Alt+" } else { "" },
        if modifiers.shift && key != Key::Plus {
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
        if let Some(mut options) = path(portable)
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Options>(&bytes).ok())
        {
            options.controls_delay = options.controls_delay.min(120);
            options.fit = options.fit.min(FIT.len() - 1);
            options.cache = options.cache.clamp(1, 10000);
            options.columns = options.columns.min(256);
            options.full_zoom_percent = options.full_zoom_percent.clamp(25, 6400);
            options.switch_zoom_percent = options.switch_zoom_percent.clamp(25, 6400);
            options.preview_mib = options.preview_mib.clamp(8, 8192);
            options.preview_side = options.preview_side.clamp(64, 512);
            if options.shortcuts_version == 0 {
                options.shortcuts_version = 1;
                for key in ["Delete", "Ctrl+A", "Ctrl+Shift+N"] {
                    if let Some(command) = default_keys().get(key) {
                        options
                            .keys
                            .entry(key.into())
                            .or_insert_with(|| command.clone());
                    }
                }
            }
            if options.shortcuts_version < 2 {
                options
                    .keys
                    .entry("F2".into())
                    .or_insert_with(|| "Rename...".into());
                options.shortcuts_version = 2;
            }
            options.portable = portable;
            return options;
        }
    }
    let mut options = Options::default();
    if let Some(path) = preference() {
        options.zoom_click = std::fs::read_to_string(&path).ok().as_deref() == Some("zoom");
        if let Some(limit) = std::fs::read_to_string(path.with_file_name("canvas-cache.txt"))
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
        {
            options.cache = limit.clamp(1, 10000)
        }
    }
    options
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
thread_local! {static LANGUAGE:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};}
pub fn set_language(language: usize) {
    LANGUAGE.set(language)
}
pub fn local(label: &str) -> String {
    tr(LANGUAGE.get(), label)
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
        .enumerate()
        .map(|(index, src)| {
            let mut map = BTreeMap::new();
            let mut key = String::new();
            for line in src.lines() {
                if let Some(text) = line.strip_prefix("msgid ") {
                    key = text.trim_matches('"').replace('&', "");
                }
                if let Some(text) = line.strip_prefix("msgstr ") {
                    let translation = text.trim_matches('"').replace('&', "");
                    if !key.is_empty() && !translation.is_empty() {
                        map.insert(key.clone(), translation);
                    }
                }
            }
            if index == 3 {
                for line in include_str!("../localization/ru_RU/viewer.txt").lines() {
                    if let Some((key, value)) = line.split_once('=') {
                        map.insert(key.into(), value.into());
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
        .and_then(|table| table.get(label).or_else(|| table.get(key)))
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
                        if let Some(path) = path(true) {
                            if let Err(error) = std::fs::remove_file(path) {
                                self.message = error.to_string()
                            }
                        }
                    }
                }
                Err(error) => self.message = format!("Could not save settings. {error}"),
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
        let options = dialog.draft.get_or_insert_with(|| self.opts.clone());
        let lang = options.language;
        let translate = |text: &str| tr(lang, text);
        let mut apply = false;
        let mut cancel = false;
        Window::new(if lang == 0 {
            "Settings".into()
        } else {
            translate("Options...")
        })
        .id(Id::new("options"))
        .open(&mut self.settings)
        .collapsible(false)
        .default_width(510.)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (index, label) in ["Viewing", "Keys", "Mouse", "Language"].iter().enumerate() {
                    if ui
                        .selectable_value(&mut dialog.tab, index, translate(label))
                        .clicked()
                    {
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
                        options,
                        dialog.tab,
                        &mut dialog.command,
                        &mut dialog.capture,
                    );
                });
            ui.separator();
            ui.horizontal(|ui| {
                apply = ui.button(translate("OK")).clicked();
                cancel = ui.button(translate("Cancel")).clicked();
            });
        });
        if apply {
            let refresh = options.hidden != self.opts.hidden;
            if options.fit != self.opts.fit {
                options.half_width = false;
            }
            if self.opts.columns != options.columns {
                self.camera = None;
            }
            self.opts = options.clone();
            self.zoom_click = options.zoom_click;
            self.canvas_cache.limit = options.cache;
            self.fit = options.initial_fit();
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
    options: &mut Options,
    tab: usize,
    command_name: &mut String,
    capture: &mut bool,
) {
    let lang = options.language;
    let translate = |text: &str| tr(lang, text);
    match tab {
        0 => {
            ui.horizontal(|ui| {
                ComboBox::from_label(translate("Fit"))
                    .selected_text(translate(FIT[options.fit]))
                    .show_ui(ui, |ui| {
                        for (index, label) in FIT.iter().enumerate() {
                            ui.selectable_value(&mut options.fit, index, translate(label));
                        }
                    });
                if matches!(options.fit, 4 | 8) {
                    ui.add(
                        DragValue::new(&mut options.width)
                            .range(1..=50000)
                            .suffix(" px"),
                    );
                }
            });
            ui.label(translate("Start directory"));
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut options.start);
                if ui.button(translate("Browse...")).clicked() {
                    if let Some(dir) = FileDialog::new().pick_folder() {
                        options.start = dir.display().to_string()
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut options.custom, translate("Background color"));
                if ui.color_edit_button_srgb(&mut options.background).changed() {
                    options.custom = true
                }
            });
            ui.separator();
            let themes = ["System", "Light", "Dark"];
            ComboBox::from_label(translate("Theme"))
                .selected_text(translate(themes[options.theme.min(2)]))
                .show_ui(ui, |ui| {
                    for (index, title) in themes.iter().enumerate() {
                        ui.selectable_value(&mut options.theme, index, translate(title));
                    }
                });
            ui.horizontal(|ui| {
                ui.label(translate("Hide controls after"));
                ui.add(
                    DragValue::new(&mut options.controls_delay)
                        .range(0..=120)
                        .suffix(" s"),
                );
                if options.controls_delay == 0 {
                    ui.weak(translate("Off"));
                }
            });
            ui.horizontal(|ui| {
                ui.label(translate("Hide cursor after"));
                ui.add(
                    DragValue::new(&mut options.cursor_delay)
                        .range(0..=120)
                        .suffix(" s"),
                );
                if options.cursor_delay == 0 {
                    ui.weak(translate("Off"));
                }
            });
            for (flag, label) in [
                (&mut options.toolbar, "Quick toolbar"),
                (&mut options.checkerboard, "Transparency grid"),
                (
                    &mut options.nearest_first,
                    "Load previews near the pointer first",
                ),
                (&mut options.automatic_updates, "Check for updates daily"),
                (&mut options.separate, "Separate favorites and placeholders"),
                (&mut options.thumbnails, "Thumbnails"),
                (&mut options.hidden, "Hidden files"),
                (&mut options.autoplay, "Play animated images automatically"),
                (
                    &mut options.hide_bars,
                    "Hide menu and status on full screen",
                ),
                (
                    &mut options.auto_open,
                    "Open first image of the folder automatically",
                ),
                (
                    &mut options.portable,
                    "Portable mode (save settings inside the program folder)",
                ),
                (&mut options.remember, "Remember full screen on close"),
                (&mut options.rtl, "View images right-to-left"),
                (
                    &mut options.scroll_across,
                    "Scroll pages with the wheel, then across at the edge (Ctrl+wheel to zoom)",
                ),
                (&mut options.consume, "Delete placeholders when opening"),
                (&mut options.single, "Only allow a single placeholder"),
                (
                    &mut options.jump,
                    "Automatically jump to placeholder page on open",
                ),
            ] {
                ui.checkbox(flag, translate(label));
            }
            ui.separator();
            ui.strong(local("Double-click an open image to"));
            ui.radio_value(
                &mut options.zoom_click,
                false,
                translate("Return to canvas"),
            );
            ui.radio_value(
                &mut options.zoom_click,
                true,
                translate("Toggle between 2× and fit"),
            );
            ui.horizontal(|ui| {
                ui.strong(local("Canvas cache"));
                ui.add(
                    DragValue::new(&mut options.cache)
                        .range(1..=10000)
                        .suffix(" images"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(translate("Canvas columns"));
                ui.add(DragValue::new(&mut options.columns).range(0..=256));
                if options.columns == 0 {
                    ui.weak(translate("Automatic"));
                }
            });
            ui.horizontal(|ui| {
                ui.label(translate("Full resolution from"));
                ui.add(
                    DragValue::new(&mut options.full_zoom_percent)
                        .range(25..=6400)
                        .suffix("%"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(translate("Switch canvas from"));
                ui.add(
                    DragValue::new(&mut options.switch_zoom_percent)
                        .range(25..=6400)
                        .suffix("%"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(translate("Preview cache"));
                ui.add(
                    DragValue::new(&mut options.preview_mib)
                        .range(8..=8192)
                        .suffix(" MiB"),
                );
                ui.label(translate("Long edge"));
                ui.add(
                    DragValue::new(&mut options.preview_side)
                        .range(64..=512)
                        .suffix(" px"),
                );
            });
            let estimate =
                options.preview_side as f64 * options.preview_side as f64 * 4. / 1048576.;
            ui.weak(format!(
                "{} · {:.2} MiB",
                translate("Square preview"),
                estimate
            ));
            ui.weak(local(
                "Visible images stay loaded. Full-size cache: 512 MiB.",
            ));
        }
        1 => {
            if (*command_name).is_empty() {
                (*command_name) = "Next image".into()
            }
            ui.strong(translate("Commands"));
            ScrollArea::vertical()
                .id_salt("commands")
                .max_height(190.)
                .show(ui, |ui| {
                    for &(group, commands) in crate::commands::MENU
                        .iter()
                        .chain([("Navigation", reading::PAN), ("Fit", &FIT[4..])].iter())
                    {
                        for &command in commands.iter().filter(|command| !command.is_empty()) {
                            if ui
                                .selectable_value(
                                    &mut (*command_name),
                                    command.into(),
                                    format!("{}  /  {}", translate(group), translate(command)),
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
            for (shortcut, _) in options
                .keys
                .iter()
                .filter(|(_, command)| **command == (*command_name))
            {
                ui.horizontal(|ui| {
                    ui.label(shortcut);
                    if ui.button(translate("Remove")).clicked() {
                        remove = Some(shortcut.clone())
                    }
                });
            }
            if let Some(shortcut) = remove {
                options.keys.remove(&shortcut);
            }
            if ui
                .button(if *capture {
                    translate("Press a key…")
                } else {
                    translate("New shortcut")
                })
                .clicked()
            {
                *capture = true
            }
            if *capture {
                if let Some(shortcut) = ctx.input(|input| {
                    input.events.iter().find_map(|event| {
                        if let Event::Key {
                            key,
                            modifiers,
                            pressed: true,
                            repeat: false,
                            ..
                        } = event
                        {
                            Some(chord(*key, *modifiers))
                        } else {
                            None
                        }
                    })
                }) {
                    if !matches!(shortcut.as_str(), "Escape" | "Ctrl+C" | "Ctrl+V") {
                        options.keys.insert(shortcut, (*command_name).clone());
                    }
                    *capture = false;
                }
            }
            ui.weak(local("Assigning a shortcut replaces its previous action. Ctrl+C and Ctrl+V are reserved."));
            if ui.button(translate("Reset all to defaults")).clicked() {
                options.keys = default_keys()
            }
        }
        2 => {
            for (index, label) in [
                "Left click",
                "Middle click",
                "Right click",
                "Aux1 click",
                "Aux2 click",
            ]
            .iter()
            .enumerate()
            {
                ComboBox::from_label(translate(label))
                    .selected_text(translate(&options.mouse[index]))
                    .show_ui(ui, |ui| {
                        for action in ["None"]
                            .into_iter()
                            .chain(reading::PAN.iter().copied())
                            .chain(
                                crate::commands::MENU
                                    .iter()
                                    .flat_map(|(_, actions)| actions.iter().copied()),
                            )
                            .chain(FIT[4..].iter().copied())
                            .filter(|action| !action.is_empty())
                        {
                            ui.selectable_value(
                                &mut options.mouse[index],
                                action.into(),
                                translate(action),
                            );
                        }
                    });
            }
            ui.checkbox(
                &mut options.left_pan,
                translate("Pan with the left mouse button"),
            );
            ui.horizontal(|ui| {
                ui.label(translate("Threshold:"));
                ui.add(
                    DragValue::new(&mut options.threshold)
                        .range(0.0..=50.)
                        .suffix(" px"),
                );
            });
            ui.weak(local(
                "Ctrl-drag an image to transfer the file. Middle-drag always pans.",
            ));
        }
        _ => {
            for (index, label) in LANG.iter().enumerate() {
                ui.radio_value(&mut options.language, index, *label);
            }
            ui.weak(local(
                "Quivi translations cover classic commands. Untranslated labels use English.",
            ));
        }
    }
}

#[test]
fn russian_commands() {
    let labels: Vec<_> = crate::commands::MENU
        .iter()
        .flat_map(|(group, entries)| std::iter::once(*group).chain(entries.iter().copied()))
        .chain(FIT)
        .chain(reading::PAN.iter().copied())
        .filter(|label| !label.is_empty() && tr(4, label) == *label)
        .collect();
    assert!(labels.is_empty(), "Missing Russian labels: {labels:?}");
}
