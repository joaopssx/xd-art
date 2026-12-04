//! The Studio mode: the sprite editor.
//!
//! This view only turns input into calls on `xd-art-doc`, `xd-art-paint` and
//! `xd-art-fmt`, and shows the result. Each open document is a [`session::Session`].

pub mod anim;
pub mod automation;
pub mod autosave;
pub mod brushes;
pub mod builtins;
pub mod canvas;
pub mod canvasdlg;
pub mod cels;
pub mod checker;
pub mod clip;
pub mod closing;
pub mod cmdpal;
pub mod colorwin;
pub mod console;
pub mod cursor;
pub mod curvedit;

pub mod dock;
pub mod field;
pub mod filterdlg;
pub mod focus;
pub mod gendlg;
pub mod genpanel;
pub mod guides;

pub mod inks;
pub mod input;
#[cfg(test)]
mod interaction_tests;
pub mod kernedit;

pub mod keyedit;
pub mod keymap;
pub mod keys;
pub mod languages;
pub mod layers;
pub mod maskdlg;
pub mod menu;
pub mod minimap;
pub mod moving;
pub mod multi;

pub mod alphadlg;
pub mod anglesdlg;
pub mod celpaldlg;
pub mod colorplot;
pub mod gradedit;
pub mod gradfilldlg;
pub mod gradmapdlg;
pub mod hueshiftdlg;
pub mod isomode;
pub mod jagsdlg;
pub mod labdlg;
pub mod linked;
pub mod mixdlg;
pub mod newdlg;
pub mod noisedlg;
pub mod noisestore;
pub mod normaldlg;
pub mod optbar;
pub mod outlinedlg;
pub mod overlays;
pub mod paltoolsdlg;
pub mod perspdlg;
pub mod profiledlg;
pub mod rampbrushdlg;
pub mod rampsui;
pub mod rampswapdlg;
pub mod repeatsdlg;
pub mod shadowdlg;
pub mod splitdlg;
pub mod timegraddlg;

pub mod copydlg;
pub mod extdlg;
pub mod griddlg;
pub mod modedlg;
pub mod panels;
pub mod picker;
pub mod pivotdlg;
pub mod prefs;
pub mod procpanel;
pub mod propdlg;
pub mod quick;
pub mod rangedlg;
pub mod recipes;
pub mod refs;
pub mod rotdlg;
pub mod scriptdlg;
pub mod scriptfmt;
pub mod scriptmenu;
pub mod scripts;
pub mod scripttools;
pub mod selecting;
pub mod session;
pub mod settings;
pub mod shapes;
pub mod sheetdlg;
pub mod slices;
pub mod slots;
pub mod status;
pub mod steps;
pub mod swatches;
pub mod textdlg;
pub mod themes;

pub mod tabs;
pub mod tagbar;
pub mod timeline;

pub mod tool;
pub mod toolbar;
pub mod welcome;
pub mod wheel;
pub mod workgrid;
pub mod xformdlg;
pub mod zoom;

use std::path::PathBuf;

use gpui::{Context, FocusHandle, PathPromptOptions, SharedString, Window, div, prelude::*, px};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::{self, Tooltip, icon_button};

use crate::shell::{self, Mode};
use keys::{
    ActualView, CloseSprite, FitView, GridView, NewSprite, OpenSprite, SaveSprite, SaveSpriteAs,
    StudioRedo, StudioUndo, ZoomInView, ZoomOutView,
};
use session::Session;

/// Studio's preferences changed; the bytes go into the config file.
pub struct PrefsChanged(pub Vec<u8>);

impl gpui::EventEmitter<PrefsChanged> for Studio {}

/// The Studio view.
pub struct Studio {
    focus: FocusHandle,
    docs: Vec<Session>,
    active: usize,
    untitled: usize,
    notice: Option<SharedString>,
    new_dialog: Option<newdlg::Dialog>,
    new_spec: newdlg::Spec,
    prefs: prefs::Prefs,
    drag: Option<panels::Drag>,
    focus_mode: bool,
    tools: input::Tools,
    input: input::Input,
    canvas_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    wheel: Option<wheel::Wheel>,
    last_pointer: gpui::Point<gpui::Pixels>,
    hover: Option<(i32, i32)>,
    /// Alt is down, which turns some tools into the picker for a press.
    alt_held: bool,
    /// Shift is down, for the selection mode shown at the pointer.
    shift_held: bool,
    /// The outline of the brush last drawn under the pointer, at the origin.
    outline_cache: std::cell::RefCell<Option<(xd_art_paint::brush::Brush, Vec<session::Segment>)>>,
    field: Option<field::Field>,
    blend_menu: bool,
    layer_menu: bool,
    picker: picker::Edit,
    picker_places: picker::Places,
    edit_bg: bool,
    recent: Vec<[u8; 4]>,
    swatch_size: f32,
    /// Swatches take the size at which the whole palette fits.
    swatch_fit: bool,
    /// A palette file read and waiting to be loaded, with its name.
    pal_load: Option<(xd_art_doc::palette::Palette, String)>,
    /// The list of built-in palettes, while open.
    builtins: Option<builtins::Picker>,
    /// The filter dialog, while open.
    filter_dlg: Option<filterdlg::FilterDialog>,
    /// The noise generator dialog, when open.
    noise_dlg: Option<noisedlg::NoiseDialog>,
    /// The hue shifting ramp editor, when open.
    hueshift_dlg: Option<hueshiftdlg::HueShiftDialog>,
    /// The ramp swap dialog, when open.
    rampswap_dlg: Option<rampswapdlg::RampSwapDialog>,
    /// The repeated regions dialog, when open.
    repeats_dlg: Option<repeatsdlg::RepeatsDialog>,
    /// The jaggies review, when open.
    jags_dlg: Option<jagsdlg::JagsDialog>,
    /// The cast shadow dialog, when open.
    shadow_dlg: Option<shadowdlg::ShadowDialog>,
    /// The perspective guides dialog, when open.
    persp_dlg: Option<perspdlg::PerspDialog>,
    /// The line angles dialog, when open.
    angles_dlg: Option<anglesdlg::AnglesDialog>,
    /// The ramp brush dialog, when open.
    rampbrush_dlg: Option<rampbrushdlg::RampBrushDialog>,
    /// The palette from pictures dialog, when open.
    celpal_dlg: Option<celpaldlg::CelPalDialog>,
    /// The coverage and mixes dialog, when open.
    mix_dlg: Option<mixdlg::MixDialog>,
    /// The palette tools dialog, when open.
    paltools_dlg: Option<paltoolsdlg::ToolsDialog>,
    /// The time gradient dialog, when open.
    time_dlg: Option<timegraddlg::TimeDialog>,
    /// The gradient outline dialog, when open.
    outline_dlg: Option<outlinedlg::OutlineDialog>,
    /// The gradient map dialog, when open.
    map_dlg: Option<gradmapdlg::MapDialog>,
    /// The gradient fill dialog, when open.
    fill_dlg: Option<gradfilldlg::FillDialog>,
    /// The gradient the gradient tools use, and its editor.
    gradient: gradedit::Editing,
    /// A drag of the perspective guides has made its first change.
    persp_dragging: bool,
    /// Isometric mode: the 2:1 grid, snapping and boxes with the rectangle tool.
    iso_mode: bool,
    /// The isometric box being drawn.
    iso_gesture: xd_art_paint::iso::Gesture,
    /// The channels dialog, when open.
    split_dlg: Option<splitdlg::SplitDialog>,
    /// The alpha tools dialog, when open.
    alpha_dlg: Option<alphadlg::AlphaDialog>,
    /// The color profile dialog, when open.
    profile_dlg: Option<profiledlg::ProfileDialog>,
    /// The color plot, when open.
    plot_dlg: Option<colorplot::PlotDialog>,
    /// The LAB blend dialog, when open.
    lab_dlg: Option<labdlg::LabDialog>,
    /// The normal map dialog, when open.
    normal_dlg: Option<normaldlg::NormalDialog>,
    /// The work grid panel is open.
    grid_panel: bool,
    /// What the preferences are filtered by.
    pref_query: String,
    /// "Reset all" was pressed and waits for yes or no.
    pref_confirm: bool,
    /// A smooth zoom step on its way: which document, the step, and when it began.
    glide: Option<(usize, zoom::Glide, std::time::Instant)>,
    /// The settings each filter was last applied with.
    filter_last: filterdlg::Last,
    /// The swatch area as last drawn.
    swatch_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    swatch_anchor: Option<usize>,
    /// How the palette sort buttons sort.
    sort: swatches::SortChoice,
    timeline_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    cel_clip: Option<cels::Copied>,
    player: anim::Player,
    playing: Option<gpui::Task<()>>,
    anim_scale: u32,
    anim_shown: std::cell::RefCell<anim::Shown>,
    onion: Option<xd_art_paint::onion::Onion>,
    tag_sel: Option<usize>,
    map_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    map_shown: std::cell::RefCell<anim::Shown>,
    dpr: f32,
    /// Size and thumbnail of recent files, read once the welcome screen shows.
    recent_info: Option<welcome::RecentInfo>,
    recent_retired: Vec<std::sync::Arc<gpui::RenderImage>>,
    key_editor: bool,
    capturing: Option<usize>,
    palette: Option<cmdpal::CommandPalette>,
    settings_open: bool,
    menu: Option<menu::Menu>,
    reveal: Option<dock::Side>,
    slice_sel: Option<usize>,
    pivot_arm: Option<usize>,
    canvas_dlg: Option<canvasdlg::CanvasDialog>,
    ext_dlg: Option<extdlg::ExtDialog>,
    sheet_dlg: Option<sheetdlg::SheetDialog>,
    grid_dlg: Option<griddlg::GridDialog>,
    copy_dlg: Option<copydlg::CopyDialog>,
    text_dlg: Option<textdlg::TextDialog>,
    rotate_dlg: Option<rotdlg::RotateDialog>,
    range_dlg: Option<rangedlg::RangeDialog>,
    mask_fit: Option<xd_art_fmt::maskfile::Picture>,
    pivot_dlg: Option<pivotdlg::PivotDialog>,
    xform_dlg: Option<xformdlg::Transform>,
    props_open: bool,
    mode_dlg: Option<modedlg::ModeDialog>,
    /// Crash reports from earlier runs, looked for when the welcome screen first shows.
    crashes: Option<Vec<PathBuf>>,
    /// The sheet export running in the background, if any.
    exporting: Option<std::sync::Arc<xd_art_fmt::split::Progress>>,
    /// The document script that is running, if one is.
    script: Option<scripts::Running>,
    /// The dialog the running script has open.
    script_dialog: Option<scriptdlg::Open>,
    /// A script waiting for its permissions to be answered.
    perm_prompt: Option<scripts::Prompt>,
    /// The scripts listening to events.
    listeners: Vec<xd_art_lua::studio::events::Listener>,
    /// What the active document showed at the last render, to see what changed.
    seen: Option<scripts::Seen>,
    /// What scripts printed, warned and failed with.
    console: console::Console,
    /// The automation server, while it is on.
    automation: Option<automation::Automation>,
    /// Running tool scripts, whose tools are in the tool bar.
    tool_scripts: Vec<xd_art_lua::studio::tooling::ToolScript>,
    /// The option values of every script tool, by script and tool, in each tool's order.
    tool_options: Vec<Vec<Vec<(String, String)>>>,
    /// The script tool in hand, by script and tool, instead of one of Studio's own.
    script_tool: Option<(usize, usize)>,
    /// A script tool's gesture in progress.
    gesture: Option<scripttools::Gesture>,
    /// Whether the Scripts menu is open.
    scripts_menu: bool,
    /// The Scripts menu's list, read the first time it opened.
    script_catalog: Option<Vec<scriptmenu::Entry>>,
    /// The permissions manager, with the store as read when it opened.
    perm_manager: Option<xd_art_lua::studio::perm::Store>,
    gen_dlg: Option<gendlg::GenDialog>,
    ref_images: refs::Loaded,
    ref_pixels: Option<refs::Pixels>,
    palgen: genpanel::PalGen,
    palgen_colors: Vec<[u8; 3]>,
    procgen: procpanel::ProcGen,
    recipes: Option<Vec<PathBuf>>,
    recipe_settings: Option<xd_art_core::settings::Settings>,
    /// Transitions off, as the app's setting says.
    pub(crate) reduced_motion: bool,
    /// The selection outline stands still.
    outline_still: bool,
    /// Harmonies turn on the painter's wheel.
    ryb_wheel: bool,
    /// The color window's color and wheel pictures.
    okwin: colorwin::State,
    /// Where keys go while the color window has them.
    okwin_keys: FocusHandle,
    /// The selection outline's width in screen pixels, 1 to 3.
    outline_width: u8,
    snap: bool,
    pan: Option<gpui::Point<gpui::Pixels>>,
    /// A zoom box being dragged, its corners in canvas coordinates.
    zoom_box: Option<((f32, f32), (f32, f32))>,
    space: bool,
    background: canvas::Background,
    custom_bg: [u8; 3],
    split: Option<tabs::Split>,
    ants: u32,
    brush_picker: bool,
    ink_picker: bool,
    custom_brushes: Vec<xd_art_paint::brush::Mask>,
    slots: slots::Slots,
    clip: Option<clip::Clip>,
    _ants: gpui::Task<()>,
    backups: Vec<autosave::Found>,
    _autosave: Option<gpui::Task<()>>,
    /// Sprays where the pointer rests while the spray is down.
    _spray: Option<gpui::Task<()>>,
}

impl Studio {
    /// An empty Studio with the preferences `saved` in the config file.
    pub fn new(saved: &[u8], cx: &mut Context<Self>) -> Self {
        // The selection outline moves a step every 150 ms, and only while there is a
        // selection to show; transitions off keeps it still.
        let ants = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                let alive = this.update(cx, |s, cx| {
                    let selected = s.doc().is_some_and(|d| d.sprite.selection().is_some());
                    if selected
                        && !s.reduced_motion
                        && !s.outline_still
                        && !xd_art_ui::theme::system_reduced_motion()
                    {
                        s.ants = s.ants.wrapping_add(1);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let prefs = prefs::Prefs::decode(saved);
        let line_angles = prefs.line_angles.clone();
        xd_art_ui::theme::size::set_scale(u32::from(prefs.settings.text_scale));
        // The language file chosen last, likewise.
        if let Some(n) = prefs.lang_file.as_deref() {
            let _ = languages::use_file(n);
        }
        // The theme of one's own chosen last: one small file, only when there is one.
        if let Some(t) = prefs
            .theme_file
            .as_deref()
            .and_then(|n| themes::load(n).ok())
        {
            themes::apply(&t, cx);
        }
        let mut studio = Self {
            focus: cx.focus_handle(),
            docs: Vec::new(),
            active: 0,
            untitled: 0,
            notice: None,
            new_dialog: None,
            new_spec: newdlg::Spec::default(),
            prefs,
            drag: None,
            focus_mode: false,
            tools: input::Tools {
                line_angles: line_angles.clone(),
                ..input::Tools::default()
            },
            input: input::Input::default(),
            canvas_bounds: std::rc::Rc::default(),
            wheel: None,
            last_pointer: gpui::Point::default(),
            hover: None,
            alt_held: false,
            shift_held: false,
            outline_cache: std::cell::RefCell::new(None),
            field: None,
            blend_menu: false,
            layer_menu: false,
            picker: picker::Edit {
                rgb: [0, 0, 0],
                hsv: (0.0, 0.0, 0.0),
            },
            picker_places: picker::Places::default(),
            edit_bg: false,
            recent: Vec::new(),
            swatch_size: 20.0,
            swatch_fit: false,
            pal_load: None,
            builtins: None,
            filter_dlg: None,
            noise_dlg: None,
            hueshift_dlg: None,
            rampswap_dlg: None,
            repeats_dlg: None,
            jags_dlg: None,
            shadow_dlg: None,
            persp_dlg: None,
            angles_dlg: None,
            rampbrush_dlg: None,
            celpal_dlg: None,
            mix_dlg: None,
            paltools_dlg: None,
            time_dlg: None,
            outline_dlg: None,
            map_dlg: None,
            fill_dlg: None,
            gradient: gradedit::Editing::default(),
            persp_dragging: false,
            iso_mode: false,
            iso_gesture: xd_art_paint::iso::Gesture::Idle,
            split_dlg: None,
            alpha_dlg: None,
            profile_dlg: None,
            plot_dlg: None,
            lab_dlg: None,
            normal_dlg: None,
            grid_panel: false,
            pref_query: String::new(),
            pref_confirm: false,
            glide: None,
            filter_last: filterdlg::Last::default(),
            swatch_bounds: std::rc::Rc::default(),
            swatch_anchor: None,
            sort: swatches::SortChoice::default(),
            timeline_bounds: std::rc::Rc::default(),
            cel_clip: None,
            player: anim::Player::default(),
            playing: None,
            anim_scale: 2,
            anim_shown: std::cell::RefCell::default(),
            onion: None,
            tag_sel: None,
            map_bounds: std::rc::Rc::default(),
            map_shown: std::cell::RefCell::default(),
            dpr: 1.0,
            recent_info: None,
            recent_retired: Vec::new(),
            key_editor: false,
            capturing: None,
            palette: None,
            settings_open: false,
            menu: None,
            reveal: None,
            slice_sel: None,
            pivot_arm: None,
            canvas_dlg: None,
            ext_dlg: None,
            sheet_dlg: None,
            grid_dlg: None,
            copy_dlg: None,
            text_dlg: None,
            rotate_dlg: None,
            range_dlg: None,
            mask_fit: None,
            pivot_dlg: None,
            xform_dlg: None,
            props_open: false,
            mode_dlg: None,
            crashes: None,
            exporting: None,
            script: None,
            script_dialog: None,
            perm_prompt: None,
            perm_manager: None,
            listeners: Vec::new(),
            seen: None,
            console: console::Console::default(),
            automation: None,
            tool_scripts: Vec::new(),
            tool_options: Vec::new(),
            script_tool: None,
            gesture: None,
            scripts_menu: false,
            script_catalog: None,
            gen_dlg: None,
            ref_images: refs::Loaded::new(),
            ref_pixels: None,
            palgen: genpanel::PalGen::default(),
            palgen_colors: Vec::new(),
            procgen: procpanel::ProcGen::default(),
            recipes: None,
            recipe_settings: None,
            reduced_motion: false,
            outline_still: false,
            ryb_wheel: false,
            okwin: colorwin::State::default(),
            okwin_keys: cx.focus_handle(),
            outline_width: 1,
            snap: true,
            pan: None,
            zoom_box: None,
            space: false,
            background: canvas::Background::default(),
            custom_bg: [96, 96, 104],
            split: None,
            ants: 0,
            brush_picker: false,
            ink_picker: false,
            custom_brushes: Vec::new(),
            slots: slots::Slots::default(),
            clip: None,
            _ants: ants,
            backups: Vec::new(),
            _autosave: None,
            _spray: None,
        };
        studio.start_autosave(cx);
        studio
    }

    /// Tells the shell to keep the preferences in the config file.
    pub(crate) fn store(&mut self, cx: &mut Context<Self>) {
        cx.emit(PrefsChanged(self.prefs.encode()));
        cx.notify();
    }

    fn use_preset(&mut self, p: prefs::Preset, cx: &mut Context<Self>) {
        self.prefs.apply(p);
        self.store(cx);
    }

    /// Where keys go while Studio is on screen.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Foreground and background back to the active sprite's defaults.
    fn reset_colors(&mut self) {
        let (fg, bg) = self
            .doc()
            .map_or(([0, 0, 0, 255], [255, 255, 255, 255]), |d| {
                d.sprite.default_colors()
            });
        (self.tools.fg, self.tools.bg) = (fg, bg);
    }

    /// The document on screen.
    pub fn doc(&self) -> Option<&Session> {
        self.docs.get(self.active)
    }

    fn doc_mut(&mut self) -> Option<&mut Session> {
        self.docs.get_mut(self.active)
    }

    /// Adds a document and shows it.
    pub fn add(&mut self, mut doc: Session, cx: &mut Context<Self>) {
        let s = self.prefs.settings;
        doc.sprite
            .set_history_limits(usize::from(s.undo_steps), s.undo_bytes());
        doc.sprite.set_history_tree(s.history_tree);
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        cx.notify();
    }

    fn prompt_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| s.open_paths(paths, cx)).ok();
                })
                .ok();
        })
        .detach();
    }

    /// Opens files in the background; each becomes a document when it is read.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            cx.spawn(async move |this, cx| {
                let p = path.clone();
                let read = cx
                    .background_executor()
                    .spawn(async move { open_file(&p) })
                    .await;
                this.update(cx, |s, cx| match read {
                    Ok(sprite) => {
                        let is_xda = path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("xda"));
                        let doc = if is_xda {
                            s.remember_path(&path, cx);
                            Session::opened(sprite, path)
                        } else {
                            s.untitled += 1;
                            Session::new(sprite, s.untitled)
                        };
                        s.add(doc, cx);
                    }
                    Err(e) => {
                        // A recent file that is gone leaves the list instead of failing
                        // again next time.
                        if !path.exists() {
                            s.prefs.recents.retain(|p| p != &path);
                            s.store(cx);
                        }
                        s.notice = Some(
                            fill(tr("could not open {0}: {1}"), &[&path.display(), &e]).into(),
                        );
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn save(&mut self, choose: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        if let (Some(path), false) = (doc.path.clone(), choose) {
            self.save_to(&path, cx);
            return;
        }
        let dir = doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let pick = cx.prompt_for_new_path(
            &dir,
            Some(&format!("{}.xda", doc.title().trim_end_matches(".xda"))),
        );
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("xda");
            }
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| s.save_to(&path, cx)).ok();
                })
                .ok();
        })
        .detach();
    }

    fn save_to(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let Some(doc) = self.doc_mut() else { return };
        let saved = doc.save_to(path);
        self.notice = Some(match &saved {
            Ok(()) => fill(tr("saved {0}"), &[&doc.title()]).into(),
            Err(e) => fill(tr("could not save {0}: {1}"), &[&path.display(), e]).into(),
        });
        if saved.is_ok() {
            self.drop_backup(self.active);
            self.remember_path(path, cx);
        }
        cx.notify();
    }

    fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.docs.len() {
            self.drop_backup(index);
            self.docs.remove(index);
            self.active = self.active.min(self.docs.len().saturating_sub(1));
            cx.notify();
        }
    }

    /// Copies (or cuts) to Studio's clipboard and the system's.
    fn copy(&mut self, merged: bool, cut: bool, cx: &mut Context<Self>) {
        if self.input.busy() {
            return;
        }
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let made = if cut {
            clip::cut(doc)
        } else {
            clip::copy(doc, merged)
        };
        match made {
            Ok(c) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    c.png.clone(),
                )));
                self.clip = Some(c);
            }
            Err(e) => self.notice = Some(tr(&e).to_owned().into()),
        }
        cx.notify();
    }

    /// What a paste brings: an image another program put on the system clipboard, or
    /// else what was copied here.
    fn clip_to_paste(&self, cx: &Context<Self>) -> Result<clip::Clip, String> {
        let outside = cx.read_from_clipboard().and_then(|item| {
            item.into_entries().find_map(|e| match e {
                gpui::ClipboardEntry::Image(i) => Some(i),
                gpui::ClipboardEntry::String(_) => None,
            })
        });
        match (outside, &self.clip) {
            (Some(i), Some(c)) if i.bytes == c.png => Ok(c.clone()),
            (Some(i), _) if i.format == gpui::ImageFormat::Png => clip::Clip::from_png(&i.bytes),
            (Some(_), _) => Err(mark("only PNG images can be pasted").to_owned()),
            (None, Some(c)) => Ok(c.clone()),
            (None, None) => Err(mark("nothing to paste").to_owned()),
        }
    }

    /// Pastes on a new layer, in place with `Some(true)`, or as a new sprite with `None`.
    /// When an indexed sprite lacks some of the colors, asks whether to add them to the
    /// palette or use the nearest ones.
    fn paste(&mut self, in_place: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.busy() {
            return;
        }
        let missing = match (in_place, self.clip_to_paste(cx), self.doc()) {
            (Some(_), Ok(c), Some(doc)) => c.missing_colors(&doc.sprite).len(),
            _ => 0,
        };
        if let (Some(p), true, Ok(c)) = (in_place, missing > 0, self.clip_to_paste(cx)) {
            let room = 256usize.saturating_sub(self.doc().map_or(0, |d| d.sprite.palette().len()));
            let detail = if room < missing {
                fill(
                    tr("{0} fit in the palette; the rest take the nearest color."),
                    &[&room],
                )
            } else {
                String::new()
            };
            let answer = window.prompt(
                gpui::PromptLevel::Info,
                &fill(
                    tr("The palette lacks {0} of the pasted colors."),
                    &[&missing],
                ),
                Some(&detail).filter(|d| !d.is_empty()).map(String::as_str),
                &[
                    tr("Add them to the palette"),
                    tr("Use the nearest colors"),
                    tr("Cancel"),
                ],
                cx,
            );
            cx.spawn(async move |this, cx| {
                let colors = match answer.await {
                    Ok(0) => clip::Colors::Add,
                    Ok(1) => clip::Colors::Nearest,
                    _ => return,
                };
                this.update(cx, |s, cx| {
                    if let Some(doc) = s.docs.get_mut(s.active)
                        && let Err(e) = clip::paste_with(doc, &c, p, colors)
                    {
                        s.notice = Some(tr(&e).to_owned().into());
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
            return;
        }
        let made = self.clip_to_paste(cx).and_then(|c| match in_place {
            None => c.sprite().map(|s| {
                self.untitled += 1;
                self.add(Session::new(s, self.untitled), cx);
            }),
            Some(p) => match self.docs.get_mut(self.active) {
                Some(doc) => clip::paste(doc, &c, p),
                None => Err(mark("no sprite to paste into").to_owned()),
            },
        });
        if let Err(e) = made {
            self.notice = Some(tr(&e).to_owned().into());
        }
        cx.notify();
    }

    /// Gives the marked frames (or the shown one) the duration of `fps` frames per second.
    fn frames_at_fps(&mut self, fps: u16, cx: &mut Context<Self>) {
        let Some(d) = self.docs.get_mut(self.active) else {
            return;
        };
        let (a, b) = timeline::marked(d);
        if d.sprite.set_fps(a..=b, fps).is_ok() {
            let ms = d.sprite.frames()[a].duration;
            self.notice = Some(
                fill(
                    tr("{0} frames at {1} fps ({2} ms)"),
                    &[&(b - a + 1), &fps, &ms],
                )
                .into(),
            );
        }
        cx.notify();
    }

    /// Makes the next drawable layer up or down the active one, or with `None` the layer
    /// seen under the pointer.
    fn step_layer(&mut self, up: Option<bool>, cx: &mut Context<Self>) {
        let hover = self.hover;
        let Some(d) = self.docs.get_mut(self.active) else {
            return;
        };
        let found = match up {
            Some(up) => layers::next_layer(d, up),
            None => hover.and_then(|p| layers::layer_at(&d.sprite, d.frame, p)),
        };
        match found {
            Some(l) => {
                d.layer = Some(l);
                let name = d
                    .sprite
                    .layer(l)
                    .map(|x| x.name.clone())
                    .unwrap_or_default();
                self.notice = Some(fill(tr("layer {0}"), &[&name]).into());
            }
            None => self.notice = Some(tr("no other layer there").to_owned().into()),
        }
        cx.notify();
    }

    /// Makes the active layer of the document on screen its background (moved to the
    /// bottom, over the background color), or the background a plain layer again.
    fn toggle_background(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.docs.get_mut(self.active) else {
            return;
        };
        let done = if d.sprite.background_layer().is_some() {
            d.sprite
                .set_background_layer(None)
                .map(|()| tr("no background layer"))
        } else {
            match d.layer {
                Some(l) => d
                    .sprite
                    .make_background(l)
                    .map(|()| tr("the layer is the background now")),
                None => Err(xd_art_doc::Error::Invalid("no layer")),
            }
        };
        d.refresh();
        self.notice = Some(
            done.unwrap_or_else(|_| tr("a group cannot be the background"))
                .to_owned()
                .into(),
        );
        cx.notify();
    }

    /// Opens a new document holding the selection of the one on screen, every frame.
    fn sprite_from_selection(&mut self, cx: &mut Context<Self>) {
        let made = self
            .doc()
            .ok_or(xd_art_doc::Error::Invalid("no sprite"))
            .and_then(|d| d.sprite.from_selection());
        match made {
            Ok(s) => {
                self.untitled += 1;
                self.add(Session::new(s, self.untitled), cx);
            }
            Err(_) => {
                self.notice = Some(tr("select something first").to_owned().into());
                cx.notify();
            }
        }
    }

    /// Shifts the active layer's pixels on the marked frames (or the current one) by
    /// `(dx, dy)`, wrapping around the canvas, as one undo step.
    fn shift_layer(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) {
        if self.input.busy() {
            return;
        }
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else { return };
        let (a, b) = timeline::marked(doc);
        let frames: Vec<usize> = (a..=b).collect();
        if let Err(e) = doc.sprite.shift_pixels(&[layer], &frames, dx, dy, true) {
            self.notice = Some(tr(&e.to_string()).to_owned().into());
        }
        doc.refresh();
        cx.notify();
    }

    fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let b = self.canvas_bounds.get();
        let Some(doc) = self.doc_mut() else { return };
        let label = if redo {
            doc.sprite.redo()
        } else {
            doc.sprite.undo()
        };
        if !doc.sprite.links().is_empty() {
            xd_art_paint::derived::refresh_all(&mut doc.sprite);
            doc.view.invalidate_all(&doc.sprite);
        }
        if let Some(l) = label {
            // Go where the step changed pixels: its frame, and the canvas moves when the
            // area is out of sight.
            if let Some((f, r)) = doc.sprite.step_area(redo) {
                doc.frame = f;
                let view = (f32::from(b.size.width), f32::from(b.size.height));
                if view.0 > 0.0
                    && let Some(c) = doc.camera.reveal(r, view)
                {
                    doc.camera = c;
                    doc.fitted = false;
                }
            }
            doc.refresh();
            self.notice = Some(
                fill(
                    if redo {
                        tr("redo: {0}")
                    } else {
                        tr("undo: {0}")
                    },
                    &[&tr(&l)],
                )
                .into(),
            );
            cx.notify();
        }
    }

    /// A point in window coordinates, relative to the canvas.
    pub(crate) fn local(&self, p: gpui::Point<gpui::Pixels>) -> (f32, f32) {
        let b = self.canvas_bounds.get();
        (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y))
    }

    fn camera_mut(&mut self) -> Option<&mut canvas::Camera> {
        let doc = self.docs.get_mut(self.active)?;
        doc.fitted = false;
        Some(&mut doc.camera)
    }

    /// Changes the active document's selection with `f`, or says there is none.
    fn reshape(
        &mut self,
        f: impl FnOnce(&mut xd_art_doc::selection::Mask),
        cx: &mut Context<Self>,
    ) {
        match self.docs.get_mut(self.active) {
            Some(d) if d.sprite.selection().is_some() => d.sprite.reshape_selection(f),
            Some(_) => self.notice = Some(tr("nothing is selected").into()),
            None => {}
        }
        cx.notify();
    }

    fn zoom_view(&mut self, up: bool, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let b = self.canvas_bounds.get();
        let center = (
            f32::from(b.size.width) / 2.0,
            f32::from(b.size.height) / 2.0,
        );
        let at = anchor.unwrap_or(center);
        let smooth = self.prefs.settings.smooth_zoom
            && !self.reduced_motion
            && !xd_art_ui::theme::system_reduced_motion();
        // A step taken while another glides starts from where that one is going.
        let index = self.active;
        let pending = self.glide.filter(|g| g.0 == index).map(|g| g.1.to);
        let (device, dpr) = (self.prefs.settings.device_pixels, self.dpr);
        if let Some(c) = self.camera_mut() {
            let from = pending.unwrap_or(*c);
            let mut to = from.zoom_at(from.step(up), at);
            if device {
                to = to.on_device_pixels(dpr, at);
            }
            if smooth {
                self.glide = Some((
                    index,
                    zoom::Glide { from: *c, to, at },
                    std::time::Instant::now(),
                ));
            } else {
                *c = to;
            }
        }
        self.track_hover(cx);
        cx.notify();
    }

    fn on_wheel(&mut self, e: &gpui::ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = match e.delta {
            gpui::ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            gpui::ScrollDelta::Lines(l) => (l.x * 20.0, l.y * 20.0),
        };
        let b = self.canvas_bounds.get();
        let middle = (
            f32::from(b.size.width) / 2.0,
            f32::from(b.size.height) / 2.0,
        );
        let at = self.local(e.position);
        match zoom::wheel(&self.prefs.settings, delta, e.modifiers.control, at, middle) {
            Some(zoom::Wheel::Zoom(up, at)) => {
                for _ in 0..self.prefs.settings.zoom_notch {
                    self.zoom_view(up, Some(at), cx);
                }
            }
            Some(zoom::Wheel::Pan(dx, dy)) => {
                let view = (f32::from(b.size.width), f32::from(b.size.height));
                let size = self.doc().map(|d| d.sprite.size());
                if let (Some(c), Some(size)) = (self.camera_mut(), size) {
                    c.origin = (c.origin.0 + dx, c.origin.1 + dy);
                    *c = c.kept(size, view);
                }
                cx.notify();
            }
            None => {}
        }
    }

    fn pointer(
        &self,
        position: gpui::Point<gpui::Pixels>,
        button: input::Button,
        m: gpui::Modifiers,
    ) -> Option<input::Pointer> {
        let doc = self.doc()?;
        Some(input::Pointer {
            at: self.snapped(doc.camera.to_sprite(self.local(position))),
            button,
            shift: m.shift,
            alt: m.alt,
            space: self.space,
            reach: (6.0 / doc.camera.zoom).ceil() as i32,
        })
    }

    /// Hands a canvas event to the input layer and marks what it changed.
    fn feed(
        &mut self,
        f: impl FnOnce(&mut input::Input, &mut Session, &mut input::Tools) -> xd_art_doc::image::Rect,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let r = f(&mut self.input, doc, &mut self.tools);
        if !r.is_empty() {
            doc.view.invalidate(r);
            if let Some(layer) = doc.layer
                && !doc.sprite.links().is_empty()
            {
                let more =
                    xd_art_paint::derived::follow(&mut doc.sprite, layer, doc.frame, Some(r));
                if !more.is_empty() {
                    doc.view.invalidate(more);
                }
            }
        }
        if let Some(e) = &self.input.error {
            self.notice = Some(e.clone().into());
        }
        self.follow_fill_points(cx);
        cx.notify();
    }

    fn press(&mut self, e: &gpui::MouseDownEvent, button: input::Button, cx: &mut Context<Self>) {
        let Some(p) = self.pointer(e.position, button, e.modifiers) else {
            return;
        };
        if self.script_press(&p, cx) {
            return;
        }
        if self.place_pivot((p.at.0.floor() as i32, p.at.1.floor() as i32), cx) {
            return;
        }
        if self.grab_persp(p.at, cx) {
            return;
        }
        if button == input::Button::Primary && self.iso_press(p.at, cx) {
            return;
        }
        if self.place_sprite_pivot((p.at.0.floor() as i32, p.at.1.floor() as i32), cx) {
            return;
        }
        if self.tools.tool.uses_brush() || self.tools.tool == tool::Tool::Bucket {
            let c = match button {
                input::Button::Primary => self.tools.fg,
                input::Button::Secondary => self.tools.bg,
            };
            picker::remember(&mut self.recent, c);
        }
        self.feed(|i, d, t| i.down(d, t, p), cx);
        if self.input.spraying() && self.tools.spray_speed > 0 {
            self.start_spray(cx);
        }
    }

    /// Every 50 ms while the spray is down, sprays what the time held is owed. Ends by
    /// itself when the button comes up.
    fn start_spray(&mut self, cx: &mut Context<Self>) {
        const STEP: u32 = 50;
        self._spray = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(STEP.into()))
                    .await;
                let more = this.update(cx, |s, cx| {
                    if !s.input.spraying() {
                        return false;
                    }
                    s.feed(|i, d, _| i.hold(d, STEP), cx);
                    true
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Feeds a move to the input layer while a press is in progress; returns whether it
    /// took it.
    pub(crate) fn pointer_move(
        &mut self,
        e: &gpui::MouseMoveEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.gesture.is_some() {
            if let Some(p) = self.pointer(e.position, input::Button::Primary, e.modifiers) {
                self.script_drag(&p);
            }
            return true;
        }
        if let Some(p) = self.pointer(e.position, input::Button::Primary, e.modifiers)
            && self.iso_move(p.at, cx)
        {
            return true;
        }
        if !self.input.busy() {
            return false;
        }
        let Some(p) = self.pointer(e.position, input::Button::Primary, e.modifiers) else {
            return false;
        };
        if e.pressed_button.is_none() {
            self.feed(|i, d, t| i.hover(d, t, p), cx);
        } else {
            self.feed(|i, d, t| i.moved(d, t, p), cx);
        }
        true
    }

    fn release(&mut self, e: &gpui::MouseUpEvent, cx: &mut Context<Self>) {
        if self.gesture.is_some() {
            if let Some(p) = self.pointer(e.position, input::Button::Primary, e.modifiers) {
                self.script_release(&p, cx);
            }
            return;
        }
        if let Some(p) = self.pointer(e.position, input::Button::Primary, e.modifiers)
            && self.iso_release(p.at, cx)
        {
            return;
        }
        if !self.input.busy() {
            return;
        }
        let Some(p) = self.pointer(e.position, input::Button::Primary, e.modifiers) else {
            return;
        };
        self.feed(|i, d, t| i.up(d, t, p), cx);
    }

    fn start_pan(&mut self, e: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Ctrl with Space drags a box to zoom into instead.
        if self.space && (e.modifiers.control || e.modifiers.platform) {
            let at = self.local(e.position);
            self.zoom_box = Some((at, at));
        } else {
            self.pan = Some(e.position);
        }
        cx.stop_propagation();
    }

    /// Zooms into the box when it is let go; a box smaller than a few screen pixels
    /// zooms one step in at that point instead.
    fn finish_zoom_box(&mut self, cx: &mut Context<Self>) {
        let Some((a, b)) = self.zoom_box.take() else {
            return;
        };
        let size = self.canvas_bounds.get().size;
        let area = (f32::from(size.width), f32::from(size.height));
        if (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0 {
            self.zoom_view(true, Some(b), cx);
            return;
        }
        if let Some(c) = self.camera_mut() {
            let (p, q) = (c.to_sprite(a), c.to_sprite(b));
            let (x0, y0) = (p.0.min(q.0).floor() as i32, p.1.min(q.1).floor() as i32);
            let (x1, y1) = (p.0.max(q.0).ceil() as i32, p.1.max(q.1).ceil() as i32);
            let r = xd_art_doc::image::Rect::new(
                x0,
                y0,
                (x1 - x0).max(1) as u32,
                (y1 - y0).max(1) as u32,
            );
            *c = canvas::Camera::show(r, area);
        }
        self.track_hover(cx);
        cx.notify();
    }

    /// The zoom box being dragged, drawn over the canvas.
    fn zoom_box_view(&self, t: Palette) -> Option<gpui::AnyElement> {
        let (a, b) = self.zoom_box?;
        Some(
            div()
                .absolute()
                .left(px(a.0.min(b.0)))
                .top(px(a.1.min(b.1)))
                .w(px((a.0 - b.0).abs()))
                .h(px((a.1 - b.1).abs()))
                .border_1()
                .border_color(t.accent)
                .into_any_element(),
        )
    }

    /// Moves the view while panning; returns whether a pan is going on.
    pub(crate) fn pan_move(&mut self, e: &gpui::MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        if let Some((a, _)) = self.zoom_box {
            if e.pressed_button.is_none() {
                self.finish_zoom_box(cx);
                return false;
            }
            self.zoom_box = Some((a, self.local(e.position)));
            cx.notify();
            return true;
        }
        let Some(last) = self.pan else { return false };
        if e.pressed_button.is_none() {
            self.pan = None;
            return false;
        }
        let d = e.position - last;
        self.pan = Some(e.position);
        let b = self.canvas_bounds.get();
        let view = (f32::from(b.size.width), f32::from(b.size.height));
        let size = self.doc().map(|d| d.sprite.size());
        let at = self.local(e.position);
        if let (Some(c), Some(size)) = (self.camera_mut(), size) {
            if e.modifiers.control {
                // The zoom drag: up zooms in, down out, around the pointer.
                *c = zoom::slide(c, f32::from(d.y), at);
            } else {
                c.origin = (c.origin.0 + f32::from(d.x), c.origin.1 + f32::from(d.y));
            }
            *c = c.kept(size, view);
        }
        cx.notify();
        true
    }

    fn top_bar(&self, t: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self.tabs(t, cx);
        div()
            .h(px(36.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .child(shell::mode_switch(Mode::Studio, t))
            .child(
                div()
                    .id("studio-view-menu")
                    .px_2()
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .rounded(px(4.0))
                    .text_size(theme::size::small())
                    .text_color(t.muted)
                    .hover(|d| d.bg(t.elevated).text_color(t.text))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let at = e.position + gpui::point(px(0.0), px(16.0));
                            s.open_menu(at, menu::for_view(), cx);
                        }),
                    )
                    .child(tr(mark("view")).to_owned()),
            )
            .child(
                icon_button("studio-new", "new", false, t)
                    .tooltip(Tooltip::text(
                        tr("new sprite"),
                        self.keys_of("new sprite").as_deref(),
                        t,
                    ))
                    .on_click(cx.listener(|s, _, _, cx| s.open_new_dialog(cx))),
            )
            .child(
                icon_button("studio-open", "open", false, t)
                    .tooltip(Tooltip::text(
                        tr("open"),
                        self.keys_of("open a sprite or image").as_deref(),
                        t,
                    ))
                    .on_click(cx.listener(|s, _, window, cx| s.prompt_open(window, cx))),
            )
            .child(
                icon_button("studio-save", "save", false, t)
                    .tooltip(Tooltip::text(
                        tr("save"),
                        self.keys_of("save").as_deref(),
                        t,
                    ))
                    .on_click(cx.listener(|s, _, window, cx| s.save(false, window, cx))),
            )
            .child(div().flex().flex_1().gap_1().ml_2().children(tabs))
            .children(self.quick_bar(t, cx))
            .child(self.preset_menu(t, cx))
    }

    /// The tool icons, in groups: a column down the left or right, or a row across the
    /// top, as the tool bar settings say.
    fn rail(&self, t: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = self.prefs.toolbar;
        let across = bar.side == toolbar::Side::Top;
        let side = bar.button();
        let mut strip = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.0))
            .bg(t.panel)
            .border_color(t.border);
        strip = if across {
            strip.h(px(bar.thickness())).flex_row().px_1().border_b_1()
        } else {
            strip.w(px(bar.thickness())).flex_col().py_1()
        };
        strip = match bar.side {
            toolbar::Side::Left => strip.border_r_1(),
            toolbar::Side::Right => strip.border_l_1(),
            toolbar::Side::Top => strip,
        };
        for (g, group) in tool::Tool::GROUPS.iter().enumerate() {
            if g > 0 {
                let sep = if across {
                    div().h(px(side * 0.7)).w(px(1.0)).mx_1()
                } else {
                    div().w(px(side * 0.7)).h(px(1.0)).my_1()
                };
                strip = strip.child(sep.bg(t.border));
            }
            for &tl in *group {
                let key = tl.key().to_uppercase();
                let on = self.tools.tool == tl && self.script_tool.is_none();
                strip = strip.child(
                    div()
                        .id(("tool", tl as usize))
                        .size(px(side))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .when(on, |d| d.bg(t.elevated))
                        .hover(|d| d.bg(t.elevated))
                        .child(
                            gpui::svg()
                                .path(xd_art_ui::assets::icon(tl.icon()))
                                .size(px((side * 0.54).round()))
                                .text_color(if on { t.text } else { t.muted }),
                        )
                        .tooltip(Tooltip::text(tr(tl.name()), Some(&key), t))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.select_tool(tl);
                            cx.notify();
                        })),
                );
            }
        }
        strip.children(self.script_tool_buttons(side, t, cx))
    }

    fn preset_menu(&self, t: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let has_own = self.prefs.own.is_some();
        let presets = prefs::Preset::BUILT_IN
            .into_iter()
            .chain(has_own.then_some(prefs::Preset::Own))
            .enumerate()
            .map(|(i, p)| {
                let on = self.prefs.preset == p;
                div()
                    .id(("preset", i))
                    .px_2()
                    .text_size(theme::size::small())
                    .text_color(if on { t.text } else { t.muted })
                    .hover(|d| d.text_color(t.text))
                    .on_click(cx.listener(move |s, _, _, cx| s.use_preset(p, cx)))
                    .child(tr(p.name()).to_owned())
            })
            .collect::<Vec<_>>();
        div().flex().items_center().children(presets).child(
            div()
                .id("preset-save")
                .px_2()
                .text_size(theme::size::small())
                .text_color(t.muted)
                .hover(|d| d.text_color(t.accent))
                .tooltip(Tooltip::text(tr("keep this layout as Mine"), None, t))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.prefs.save_own();
                    s.store(cx);
                }))
                .child(tr("keep").to_owned()),
        )
    }

    fn body(
        &mut self,
        t: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let bounds = self.canvas_bounds.get();
        let area = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let scale = window.scale_factor();
        let backdrop = with_checker(
            backdrop(t, self.background, self.tools.wrap),
            self.background,
            self.prefs.checker,
        );
        let seen = self.canvas_bounds.clone();
        let loupe = self.loupe_view(t);
        let numbers = self.cell_numbers(t);
        let mode = self.mode_mark(t);
        let pivot = self
            .pivot_marker(t)
            .filter(|_| self.prefs.overlays.shows(overlays::Overlay::Pivot));
        let zoom_box = self.zoom_box_view(t);
        let brush = if self.prefs.overlays.shows(overlays::Overlay::BrushPreview) {
            self.brush_outline()
        } else {
            Vec::new()
        };
        let ref_draws = self.ref_draws(cx);
        if let Some((i, g, started)) = self.glide {
            let t = started.elapsed().as_secs_f32() / zoom::GLIDE.as_secs_f32();
            if let Some(d) = self.docs.get_mut(i) {
                d.camera = g.camera(t);
            }
            if t >= 1.0 {
                self.glide = None;
            } else {
                window.request_animation_frame();
            }
        }
        let iso_box = self.iso_preview();
        let jag_marks = self.jag_marks();
        let repeat_marks = self.repeat_marks();
        let Some(doc) = self.docs.get_mut(self.active) else {
            return self.welcome(t, cx);
        };
        let (w, h) = doc.sprite.size();
        if doc.fitted && area.0 > 0.0 {
            doc.camera = canvas::Camera::fit(w, h, area);
            if self.prefs.settings.device_pixels {
                // Down to whole device pixels, so the sprite still fits.
                let d = doc.camera.zoom * self.dpr;
                if d >= 1.0 {
                    doc.camera = canvas::Camera {
                        zoom: d.floor() / self.dpr,
                        ..doc.camera
                    }
                    .centered((w, h), area);
                }
            }
        }
        // "This layer only" follows the active layer.
        let onion = self.onion.map(|o| match o.layer {
            Some(_) => xd_art_paint::onion::Onion {
                layer: doc.layer,
                ..o
            },
            None => o,
        });
        doc.view.set_onion(&doc.sprite, onion);
        let dirty = doc.view.update(&doc.sprite);
        doc.tiles.set_refs(ref_draws);
        // While a filter is open its preview stands in for the frame it was made for.
        let shown = self
            .filter_dlg
            .as_ref()
            .filter(|d| d.frame == doc.frame && !d.comparing)
            .and_then(|d| d.preview.image())
            .filter(|i| i.width() == w && i.height() == h)
            .unwrap_or(doc.view.image());
        doc.tiles
            .update(shown, doc.camera, area, scale, backdrop, &dirty);
        let (tiles, retired) = doc.tiles.drawable(scale);
        let shows = |o| self.prefs.overlays.shows(o);
        let lines = if shows(overlays::Overlay::PixelGrid) {
            canvas::grid_lines(&doc.camera, (w, h), area, scale)
        } else {
            Vec::new()
        };
        let grid_color = t.grid;
        let preview = shapes::runs(&self.input.preview());
        let preview_color = gpui::Rgba {
            r: f32::from(self.tools.fg[0]) / 255.0,
            g: f32::from(self.tools.fg[1]) / 255.0,
            b: f32::from(self.tools.fg[2]) / 255.0,
            a: 1.0,
        };
        let cam = doc.camera;
        let persp = doc.sprite.perspective().filter(|p| p.shown);
        let iso_grid = self.iso_mode.then(|| doc.sprite.size());
        let lifted = self.input.floating(doc);
        // A line's angle and length next to its end while it is dragged.
        let line_tag = self.input.line_ends().map(|(a, b)| {
            let r = xd_art_paint::line::readout(a, b);
            let (x, y) = cam.to_canvas((b.0 as f32 + 1.0, b.1 as f32 + 1.0));
            div()
                .absolute()
                .left(px(x + 6.0))
                .top(px(y + 6.0))
                .px_1()
                .rounded(px(3.0))
                .bg(gpui::Hsla {
                    a: 0.85,
                    ..t.panel.into()
                })
                .text_color(t.text)
                .text_size(theme::size::small())
                .child(fill(
                    tr("{0} degrees, {1} px"),
                    &[&format!("{:.1}", r.degrees), &r.pixels],
                ))
        });
        let grips = if self.tools.tool == tool::Tool::Move && !self.input.busy() {
            let reach = (6.0 / cam.zoom).ceil() as i32;
            doc.sprite
                .selection()
                .and_then(xd_art_doc::selection::Mask::bounds)
                .map(|b| moving::handles(b, reach).to_vec())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let accent = t.accent;
        let guide_color = gpui::Hsla {
            a: 0.8,
            ..t.guide.into()
        };
        let work = doc
            .sprite
            .grid()
            .filter(|_| shows(overlays::Overlay::WorkGrid))
            .map(|g| {
                let c = gpui::Rgba {
                    r: f32::from(g.color[0]) / 255.0,
                    g: f32::from(g.color[1]) / 255.0,
                    b: f32::from(g.color[2]) / 255.0,
                    a: workgrid::opacity(&g, cam.zoom),
                };
                (workgrid::lines(&cam, (w, h), &g, area), c)
            })
            .filter(|(_, c)| c.a > 0.0);
        let guide_lines: Vec<(f32, f32, f32, f32)> = doc
            .guides
            .x
            .iter()
            .filter(|_| shows(overlays::Overlay::Guides))
            .map(|&g| (cam.origin.0 + g as f32 * cam.zoom, 0.0, 1.0, area.1))
            .chain(
                doc.guides
                    .y
                    .iter()
                    .filter(|_| shows(overlays::Overlay::Guides))
                    .map(|&g| (0.0, cam.origin.1 + g as f32 * cam.zoom, area.0, 1.0)),
            )
            .collect();
        // Symmetry guides: the axes across the whole canvas, in the accent color.
        let sym = self.tools.symmetry_for(doc);
        // In tiled mode a faint frame marks the real tile among its copies.
        let tile_frame = (self.tools.wrap != xd_art_paint::tiled::Wrap::Off).then(|| {
            (
                0.0,
                0.0,
                w as f32,
                h as f32,
                [t.border.r, t.border.g, t.border.b].map(|v| (v * 255.0) as u8),
                false,
            )
        });
        let edges = doc
            .layer
            .filter(|_| shows(overlays::Overlay::LayerEdges))
            .and_then(|l| {
                let c = doc.sprite.cel(l, doc.frame)?;
                let img = doc.sprite.cel_image(l, doc.frame)?;
                let r = c.rect(img);
                Some((
                    r.x as f32,
                    r.y as f32,
                    r.w as f32,
                    r.h as f32,
                    [t.muted.r, t.muted.g, t.muted.b].map(|v| (v * 255.0) as u8),
                    false,
                ))
            });
        let slice_lines: Vec<(gpui::Bounds<gpui::Pixels>, gpui::Rgba)> =
            slices::shapes(doc, doc.frame)
                .into_iter()
                .chain(edges)
                .chain(tile_frame)
                .flat_map(|(x, y, w, h, c, thick)| {
                    let color = gpui::Rgba {
                        r: f32::from(c[0]) / 255.0,
                        g: f32::from(c[1]) / 255.0,
                        b: f32::from(c[2]) / 255.0,
                        a: if thick { 1.0 } else { 0.7 },
                    };
                    let (x0, y0) = (cam.origin.0 + x * cam.zoom, cam.origin.1 + y * cam.zoom);
                    let (w, h) = (w * cam.zoom, h * cam.zoom);
                    let line = if thick { 2.0 } else { 1.0 };
                    let r = |x: f32, y: f32, w: f32, h: f32| {
                        (
                            gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))),
                            color,
                        )
                    };
                    if w == 0.0 || h == 0.0 {
                        // A pivot stroke.
                        vec![r(x0, y0, w.max(1.0), h.max(1.0))]
                    } else {
                        vec![
                            r(x0, y0, w, line),
                            r(x0, y0 + h - line, w, line),
                            r(x0, y0, line, h),
                            r(x0 + w - line, y0, line, h),
                        ]
                    }
                })
                .collect();
        let guides: Vec<(f32, f32, f32, f32)> = {
            use xd_art_paint::symmetry::Mode;
            let gx = cam.origin.0 + sym.axis.0 as f32 / 2.0 * cam.zoom;
            let gy = cam.origin.1 + sym.axis.1 as f32 / 2.0 * cam.zoom;
            let v = (gx, 0.0, 1.0, area.1);
            let hz = (0.0, gy, area.0, 1.0);
            match sym.mode {
                Mode::Off => Vec::new(),
                Mode::Horizontal => vec![v],
                Mode::Vertical => vec![hz],
                Mode::Both | Mode::Radial(_) => vec![v, hz],
            }
        };
        let mut dashes = if shows(overlays::Overlay::SelectionEdges) {
            selecting::thicker(
                selecting::ants(doc.outline(), cam.zoom, cam.origin, self.ants),
                f32::from(self.outline_width),
            )
        } else {
            Vec::new()
        };
        dashes.extend(selecting::ants(&brush, cam.zoom, cam.origin, 0));
        let (ant_a, ant_b) = (t.selection, t.base);
        self.split_follow(&dirty);
        let persp_color = gpui::Hsla {
            a: 0.45,
            ..t.accent.into()
        };
        let overlay =
            move |b: gpui::Bounds<gpui::Pixels>, window: &mut Window, _: &mut gpui::App| {
                if let Some(p) = &persp {
                    perspdlg::paint(p, cam, b, window, persp_color);
                }
                if let Some(size) = iso_grid {
                    isomode::paint_grid(
                        cam,
                        size,
                        b,
                        window,
                        gpui::Hsla {
                            a: 0.25,
                            ..persp_color
                        },
                    );
                }
                for r in &repeat_marks {
                    let q = gpui::Bounds::new(
                        b.origin
                            + gpui::point(
                                px(cam.origin.0 + r.x as f32 * cam.zoom),
                                px(cam.origin.1 + r.y as f32 * cam.zoom),
                            ),
                        gpui::size(px(r.w as f32 * cam.zoom), px(r.h as f32 * cam.zoom)),
                    );
                    window.paint_quad(gpui::outline(q, persp_color, gpui::BorderStyle::Solid));
                }
                for &(x, y) in &jag_marks {
                    let z = cam.zoom.max(2.0);
                    let r = gpui::Bounds::new(
                        b.origin
                            + gpui::point(
                                px(cam.origin.0 + x as f32 * cam.zoom - z * 0.5),
                                px(cam.origin.1 + y as f32 * cam.zoom - z * 0.5),
                            ),
                        gpui::size(px(cam.zoom + z), px(cam.zoom + z)),
                    );
                    window.paint_quad(gpui::outline(r, persp_color, gpui::BorderStyle::Solid));
                }
                for &((x, y), c) in &iso_box {
                    let r = gpui::Bounds::new(
                        b.origin
                            + gpui::point(
                                px(cam.origin.0 + x as f32 * cam.zoom),
                                px(cam.origin.1 + y as f32 * cam.zoom),
                            ),
                        gpui::size(px(cam.zoom), px(cam.zoom)),
                    );
                    window.paint_quad(gpui::fill(
                        r,
                        gpui::Rgba {
                            r: f32::from(c[0]) / 255.0,
                            g: f32::from(c[1]) / 255.0,
                            b: f32::from(c[2]) / 255.0,
                            a: 0.8,
                        },
                    ));
                }
                for (x, y, n) in preview {
                    let at = gpui::point(
                        px(cam.origin.0 + x as f32 * cam.zoom),
                        px(cam.origin.1 + y as f32 * cam.zoom),
                    );
                    let r = gpui::Bounds::new(
                        b.origin + at,
                        gpui::size(px(n as f32 * cam.zoom), px(cam.zoom)),
                    );
                    window.paint_quad(gpui::fill(r, preview_color));
                }
                for (x, y, lw, lh) in lines {
                    let r = gpui::Bounds::new(
                        b.origin + gpui::point(px(x), px(y)),
                        gpui::size(px(lw), px(lh)),
                    );
                    window.paint_quad(gpui::fill(r, grid_color));
                }
                for (x, y, n, c) in lifted {
                    let at = gpui::point(
                        px(cam.origin.0 + x as f32 * cam.zoom),
                        px(cam.origin.1 + y as f32 * cam.zoom),
                    );
                    let r = gpui::Bounds::new(
                        b.origin + at,
                        gpui::size(px(n as f32 * cam.zoom), px(cam.zoom)),
                    );
                    let color = gpui::Rgba {
                        r: f32::from(c[0]) / 255.0,
                        g: f32::from(c[1]) / 255.0,
                        b: f32::from(c[2]) / 255.0,
                        a: f32::from(c[3]) / 255.0,
                    };
                    window.paint_quad(gpui::fill(r, color));
                }
                for (x, y) in grips.iter().copied() {
                    let at = gpui::point(
                        px(cam.origin.0 + x as f32 * cam.zoom - 4.0),
                        px(cam.origin.1 + y as f32 * cam.zoom - 4.0),
                    );
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(b.origin + at, gpui::size(px(8.0), px(8.0))),
                        accent,
                    ));
                }
                for (r, c) in slice_lines {
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(b.origin + r.origin, r.size),
                        c,
                    ));
                }
                if let Some((lines, c)) = work {
                    for (x, y, w, h) in lines {
                        let r = gpui::Bounds::new(
                            b.origin + gpui::point(px(x), px(y)),
                            gpui::size(px(w), px(h)),
                        );
                        window.paint_quad(gpui::fill(r, c));
                    }
                }
                for (x, y, w, h) in guide_lines {
                    let r = gpui::Bounds::new(
                        b.origin + gpui::point(px(x), px(y)),
                        gpui::size(px(w), px(h)),
                    );
                    window.paint_quad(gpui::fill(r, guide_color));
                }
                for (x, y, w, h) in guides {
                    let r = gpui::Bounds::new(
                        b.origin + gpui::point(px(x), px(y)),
                        gpui::size(px(w), px(h)),
                    );
                    window.paint_quad(gpui::fill(
                        r,
                        gpui::Hsla {
                            a: 0.7,
                            ..accent.into()
                        },
                    ));
                }
                // The outline goes last: it sits on pixel edges, where the grid lines are.
                for (x, y, w, h, on) in dashes {
                    let r = gpui::Bounds::new(
                        b.origin + gpui::point(px(x), px(y)),
                        gpui::size(px(w), px(h)),
                    );
                    window.paint_quad(gpui::fill(r, if on { ant_a } else { ant_b }));
                }
            };
        div()
            .id("canvas")
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .bg(t.canvas)
            .when(self.space, |d| d.cursor_grab())
            .on_scroll_wheel(cx.listener(Self::on_wheel))
            .on_mouse_down(gpui::MouseButton::Middle, cx.listener(Self::start_pan))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|s, e: &gpui::MouseDownEvent, w, cx| {
                    if s.space {
                        s.start_pan(e, w, cx);
                    } else {
                        s.press(e, input::Button::Primary, cx);
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                    use tool::Tool;
                    let t = s.tools.tool;
                    let selecting = matches!(
                        t,
                        Tool::SelectRect
                            | Tool::SelectEllipse
                            | Tool::Lasso
                            | Tool::Wand
                            | Tool::Move
                    );
                    if selecting && !s.input.busy() {
                        s.open_menu(e.position, menu::for_canvas(), cx);
                    } else {
                        s.press(e, input::Button::Secondary, cx);
                    }
                }),
            )
            .relative()
            .child(canvas::element(tiles, retired, seen, overlay))
            .children(numbers)
            .children(mode)
            .children(pivot)
            .children(loupe)
            .children(zoom_box)
            .children(line_tag)
            .into_any_element()
    }
}

/// The canvas colors for background `bg` in the current theme, as bytes.
pub(crate) fn backdrop(
    t: Palette,
    bg: canvas::Background,
    tiled: xd_art_paint::tiled::Wrap,
) -> canvas::Backdrop {
    let rgb = |c: gpui::Rgba| {
        [
            (c.r * 255.0).round() as u8,
            (c.g * 255.0).round() as u8,
            (c.b * 255.0).round() as u8,
        ]
    };
    let checker = match bg {
        canvas::Background::Checker => [rgb(t.checker[0]), rgb(t.checker[1])],
        canvas::Background::Solid => [rgb(t.checker[1]); 2],
        canvas::Background::Custom(c) => [c; 2],
    };
    canvas::Backdrop {
        checker,
        outside: rgb(t.canvas),
        tiled,
        square: 8,
        follow: false,
    }
}

/// `bd` with the user's checkerboard: its squares, and its colors when the background
/// is the checkerboard.
pub(crate) fn with_checker(
    mut bd: canvas::Backdrop,
    bg: canvas::Background,
    c: checker::Checker,
) -> canvas::Backdrop {
    bd.square = u32::from(c.size);
    bd.follow = c.follow;
    if let (canvas::Background::Checker, Some(colors)) = (bg, c.colors) {
        bd.checker = colors;
    }
    bd
}

/// Reads a file as a sprite: `.xda`, or any image Studio reads as a new sprite. The
/// format comes from the bytes, so a misnamed file still opens.
fn open_file(path: &std::path::Path) -> Result<xd_art_doc::sprite::Sprite, String> {
    let limits = xd_art_fmt::container::Limits::default();
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > limits.bytes as u64 {
        return Err(tr("the file is larger than the memory limit").to_owned());
    }
    // Animations are decoded frame by frame straight from the file.
    let mut head = [0u8; 128];
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let n = std::io::Read::read(&mut file, &mut head).map_err(|e| e.to_string())?;
    if xd_art_fmt::fli::is_fli(&head[..n]) {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        return xd_art_fmt::fli::read_from(&mut std::io::BufReader::new(file), &limits)
            .map_err(|e| e.to_string());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if xd_art_fmt::formats::kind::detect(&bytes, Some(path)).is_none()
        && let Some(f) = scriptfmt::find(scriptfmt::all(), path, false)
    {
        return scriptfmt::open(&f, &bytes, &limits);
    }
    xd_art_fmt::formats::kind::open(&bytes, path, &limits).map_err(|e| e.to_string())
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.listeners.is_empty() {
            self.watch_events();
        }
        self.sync_color_window();
        self.dpr = window.scale_factor();
        let t = shell::colors(cx);
        let dpr = self.dpr;
        if let Some(doc) = self.docs.get_mut(self.active) {
            steps::note_newest(doc, dpr);
        }
        div()
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, _: &NewSprite, _, cx| s.open_new_dialog(cx)))
            .on_action(cx.listener(|s, _: &OpenSprite, window, cx| s.prompt_open(window, cx)))
            .on_action(cx.listener(|s, _: &SaveSprite, window, cx| s.save(false, window, cx)))
            .on_action(cx.listener(|s, _: &SaveSpriteAs, window, cx| s.save(true, window, cx)))
            .on_action(cx.listener(|s, _: &CloseSprite, window, cx| s.close(window, cx)))
            .on_action(cx.listener(|s, _: &keys::CloseAllSprites, window, cx| {
                s.close_all(window, cx);
            }))
            .on_action(cx.listener(|s, _: &crate::actions::Quit, window, cx| s.quit(window, cx)))
            .on_action(
                cx.listener(|s, _: &keys::SaveSpriteCopy, window, cx| s.save_copy(window, cx)),
            )
            .on_action(cx.listener(|s, _: &keys::CopySpritePath, _, cx| s.copy_path(cx)))
            .on_action(cx.listener(|s, _: &keys::ShowSpriteFolder, _, cx| s.show_in_folder(cx)))
            .on_action(cx.listener(|s, _: &keys::ManageExtensions, _, cx| s.toggle_extensions(cx)))
            .on_action(cx.listener(|s, _: &keys::ExportSheet, _, cx| s.toggle_sheet_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::ExportAgain, _, cx| s.export_again(cx)))
            .on_action(cx.listener(|s, _: &keys::ImportSheet, _, cx| s.pick_sheet(cx)))
            .on_action(cx.listener(|s, _: &keys::DrawText, _, cx| s.toggle_text_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::RotateBy, _, cx| s.toggle_rotate_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::SpriteProperties, _, cx| s.toggle_properties(cx)))
            .on_action(cx.listener(|s, _: &keys::DuplicateSprite, _, cx| s.duplicate_sprite(cx)))
            .on_action(cx.listener(|s, _: &keys::ChangeColorMode, _, cx| s.toggle_mode_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::ToggleBackground, _, cx| s.toggle_background(cx)))
            .on_action(cx.listener(|s, _: &keys::LayerUp, _, cx| s.step_layer(Some(true), cx)))
            .on_action(cx.listener(|s, _: &keys::Fps12, _, cx| s.frames_at_fps(12, cx)))
            .on_action(cx.listener(|s, _: &keys::Fps24, _, cx| s.frames_at_fps(24, cx)))
            .on_action(cx.listener(|s, _: &keys::Fps30, _, cx| s.frames_at_fps(30, cx)))
            .on_action(cx.listener(|s, _: &keys::NextFrame, _, cx| s.move_frame_by(1, false, cx)))
            .on_action(
                cx.listener(|s, _: &keys::PreviousFrame, _, cx| s.move_frame_by(-1, false, cx)),
            )
            .on_action(cx.listener(|s, _: &keys::FirstFrame, _, cx| s.move_frame_by(-1, true, cx)))
            .on_action(cx.listener(|s, _: &keys::LastFrame, _, cx| s.move_frame_by(1, true, cx)))
            .on_action(cx.listener(|s, _: &keys::NextInTag, _, cx| s.move_in_tag(1, cx)))
            .on_action(cx.listener(|s, _: &keys::LoopMarked, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    let range = timeline::marked(d);
                    let next = (d.sprite.loop_section() != Some(range)).then_some(range);
                    if d.sprite.set_loop_section(next).is_ok() {
                        s.notice = Some(match next {
                            Some((a, b)) => fill(
                                tr("playback loops frames {0} to {1}"),
                                &[&(a + 1), &(b + 1)],
                            )
                            .into(),
                            None => tr("no loop section").to_owned().into(),
                        });
                    }
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::PreviousInTag, _, cx| s.move_in_tag(-1, cx)))
            .on_action(cx.listener(|s, _: &keys::SelectByColor, _, cx| s.toggle_range_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::SaveSelectionImage, _, cx| s.save_mask(cx)))
            .on_action(cx.listener(|s, _: &keys::SetPivot, _, cx| s.toggle_pivot_dialog(cx)))
            .on_action(
                cx.listener(|s, _: &keys::TransformByNumbers, _, cx| s.toggle_transform_dialog(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::StillOutline, _, cx| {
                s.outline_still = !s.outline_still;
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::OutlineWidth, _, cx| {
                s.outline_width = s.outline_width % 3 + 1;
                s.notice = Some(
                    xd_art_text::fill(tr("selection outline {0} px"), &[&s.outline_width]).into(),
                );
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::ClearSelected, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active)
                    && let Err(e) = clip::clear(d)
                {
                    s.notice = Some(tr(&e).to_owned().into());
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::LoadSelectionImage, _, cx| s.load_mask(cx)))
            .on_action(cx.listener(|s, _: &keys::GrowSelection, _, cx| {
                s.reshape(|m| m.expand(1), cx);
            }))
            .on_action(cx.listener(|s, _: &keys::ShrinkSelection, _, cx| {
                s.reshape(|m| m.contract(1), cx);
            }))
            .on_action(cx.listener(|s, _: &keys::BorderSelection, _, cx| {
                s.reshape(|m| m.border(1), cx);
            }))
            .on_action(cx.listener(|s, _: &keys::Reselect, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active)
                    && !d.sprite.reselect()
                {
                    s.notice = Some(tr("no selection to bring back").into());
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::SelectArea, _, cx| {
                let now = s.doc().and_then(|d| {
                    d.sprite
                        .selection()
                        .and_then(xd_art_doc::selection::Mask::bounds)
                });
                let text =
                    now.map_or_else(String::new, |r| format!("{} {} {} {}", r.x, r.y, r.w, r.h));
                s.open_field(field::Target::SelectArea, &text, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::GoToFrame, _, cx| {
                s.open_field(field::Target::GoToFrame, "", cx);
            }))
            .on_action(cx.listener(|s, _: &keys::BakePingPong, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    let (a, b) = timeline::marked(d);
                    let n = d.sprite.bake_ping_pong(a..=b).unwrap_or(0);
                    d.refresh();
                    s.notice = Some(if n == 0 {
                        tr("mark at least three frames to ping-pong")
                            .to_owned()
                            .into()
                    } else {
                        fill(tr("{0} frames added going back"), &[&n]).into()
                    });
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::RoundDurations, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    let n = d.sprite.round_durations(10);
                    s.notice = Some(fill(tr("{0} frames rounded to 10 ms"), &[&n]).into());
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::LayerDown, _, cx| s.step_layer(Some(false), cx)))
            .on_action(cx.listener(|s, _: &keys::LayerUnderPointer, _, cx| s.step_layer(None, cx)))
            .on_action(cx.listener(|s, _: &keys::SetBackgroundColor, _, cx| {
                let c = s.tools.fg;
                if let Some(d) = s.docs.get_mut(s.active) {
                    d.sprite.set_background(c);
                    s.notice = Some(tr("background color set").to_owned().into());
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::SpriteFromSelection, _, cx| {
                s.sprite_from_selection(cx);
            }))
            .on_action(cx.listener(|s, _: &keys::ShiftLeft, _, cx| s.shift_layer(-1, 0, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftRight, _, cx| s.shift_layer(1, 0, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftUp, _, cx| s.shift_layer(0, -1, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftDown, _, cx| s.shift_layer(0, 1, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftLeftFar, _, cx| s.shift_layer(-8, 0, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftRightFar, _, cx| s.shift_layer(8, 0, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftUpFar, _, cx| s.shift_layer(0, -8, cx)))
            .on_action(cx.listener(|s, _: &keys::ShiftDownFar, _, cx| s.shift_layer(0, 8, cx)))
            .on_action(cx.listener(|_, _: &keys::FormatScripts, _, cx| {
                if let Some(d) = scriptfmt::dir() {
                    std::fs::create_dir_all(&d).ok();
                    cx.open_with_system(&d);
                }
            }))
            .on_action(cx.listener(|s, _: &StudioUndo, _, cx| s.undo(false, cx)))
            .on_action(cx.listener(|s, _: &StudioRedo, _, cx| s.undo(true, cx)))
            .on_action(cx.listener(|s, _: &FitView, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    d.fitted = true;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::WorkGridSettings, _, cx| s.toggle_grid_panel(cx)))
            .on_action(cx.listener(|s, _: &keys::ExportTiled, _, cx| s.export_tiled(cx)))
            .on_action(cx.listener(|_, _: &keys::StudioFullscreen, window, cx| {
                // The platform keeps the window's size and place and puts them back.
                window.toggle_fullscreen();
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::RunScript, window, cx| s.pick_script(window, cx)))
            .on_action(cx.listener(|s, _: &keys::ScriptsMenu, _, cx| s.toggle_scripts_menu(cx)))
            .on_action(cx.listener(|s, _: &keys::ScriptConsole, _, cx| s.toggle_console(cx)))
            .on_action(cx.listener(|s, _: &keys::ColorWindow, _, cx| s.toggle_color_window(cx)))
            .on_action(
                cx.listener(|s, _: &keys::ColorValueLess, _, cx| s.color_step(-1.0, false, cx)),
            )
            .on_action(
                cx.listener(|s, _: &keys::ColorValueMore, _, cx| s.color_step(1.0, false, cx)),
            )
            .on_action(
                cx.listener(|s, _: &keys::ColorValueMuchLess, _, cx| s.color_step(-1.0, true, cx)),
            )
            .on_action(
                cx.listener(|s, _: &keys::ColorValueMuchMore, _, cx| s.color_step(1.0, true, cx)),
            )
            .on_action(
                cx.listener(|s, _: &keys::ColorValuePrevious, _, cx| s.color_focus_by(3, cx)),
            )
            .on_action(cx.listener(|s, _: &keys::ColorValueNext, _, cx| s.color_focus_by(1, cx)))
            .on_action(cx.listener(|s, _: &keys::ColorValueReset, _, cx| s.color_reset(cx)))
            .on_action(cx.listener(|s, _: &keys::RescanScripts, _, cx| {
                s.script_catalog = None;
                s.rescan_scripts(cx);
            }))
            .on_action(
                cx.listener(|s, _: &keys::OpenScriptsFolder, _, cx| s.open_scripts_folder(cx)),
            )
            .on_action(
                cx.listener(|s, _: &keys::InstallScript, window, cx| s.install_script(window, cx)),
            )
            .on_action(cx.listener(|s, _: &keys::ScriptPermissions, _, cx| {
                s.toggle_perm_manager(cx);
            }))
            .on_action(cx.listener(|s, _: &keys::StopScript, _, cx| {
                s.stop_script();
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::ReloadTheme, window, cx| {
                s.notice = Some(match s.prefs.theme_file.clone() {
                    None => tr("the theme in use is built in").into(),
                    Some(n) => match themes::load(&n) {
                        Ok(t) => themes::apply(&t, cx)
                            .unwrap_or_else(|| xd_art_text::fill(tr("{0} reloaded"), &[&n]))
                            .into(),
                        Err(e) => e.into(),
                    },
                });
                window.refresh();
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::AdvancedMode, _, cx| {
                s.prefs.advanced = !s.prefs.advanced;
                s.notice = Some(
                    tr(if s.prefs.advanced {
                        "advanced options shown"
                    } else {
                        "advanced options hidden"
                    })
                    .into(),
                );
                s.store(cx);
            }))
            .on_action(cx.listener(|s, _: &keys::CenterView, _, cx| {
                let b = s.canvas_bounds.get();
                let view = (f32::from(b.size.width), f32::from(b.size.height));
                let size = s.doc().map(|d| d.sprite.size());
                if let (Some(c), Some(size)) = (s.camera_mut(), size) {
                    *c = c.centered(size, view);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &ActualView, _, cx| {
                let b = s.canvas_bounds.get();
                let center = (
                    f32::from(b.size.width) / 2.0,
                    f32::from(b.size.height) / 2.0,
                );
                if let Some(c) = s.camera_mut() {
                    *c = c.zoom_at(1.0, center);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &ZoomInView, _, cx| s.zoom_view(true, None, cx)))
            .on_action(cx.listener(|s, _: &ZoomOutView, _, cx| s.zoom_view(false, None, cx)))
            .on_action(cx.listener(|s, _: &keys::BackgroundView, _, cx| {
                s.background = s.background.next(s.custom_bg);
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::TiledView, _, cx| {
                use xd_art_paint::tiled::Wrap;
                s.tools.wrap = match s.tools.wrap {
                    Wrap::Off => Wrap::Horizontal,
                    Wrap::Horizontal => Wrap::Vertical,
                    Wrap::Vertical => Wrap::Both,
                    Wrap::Both => Wrap::Off,
                };
                s.notice = Some(
                    tr(match s.tools.wrap {
                        Wrap::Off => "tiled mode off",
                        Wrap::Horizontal => "tiled across",
                        Wrap::Vertical => "tiled down",
                        Wrap::Both => "tiled both ways",
                    })
                    .into(),
                );
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::SplitView, _, cx| s.toggle_split(cx)))
            .on_action(cx.listener(|s, _: &keys::SelectAll, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    let (w, h) = d.sprite.size();
                    let _ = d.sprite.select(
                        &xd_art_doc::selection::Mask::full(w, h),
                        xd_art_doc::selection::Op::Replace,
                    );
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::Deselect, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    d.sprite.deselect();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::ReplaceColorFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Replace, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::InvertFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Invert, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::CurvesFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Curves, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::ConvolveFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Convolve, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::NormalMap, _, cx| {
                s.toggle_normal_dialog(cx);
            }))
            .on_action(cx.listener(|s, _: &keys::LabBlend, _, cx| s.toggle_lab_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::ColorPlot, _, cx| s.toggle_plot(cx)))
            .on_action(cx.listener(|s, _: &keys::ColorProfile, _, cx| s.toggle_profile_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::AlphaTools, _, cx| s.toggle_alpha_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::Channels, _, cx| s.toggle_split_dialog(cx)))
            .on_action(
                cx.listener(|s, _: &keys::GradientEditor, _, cx| s.toggle_gradient_editor(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::GradientFill, _, cx| s.toggle_fill_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::GradientMap, _, cx| s.toggle_map_dialog(cx)))
            .on_action(
                cx.listener(|s, _: &keys::GradientOutline, _, cx| s.toggle_outline_dialog(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::TimeGradient, _, cx| s.toggle_time_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::PaletteTools, _, cx| s.toggle_tools_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::CoverageMixes, _, cx| s.toggle_mix_dialog(cx)))
            .on_action(
                cx.listener(|s, _: &keys::PaletteFromPictures, _, cx| s.toggle_celpal_dialog(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::RampBrush, _, cx| s.toggle_rampbrush_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::LineAngles, _, cx| s.toggle_angles_dialog(cx)))
            .on_action(
                cx.listener(|s, _: &keys::PerspectiveGuides, _, cx| s.toggle_persp_dialog(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::IsometricMode, _, cx| s.toggle_iso(cx)))
            .on_action(cx.listener(|s, _: &keys::LinkedOutline, _, cx| s.linked_outline(cx)))
            .on_action(cx.listener(|s, _: &keys::BakeOutline, _, cx| s.bake_outline(cx)))
            .on_action(cx.listener(|s, _: &keys::CastShadow, _, cx| s.toggle_shadow_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::Jaggies, _, cx| s.toggle_jags_dialog(cx)))
            .on_action(
                cx.listener(|s, _: &keys::RepeatedRegions, _, cx| s.toggle_repeats_dialog(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::SwapRamps, _, cx| s.toggle_rampswap_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::HueShiftRamp, _, cx| s.toggle_hueshift_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::NoiseGenerator, _, cx| {
                s.toggle_noise_dialog(cx);
            }))
            .on_action(cx.listener(|s, _: &keys::LchNoiseFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Grain, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::LabInvertFilter, _, cx| {
                s.open_filter(filterdlg::Kind::LabInvert, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::ReduceColors, _, cx| {
                s.open_filter(filterdlg::Kind::Reduce, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::AdjustFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Adjust, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::HueFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Hue, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::DespeckleFilter, _, cx| {
                s.open_filter(filterdlg::Kind::Despeckle, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::SwapColors, _, cx| {
                s.tools.swap_colors();
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::ResetColors, _, cx| {
                s.reset_colors();
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::InvertSelection, _, cx| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    d.sprite.invert_selection();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &keys::CopyPixels, _, cx| s.copy(false, false, cx)))
            .on_action(cx.listener(|s, _: &keys::CopyMerged, _, cx| s.copy(true, false, cx)))
            .on_action(cx.listener(|s, _: &keys::CutPixels, _, cx| s.copy(false, true, cx)))
            .on_action(cx.listener(|s, _: &keys::PastePixels, window, cx| {
                s.paste(Some(false), window, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::PasteInPlace, window, cx| {
                s.paste(Some(true), window, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::PasteAsSprite, window, cx| {
                s.paste(None, window, cx);
            }))
            .on_action(cx.listener(|s, _: &keys::RulersView, _, cx| {
                s.prefs.overlays.toggle(overlays::Overlay::Rulers);
                s.store(cx);
            }))
            .on_action(cx.listener(|s, _: &keys::EditShortcuts, _, cx| s.toggle_key_editor(cx)))
            .on_action(cx.listener(|s, _: &keys::StudioCommands, _, cx| s.toggle_palette(cx)))
            .on_action(cx.listener(|s, _: &keys::StudioPreferences, _, cx| s.toggle_settings(cx)))
            .on_action(cx.listener(|s, _: &keys::FocusMode, _, cx| s.toggle_focus(cx)))
            .on_action(
                cx.listener(|s, _: &keys::CanvasOperations, _, cx| s.toggle_canvas_dialog(cx)),
            )
            .on_action(cx.listener(|s, _: &keys::GenerateFromImage, _, cx| s.toggle_gen_dialog(cx)))
            .on_action(cx.listener(|s, _: &keys::SnapView, _, cx| {
                s.snap = !s.snap;
                s.notice = Some(
                    tr(if s.snap {
                        "snapping to guides and grid on"
                    } else {
                        "snapping to guides and grid off"
                    })
                    .into(),
                );
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &GridView, _, cx| {
                s.prefs.overlays.toggle(overlays::Overlay::PixelGrid);
                s.store(cx);
            }))
            .on_key_up(cx.listener(|s, e: &gpui::KeyUpEvent, _, cx| {
                if e.keystroke.key == wheel::KEY {
                    s.close_wheel(true, cx);
                }
                if e.keystroke.key == "space" {
                    s.space = false;
                    cx.notify();
                }
            }))
            .on_modifiers_changed(cx.listener(|s, e: &gpui::ModifiersChangedEvent, _, cx| {
                if (s.alt_held, s.shift_held) != (e.modifiers.alt, e.modifiers.shift) {
                    s.alt_held = e.modifiers.alt;
                    s.shift_held = e.modifiers.shift;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, window, cx| {
                if s.palette_key(e, window, cx) {
                    cx.stop_propagation();
                    return;
                }
                if s.capture_key(e, cx) {
                    cx.stop_propagation();
                    return;
                }
                if s.field_key(e, cx) {
                    return;
                }
                let m = e.keystroke.modifiers;
                if e.keystroke.key == "space" {
                    s.space = true;
                    cx.notify();
                    return;
                }
                if e.keystroke.key == "enter" {
                    s.feed(|i, d, _| i.finish(d), cx);
                    return;
                }
                if e.keystroke.key == "backspace" && s.input.back() {
                    cx.notify();
                    return;
                }
                if e.keystroke.key == "escape" {
                    if s.wheel.is_some() {
                        s.close_wheel(false, cx);
                        return;
                    }
                    if s.menu.take().is_some() {
                        cx.notify();
                        return;
                    }
                    if s.focus_mode && !s.input.busy() {
                        s.toggle_focus(cx);
                        return;
                    }
                    if window.is_fullscreen() && !s.input.busy() {
                        window.toggle_fullscreen();
                        cx.notify();
                        return;
                    }
                    if let Some(d) = s.docs.get_mut(s.active) {
                        s.input.cancel(d);
                    }
                    cx.notify();
                    return;
                }
                if m.alt
                    && !m.control
                    && let Some(n) = e
                        .keystroke
                        .key
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=9).contains(n))
                {
                    s.load_recipe_number(n, cx);
                    return;
                }
                if m.control || m.alt || m.platform {
                    return;
                }
                if s.slot_key(&e.keystroke.key, m.shift, cx) {
                    return;
                }
                if e.keystroke.key == wheel::KEY {
                    s.open_wheel(cx);
                    return;
                }
                if let Some(t) = tool::Tool::by_key(&e.keystroke.key) {
                    s.select_tool(t);
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(Self::drag_move))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|s, _, window, _| {
                    if s.okwin_keys.is_focused(window) {
                        window.focus(&s.focus);
                    }
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|s, e: &gpui::MouseUpEvent, _, cx| {
                    s.compare_filter(false, cx);
                    s.finish_zoom_box(cx);
                    s.release(e, cx);
                    match s.drag.take() {
                        Some(
                            panels::Drag::Picker(_)
                            | panels::Drag::ColorWheel(_)
                            | panels::Drag::GradientKey(_)
                            | panels::Drag::RotateSplit
                            | panels::Drag::Perspective(_)
                            | panels::Drag::Minimap
                            | panels::Drag::CurvePoint(_),
                        ) => {}
                        Some(panels::Drag::Guide(v, i)) => {
                            s.guide_dropped(v, i, e.position);
                            cx.notify();
                        }
                        Some(_) => s.store(cx),
                        None => {}
                    }
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .bg(t.base)
            .font(theme::ui_font())
            .text_size(theme::size::body())
            .text_color(t.text)
            .when(!self.focus_mode, |d| d.child(self.top_bar(t, cx)))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_row()
                    .children(self.dock_view(dock::Side::Left, t, cx))
                    .when(
                        !self.focus_mode && self.prefs.toolbar.side == toolbar::Side::Left,
                        |d| d.child(self.rail(t, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .when(
                                !self.focus_mode && self.prefs.toolbar.side == toolbar::Side::Top,
                                |d| d.child(self.rail(t, cx)),
                            )
                            .when(!self.focus_mode, |d| {
                                d.child(
                                    div()
                                        .relative()
                                        .children(self.script_tool.is_none().then(|| {
                                            self.options_bar(t, window, cx).into_any_element()
                                        }))
                                        .children(self.script_tool_options(t, cx))
                                        .children(self.brush_picker(t, cx).map(gpui::deferred))
                                        .children(self.ink_picker(t, cx).map(gpui::deferred)),
                                )
                            })
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .flex()
                                    .flex_row()
                                    .child({
                                        let b = self.body(t, window, cx);
                                        self.with_rulers(b, t, cx)
                                    })
                                    .children(self.split_view(t, window, cx))
                                    .children(self.mini_rail(t, cx))
                                    .children(self.color_window(t, cx)),
                            )
                            .children(self.dock_view(dock::Side::Bottom, t, cx)),
                    )
                    .when(
                        !self.focus_mode && self.prefs.toolbar.side == toolbar::Side::Right,
                        |d| d.child(self.rail(t, cx)),
                    )
                    .children(self.dock_view(dock::Side::Right, t, cx)),
            )
            .child(self.status_bar(t, cx))
            .child(widgets::footer(t))
            .children(self.new_dialog_view(t, cx))
            .children(self.wheel_view(t, cx).map(gpui::deferred))
            .children(self.key_editor_view(t, cx).map(gpui::deferred))
            .children(self.palette_view(t, cx).map(gpui::deferred))
            .children(self.settings_view(t, cx).map(gpui::deferred))
            .children(self.canvas_dialog_view(t, cx).map(gpui::deferred))
            .children(self.extensions_view(t, cx).map(gpui::deferred))
            .children(self.sheet_dialog_view(t, cx).map(gpui::deferred))
            .children(self.grid_dialog_view(t, cx).map(gpui::deferred))
            .children(self.copy_dialog_view(t, cx).map(gpui::deferred))
            .children(self.text_dialog_view(t, cx).map(gpui::deferred))
            .children(self.rotate_dialog_view(t, cx).map(gpui::deferred))
            .children(self.range_dialog_view(t, cx).map(gpui::deferred))
            .children(self.mask_fit_view(t, cx).map(gpui::deferred))
            .children(self.pivot_dialog_view(t, cx).map(gpui::deferred))
            .children(self.transform_dialog_view(t, cx).map(gpui::deferred))
            .children(self.builtins_view(t, cx).map(gpui::deferred))
            .children(self.filter_view(t, cx).map(gpui::deferred))
            .children(self.noise_view(t, cx).map(gpui::deferred))
            .children(self.hueshift_view(t, cx).map(gpui::deferred))
            .children(self.rampswap_view(t, cx).map(gpui::deferred))
            .children(self.repeats_view(t, cx).map(gpui::deferred))
            .children(self.jags_view(t, cx).map(gpui::deferred))
            .children(self.shadow_view(t, cx).map(gpui::deferred))
            .children(self.persp_view(t, cx).map(gpui::deferred))
            .children(self.angles_view(t, cx).map(gpui::deferred))
            .children(self.rampbrush_view(t, cx).map(gpui::deferred))
            .children(self.celpal_view(t, cx).map(gpui::deferred))
            .children(self.mix_view(t, cx).map(gpui::deferred))
            .children(self.tools_view(t, cx).map(gpui::deferred))
            .children(self.time_view(t, cx).map(gpui::deferred))
            .children(self.outline_view(t, cx).map(gpui::deferred))
            .children(self.map_view(t, cx).map(gpui::deferred))
            .children(self.fill_view(t, cx).map(gpui::deferred))
            .children(self.gradient_view(t, cx).map(gpui::deferred))
            .children(self.channels_view(t, cx).map(gpui::deferred))
            .children(self.alpha_view(t, cx).map(gpui::deferred))
            .children(self.profile_view(t, cx).map(gpui::deferred))
            .children(self.plot_view(t, cx).map(gpui::deferred))
            .children(self.lab_view(t, cx).map(gpui::deferred))
            .children(self.normal_view(t, cx).map(gpui::deferred))
            .children(self.grid_panel_view(t, cx).map(gpui::deferred))
            .children(self.script_dialog_view(t, cx).map(gpui::deferred))
            .children(self.perm_prompt_view(t, cx).map(gpui::deferred))
            .children(self.perm_manager_view(t, cx).map(gpui::deferred))
            .children(self.scripts_menu_view(t, cx).map(gpui::deferred))
            .children(self.console_view(t, cx).map(gpui::deferred))
            .children(self.palette_load_view(t, cx).map(gpui::deferred))
            .children(self.properties_view(t, cx).map(gpui::deferred))
            .children(self.mode_dialog_view(t, cx).map(gpui::deferred))
            .children(self.gen_dialog_view(t, cx).map(gpui::deferred))
            .children(self.menu_view(t, cx).map(gpui::deferred))
    }
}
