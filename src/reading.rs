use super::*;
pub const PAN: &[&str] = &[
    "Pan up",
    "Pan down",
    "Pan left",
    "Pan right",
    "Page up",
    "Page down",
    "Page left",
    "Page right",
    "Top edge",
    "Bottom edge",
    "Left edge",
    "Right edge",
    "Context menu",
];
#[derive(Default)]
pub struct Reading {
    pub start: bool,
    pub viewport: Vec2,
    pub limits: Vec2,
    pub shift: f32,
    pub edge_steps: i32,
    pub context: Option<(Pos2, PathBuf)>,
    pub idle_since: f64,
    pub theme: Option<Theme>,
    pub panning: bool,
}
impl State {
    pub fn appearance(&mut self, ctx: &Context) {
        let theme = match self.opts.theme {
            0 => ctx.system_theme().unwrap_or(Theme::Dark),
            1 => Theme::Light,
            _ => Theme::Dark,
        };
        if self.reading.theme != Some(theme) {
            self.reading.theme = Some(theme);
            ctx.set_theme(theme);
            let mut visuals = match theme {
                Theme::Light => Visuals::light(),
                Theme::Dark => Visuals::dark(),
            };
            if theme == Theme::Dark {
                visuals.panel_fill = Color32::from_rgb(28, 31, 36);
                visuals.widgets.inactive.bg_fill = Color32::from_rgb(44, 49, 56);
                visuals.selection.bg_fill = Color32::from_rgb(34, 99, 125)
            }
            ctx.set_visuals(visuals);
        }
    }
    pub fn idle_pointer(&mut self, ctx: &Context, hovered: bool) {
        let now = ctx.input(|input| input.time);
        if !hovered || ctx.input(|input| !input.events.is_empty() || input.pointer.any_down()) {
            self.reading.idle_since = now;
        } else if self.opts.cursor_delay > 0 {
            let remaining = self.opts.cursor_delay as f64 - (now - self.reading.idle_since);
            if remaining <= 0. {
                ctx.set_cursor_icon(CursorIcon::None)
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            }
        }
    }
    pub fn move_page(&mut self, cmd: &str) {
        let Some(index) = PAN.iter().position(|label| *label == cmd) else {
            return;
        };
        if index >= 12 {
            return;
        }
        let axis = if index % 4 < 2 { 1 } else { 0 };
        let sign = if index % 2 == 0 { 1. } else { -1. };
        let distance = match index / 4 {
            0 => 40.,
            1 => self.reading.viewport[axis] * 0.85,
            _ => self.reading.viewport[axis],
        };
        if self.board || self.opts.webtoon {
            let mut delta = Vec2::ZERO;
            delta[axis] = distance * sign;
            self.pan += delta;
            self.canvas_cache.pan(delta);
        } else {
            let limit = self.reading.limits[axis];
            let offset = if axis == 0 { self.reading.shift } else { 0. };
            self.pan[axis] = if index >= 8 {
                limit * sign - offset
            } else {
                scroll_horizontal(self.pan[axis], distance * sign, limit, offset)
            };
        }
    }
    pub fn adjust_page(
        &mut self,
        limits: Vec2,
        shift: f32,
        vertical: f32,
        horizontal: f32,
        wheel: f32,
    ) {
        self.reading.limits = limits;
        self.reading.shift = shift;
        let direction = if self.opts.rtl { -1. } else { 1. };
        if self.reading.start {
            if self.opts.rtl || self.opts.scroll_across || self.opts.half_width {
                self.pan = vec2(direction * limits.x - shift, limits.y)
            }
            self.reading.start = false;
        }
        let mut across = horizontal;
        if vertical != 0. {
            let target = self.pan.y.clamp(-limits.y, limits.y) + vertical;
            self.pan.y = target.clamp(-limits.y, limits.y);
            let overflow = target - self.pan.y;
            if overflow == 0. {
                self.reading.edge_steps = 0
            } else if self.opts.scroll_across {
                if wheel != 0. {
                    let step = wheel.signum() as i32;
                    if self.reading.edge_steps.signum() != step {
                        self.reading.edge_steps = 0
                    }
                    self.reading.edge_steps = self.reading.edge_steps.saturating_add(step);
                }
                if self.reading.edge_steps.abs() >= 3 || limits.y == 0. {
                    across += overflow * direction
                }
            }
        }
        if across != 0. {
            self.pan.x = scroll_horizontal(self.pan.x, across, limits.x, shift);
        }
    }
    pub fn image_context(&mut self, ctx: &Context) {
        let Some((position, target)) = self.reading.context.clone() else {
            return;
        };
        if self.files.is_empty() {
            self.reading.context = None;
            return;
        }
        let group = self.board
            && self.manager.selection.paths.len() > 1
            && self.manager.selection.paths.contains(&target);
        let mut action = None;
        let popup = Area::new(Id::new("image-context"))
            .order(Order::Foreground)
            .fixed_pos(position)
            .movable(false)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(162.);
                    ui.vertical_centered_justified(|ui| {
                        if group {
                            if self.manager.selection.paths.len() == 2
                                && ui.button(self.tr("Compare")).clicked()
                            {
                                action = Some("Compare");
                            }

                            for (command, label) in [
                                ("Add image to layout", "Add selection to layout"),
                                ("Move...", "Move..."),
                                ("Delete", "Delete"),
                            ] {
                                if self.archive.is_none() || command == "Add image to layout" {
                                    if ui.button(self.tr(label)).clicked() {
                                        action = Some(command);
                                    }
                                }
                            }
                            return;
                        }
                        for label in [
                            "Canvas",
                            "Open in new tab",
                            "Metadata",
                            "Add image to layout",
                            "Split image...",
                            "Find similar",
                            "Copy image",
                            "Paste image",
                            "Copy file path",
                            "Rename...",
                            "Delete image",
                        ] {
                            if matches!(label, "Rename..." | "Delete image")
                                && self.archive.is_some()
                            {
                                continue;
                            }
                            let title = if label == "Canvas" {
                                if self.board {
                                    "Open image"
                                } else {
                                    "Return to canvas"
                                }
                            } else {
                                label
                            };
                            if ui.button(self.tr(title)).clicked() {
                                action = Some(label)
                            }
                        }
                    });
                });
            });
        if action.is_some()
            || popup.response.clicked_elsewhere()
            || ctx.input(|input| input.key_pressed(Key::Escape))
        {
            self.reading.context = None;
        }
        if let Some(command) = action {
            let Some(index) = self.files.iter().position(|path| path == &target) else {
                return;
            };
            if command == "Compare" {
                let mut selected = self
                    .files
                    .iter()
                    .filter(|path| self.manager.selection.paths.contains(*path));
                if let (Some(first), Some(second)) = (selected.next(), selected.next()) {
                    self.compare = Some([self.persisted_path(first), self.persisted_path(second)]);
                    ctx.request_repaint();
                }
                return;
            }
            if command == "Open in new tab" {
                self.new_tab = Some(self.persisted_path(&target));
                ctx.request_repaint();
                return;
            }
            if !group && (self.index != index || self.manager.selection.active) {
                if self.board {
                    self.canvas_select(index, Modifiers::NONE)
                } else {
                    self.select(index);
                }
            }
            if command == "Metadata" {
                self.info = true
            } else {
                self.command(command, ctx)
            }
        }
    }
}
pub fn fit_scale(fit: usize, total: Vec2, view: Vec2, pixels: f32, width: u32, half: bool) -> f32 {
    let base = match fit {
        1 | 6 if half => 2. * view.x / total.x,
        1 | 6 => view.x / total.x,
        2 | 7 => view.y / total.y,
        3 => 1. / pixels,
        4 | 8 => width.max(1) as f32 / pixels / total.x,
        _ => (view.x / total.x).min(view.y / total.y),
    };
    if fit >= 5 {
        base.min(1. / pixels)
    } else {
        base
    }
}
#[test]
fn reading_controls() {
    for mode in 5..=8 {
        assert_eq!(
            fit_scale(mode, vec2(20., 10.), vec2(900., 800.), 2., 800, false),
            0.5
        );
    }
    let mut state = State::default();
    state.opts.rtl = true;
    state.opts.scroll_across = true;
    state.reading.start = true;
    let limit = vec2(400., 200.);
    state.adjust_page(limit, 0., 0., 0., 0.);
    assert_eq!(state.pan, vec2(-400., 200.));
    state.move_page("Bottom edge");
    for _ in 0..2 {
        state.adjust_page(limit, 0., -50., 0., -1.)
    }
    assert_eq!(state.pan.x, -400.);
    state.adjust_page(limit, 0., -50., 0., -1.);
    assert_eq!(state.pan.x, -350.);
}
