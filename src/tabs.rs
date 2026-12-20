use super::*;

// The active document lives in Viewer.state. All other slots own independent
// scans, camera positions, layouts and selections, sharing one texture cache.
pub struct Tabs {
    slots: Vec<Option<State>>,
    active: usize,
    paired: Option<usize>,
    other_rect: Option<Rect>,
    reveal: bool,
}
impl Default for Tabs {
    fn default() -> Self {
        Self {
            slots: vec![None],
            active: 0,
            paired: None,
            other_rect: None,
            reveal: false,
        }
    }
}
enum Action {
    New(Option<PathBuf>),
    Batch(Vec<PathBuf>),
    Focus(usize),
    Close(usize),
    Pair(usize),
    Single,
}

impl State {
    fn load_tab(&mut self) {
        if let Some(path) = self.deferred_open.take() {
            self.open(vec![path]);
        }
    }
    fn title(&self) -> String {
        if let Some(path) = &self.deferred_open {
            return name(path);
        }
        let path = if self.board {
            self.location().or_else(|| self.files.get(self.index))
        } else {
            self.files.get(self.index).or_else(|| self.location())
        };
        path.map(|path| name(path))
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.tr("New tab"))
    }
    fn inherit(&mut self, source: &State, fresh: bool) {
        let mut options = source.opts.clone();
        if !fresh {
            options.webtoon = self.opts.webtoon;
            options.rtl = self.opts.rtl;
            options.spread = self.opts.spread;
            options.half_width = self.opts.half_width;
            options.columns = self.opts.columns;
        }
        self.opts = options;
        self.saved = self.opts.clone();
        self.full = source.full;
        self.hide_files = source.hide_files;
        self.zoom_click = self.opts.zoom_click;
        self.canvas_cache.limit = self.opts.cache;
        if fresh {
            self.fit = self.opts.initial_fit();
            self.reset();
        }
    }
}
impl Tabs {
    fn switch(&mut self, state: &mut State, target: usize) {
        if self.active == target {
            return;
        }
        let mut next = self.slots[target].take().unwrap();
        next.inherit(state, false);
        next.load_tab();
        next.reveal = true;
        state.drag_origin = None;
        state.marquee = None;
        state.reading.context = None;
        self.slots[self.active] = Some(std::mem::replace(state, next));
        if self.paired == Some(target) {
            self.paired = Some(self.active);
        }
        self.active = target;
        self.other_rect = None;
        self.reveal = true;
    }
    fn apply(&mut self, state: &mut State, action: Action) {
        match action {
            Action::Focus(index) => self.switch(state, index),
            Action::New(path) => {
                let mut next = State::default();
                next.inherit(state, true);
                next.board = path.as_ref().is_none_or(|path| path.is_dir());
                if let Some(path) = path {
                    next.open(vec![path]);
                }
                self.slots.push(Some(next));
                self.switch(state, self.slots.len() - 1);
            }
            Action::Batch(paths) => {
                let first = self.slots.len();
                for path in paths {
                    let mut next = State::default();
                    next.inherit(state, true);
                    next.deferred_open = Some(path);
                    self.slots.push(Some(next));
                }
                if self.slots.len() > first {
                    self.paired = None;
                    self.switch(state, first);
                }
            }
            Action::Single => self.paired = None,
            Action::Pair(index) => {
                if index != self.active {
                    self.paired = Some(index)
                }
            }
            Action::Close(index) => {
                let closing = self.slots[index].as_ref().unwrap_or(state);
                if closing.saving.is_some() {
                    self.switch(state, index);
                    state.message = local("Saving…");
                    return;
                }
                if self.slots.len() == 1 {
                    let mut next = State::default();
                    next.inherit(state, true);
                    next.board = true;
                    *state = next;
                    return;
                }
                if index == self.active {
                    self.switch(
                        state,
                        self.paired
                            .unwrap_or_else(|| if index > 0 { index - 1 } else { 1 }),
                    );
                }
                self.slots.remove(index);
                if index < self.active {
                    self.active -= 1;
                }
                self.paired = self
                    .paired
                    .filter(|other| *other != index)
                    .map(|other| other - usize::from(other > index));
                self.reveal = true;
            }
        }
        self.other_rect = None;
    }
    pub fn bar(&mut self, ctx: &Context, state: &mut State) {
        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::F4)) {
            state.command("Quit", ctx);
            return;
        }
        if let Some(paths) = state.compare.take() {
            let first = self.slots.len();
            for path in paths {
                self.apply(state, Action::New(Some(path)));
                state.opts.webtoon = false;
                state.opts.spread = false;
                state.opts.half_width = false;
                state.fit = 0;
            }
            self.apply(state, Action::Pair(first));
            ctx.request_repaint();
        }
        let mut action = state.new_tab.take().map(|path| Action::New(Some(path)));
        let enabled = !state.manager.modal()
            && !state.settings
            && state.loading.is_none()
            && state.pending.is_none()
            && state.wallpaper.is_none();
        if enabled && !ctx.wants_keyboard_input() {
            ctx.input_mut(|input| {
                if input.consume_key(Modifiers::CTRL, Key::T) {
                    action = Some(Action::New(None))
                } else if input.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) {
                    action = Some(Action::Focus(
                        (self.active + self.slots.len() - 1) % self.slots.len(),
                    ))
                } else if input.consume_key(Modifiers::CTRL, Key::Tab) {
                    action = Some(Action::Focus((self.active + 1) % self.slots.len()))
                }
            });
        }
        if enabled {
            if let (Some(other), Some(rect)) = (self.paired, self.other_rect) {
                if let Some(point) = ctx.input(|input| {
                    input
                        .pointer
                        .any_pressed()
                        .then(|| input.pointer.interact_pos())
                        .flatten()
                }) {
                    if rect.contains(point)
                        && ctx
                            .layer_id_at(point)
                            .is_none_or(|layer| layer.order == Order::Background)
                    {
                        action = Some(Action::Focus(other));
                    }
                }
            }
        }
        if !(state.full && state.opts.hide_bars) {
            TopBottomPanel::top("documents").show(ctx, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        let split = self.paired.is_some();
                        let label = if split { "Single view" } else { "Side by side" };
                        let width = (ui.available_width() - 190.).max(60.);
                        ScrollArea::horizontal()
                            .id_salt("tab-strip")
                            .max_width(width)
                            .auto_shrink([true, true])
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (index, slot) in self.slots.iter().enumerate() {
                                        let document = slot.as_ref().unwrap_or(state);
                                        let title = document.title();
                                        let selected = index == self.active;
                                        let paired = self.paired == Some(index);
                                        let caption = if title.chars().count() > 26 {
                                            format!(
                                                "{}…",
                                                title.chars().take(25).collect::<String>()
                                            )
                                        } else {
                                            title.clone()
                                        };
                                        ui.push_id(index, |ui| {
                                            let tab = ui
                                                .selectable_label(
                                                    selected,
                                                    RichText::new(caption).color(if paired {
                                                        Color32::LIGHT_BLUE
                                                    } else {
                                                        ui.visuals().text_color()
                                                    }),
                                                )
                                                .on_hover_text(title);
                                            if selected && self.reveal {
                                                tab.scroll_to_me(Some(Align::Center));
                                            }
                                            if tab.middle_clicked() {
                                                action = Some(Action::Close(index))
                                            } else if tab.clicked() {
                                                action = Some(Action::Focus(index))
                                            }
                                            tab.context_menu(|ui| {
                                                if !selected
                                                    && ui.button(local("Side by side")).clicked()
                                                {
                                                    action = Some(Action::Pair(index));
                                                    ui.close_menu();
                                                }
                                                if ui.button(local("Close tab")).clicked() {
                                                    action = Some(Action::Close(index));
                                                    ui.close_menu();
                                                }
                                            });
                                            if ui
                                                .small_button("×")
                                                .on_hover_text(local("Close tab"))
                                                .clicked()
                                            {
                                                action = Some(Action::Close(index));
                                            }
                                            ui.separator();
                                        });
                                    }
                                });
                            });
                        if ui.button("+").on_hover_text(local("New tab")).clicked() {
                            action = Some(Action::New(None));
                        }
                        ui.menu_button("▾", |ui| {
                            if ui.button(local("Open files in tabs...")).clicked() {
                                ui.close_menu();
                                if let Some(paths) = FileDialog::new().pick_files() {
                                    action = Some(Action::Batch(
                                        paths
                                            .into_iter()
                                            .filter(|path| {
                                                supported(path) || archives::supported_archive(path)
                                            })
                                            .collect(),
                                    ));
                                }
                            }
                            if ui.button(local("Open folders in tabs...")).clicked() {
                                ui.close_menu();
                                if let Some(paths) = FileDialog::new().pick_folders() {
                                    action = Some(Action::Batch(paths));
                                }
                            }
                        });
                        if ui
                            .add_enabled(self.slots.len() > 1, Button::new(local(label)))
                            .clicked()
                        {
                            action = Some(if split {
                                Action::Single
                            } else {
                                Action::Pair(if self.active > 0 { self.active - 1 } else { 1 })
                            });
                        }
                    });
                });
            });
            self.reveal = false;
        }
        if let Some(action) = action {
            self.apply(state, action);
            ctx.request_repaint();
        }
    }

    pub fn panes(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        state: &mut State,
        cache: &mut Cache,
    ) -> (bool, Rect) {
        let bounds = ui.max_rect();
        let mut active = bounds;
        let mut adjusting = false;
        let mut draw =
            |cache: &mut Cache, document: &mut State, rect: Rect, index: usize, focused: bool| {
                ui.scope_builder(
                    UiBuilder::new().id_salt(("document", index)).max_rect(rect),
                    |ui| {
                        ui.set_clip_rect(rect);
                        if super::draw_document(ui, ctx, document, cache, focused) {
                            adjusting = true;
                        }
                    },
                );
            };
        if let Some(index) = self.paired {
            let mut left = bounds;
            let mut right = bounds;
            left.max.x = bounds.center().x - 2.;
            right.min.x = bounds.center().x + 2.;
            let (current, other) = if self.active < index {
                (left, right)
            } else {
                (right, left)
            };
            active = current;
            self.other_rect = Some(other);
            let secondary = self.slots[index].as_mut().unwrap();
            secondary.load_tab();
            secondary.sources.clear();
            secondary.archive_progress(ctx, false);
            secondary.poll_scan(ctx);
            secondary.watch(ctx);
            if secondary.folder_load.active() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            if std::mem::take(&mut secondary.refresh_textures) {
                cache.refresh();
            }
            if std::mem::take(&mut secondary.folder_load.changed) {
                secondary.minimap.invalidate();
            }
            if self.active < index {
                draw(cache, state, current, self.active, true);
                draw(cache, secondary, other, index, false);
            } else {
                draw(cache, secondary, other, index, false);
                draw(cache, state, current, self.active, true);
            }
            ui.painter().rect_stroke(
                current,
                2.,
                Stroke::new(1.5_f32, Color32::LIGHT_BLUE),
                StrokeKind::Inside,
            );
        } else {
            self.other_rect = None;
            draw(cache, state, bounds, self.active, true);
        }
        (adjusting, active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_panes_accept_pointer_focus_and_canvas_marquee() {
        let context = Context::default();
        let (mut cache, _) = crate::images::canvas_tests::fixture();
        let mut state = State::default();
        let mut tabs = Tabs::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 720.));
        state.check_at = f64::INFINITY;
        state.files = ["z.png", "m.png", "b.png", "a.png"]
            .map(PathBuf::from)
            .to_vec();
        state.board = true;
        state.zoom = 1.;
        state.opts.minimap = false;
        state.opts.toolbar = false;
        tabs.apply(&mut state, Action::New(None));
        state.check_at = f64::INFINITY;
        state.files = ["z.png", "m.png", "b.png", "a.png"]
            .map(PathBuf::from)
            .to_vec();
        tabs.apply(&mut state, Action::Pair(0));
        let mut frame =
            |tabs: &mut Tabs, state: &mut State, events: Vec<Event>, modifiers: Modifiers| {
                let input = RawInput {
                    screen_rect: Some(screen),
                    events,
                    modifiers,
                    ..Default::default()
                };
                let _ = context.run(input, |ctx| {
                    tabs.bar(ctx, state);
                    CentralPanel::default().show(ctx, |ui| {
                        tabs.panes(ui, ctx, state, &mut cache);
                    });
                });
            };
        let button = |pos, pressed, modifiers| Event::PointerButton {
            pos,
            pressed,
            modifiers,
            button: PointerButton::Primary,
        };
        for _ in 0..3 {
            frame(&mut tabs, &mut state, vec![], Modifiers::NONE);
        }
        let left = tabs.other_rect.unwrap();
        assert!(left.width() > 550. && left.height() > 600.);
        let start = left.center() - vec2(195., 155.);
        let end = left.center() + vec2(185., -80.);
        frame(
            &mut tabs,
            &mut state,
            vec![
                Event::PointerMoved(start),
                button(start, true, Modifiers::SHIFT),
            ],
            Modifiers::SHIFT,
        );
        assert_eq!(tabs.active, 0);
        frame(
            &mut tabs,
            &mut state,
            vec![Event::PointerMoved(end)],
            Modifiers::SHIFT,
        );
        assert!(state.marquee.is_some(), "drag lost, pan {:?}", state.pan);
        frame(
            &mut tabs,
            &mut state,
            vec![button(end, false, Modifiers::SHIFT)],
            Modifiers::SHIFT,
        );
        assert_eq!(state.manager.selection.paths.len(), 2);
        assert_eq!(state.pan, Vec2::ZERO);
        assert!(tabs.other_rect.unwrap().left() > left.right());
    }
    #[test]
    fn batch_opens_only_visible_folders() -> Result<()> {
        let first = tempfile::tempdir()?;
        let second = tempfile::tempdir()?;
        let mut tabs = Tabs::default();
        let mut state = State::default();
        tabs.apply(
            &mut state,
            Action::Batch(vec![first.path().to_owned(), second.path().to_owned()]),
        );
        assert_eq!(tabs.slots.len(), 3);
        assert!(state.board);
        assert_eq!(state.folder.as_deref(), Some(first.path()));
        assert!(tabs.slots[2].as_ref().unwrap().deferred_open.is_some());
        state.finish_scan()?;
        tabs.switch(&mut state, 2);
        state.finish_scan()?;
        assert!(state.board);
        assert_eq!(state.folder.as_deref(), Some(second.path()));
        Ok(())
    }
    #[test]
    fn compare_opens_both_files_without_losing_canvas() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let paths = ["first.png", "second.png"].map(|name| directory.path().join(name));
        for path in &paths {
            image::RgbaImage::new(4, 4).save(path)?;
        }
        let mut state = State::default();
        state.board = true;
        state.files = paths.to_vec();
        state.compare = Some(paths.clone());
        let mut tabs = Tabs::default();
        let context = Context::default();
        let _ = context.run(RawInput::default(), |ctx| tabs.bar(ctx, &mut state));
        state.finish_scan()?;
        assert_eq!(state.current().as_ref(), Some(&paths[1]));
        assert!(!state.board);
        assert_eq!(tabs.paired, Some(1));
        tabs.apply(&mut state, Action::Focus(1));
        state.finish_scan()?;
        assert_eq!(state.current().as_ref(), Some(&paths[0]));
        tabs.apply(&mut state, Action::Single);
        tabs.apply(&mut state, Action::Focus(0));
        assert!(state.board);
        assert_eq!(state.files, paths.to_vec());
        Ok(())
    }
    #[test]
    fn ctrl_f4_closes_window_with_both_tabs_intact() {
        let context = Context::default();
        let mut state = State::default();
        let mut tabs = Tabs::default();
        tabs.apply(&mut state, Action::New(None));
        tabs.apply(&mut state, Action::Pair(0));
        let input = RawInput {
            events: vec![Event::Key {
                key: Key::F4,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL,
            }],
            ..Default::default()
        };
        let output = context.run(input, |ctx| tabs.bar(ctx, &mut state));
        assert!(output.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .any(|command| matches!(command, ViewportCommand::Close)));
        assert_eq!(tabs.slots.len(), 2);
        assert_eq!(tabs.paired, Some(0));
    }
    #[test]
    fn tabs_preserve_views_and_close_either_side() {
        let mut tabs = Tabs::default();
        let mut state = State::default();
        state.board = true;
        state.zoom = 1.5;
        state.pan = vec2(100., 50.);
        state.opts.columns = 8;
        tabs.apply(&mut state, Action::New(None));
        state.board = false;
        state.opts.columns = 4;
        state.zoom = 2.;
        tabs.apply(&mut state, Action::Pair(0));
        tabs.apply(&mut state, Action::Focus(0));
        assert_eq!(tabs.paired, Some(1));
        assert_eq!(state.opts.columns, 8);
        assert_eq!(state.pan, vec2(100., 50.));
        assert_eq!(state.zoom, 1.5);
        assert!(state.board);
        tabs.apply(&mut state, Action::Close(0));
        assert_eq!(tabs.active, 0);
        assert!(tabs.paired.is_none());
        assert_eq!(state.opts.columns, 4);
        assert!(!state.board);
        assert_eq!(state.zoom, 2.);
        tabs.apply(&mut state, Action::New(None));
        tabs.apply(&mut state, Action::Pair(0));
        tabs.apply(&mut state, Action::Close(0));
        assert_eq!(tabs.active, 0);
        assert!(tabs.paired.is_none());
        assert!(state.board);
    }
}
