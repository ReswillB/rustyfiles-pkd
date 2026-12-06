use super::*;
use crate::icons::{Category, KNOWN_EXTS, category_for_ext};
use chrono::{Datelike, Days, Local, Months, NaiveDate as Date, TimeZone};
use rf_core::entry::PanelFilter;
use std::sync::Arc;

const GROUPS: [&str; 7] = [
    "Audio",
    "Video",
    "Imágenes",
    "Documentos",
    "Comprimidos",
    "Ejecutables",
    "Sin extensión",
];
const EXTRA: [&str; 4] = [
    "m4b m4p oga amr ac3 dts ape alac aifc caf midi mka wv dsf dff au mp2",
    "3gp 3g2 m2ts mts mxf vob ogv f4v divx asf rm rmvb mpeg mpg ts m2v",
    "jxl jfif jp2 dng cr3 orf raf rw2 pef tga exr hdr",
    "docm dot dotx dotm xlsm xlsb xlt xltm xltx xlam pptm pps ppsx ppsm pot potx potm thmx one pub vsd vsdx accdb mdb epub ods odg ott ots otp csv tsv",
];
fn group(ext: &str) -> u16 {
    use Category::*;
    if let Some(i) = EXTRA.iter().position(|list| list.split_whitespace().any(|s| s == ext)) {
        return 1 << i;
    }
    match category_for_ext(ext) {
        Audio => 1,
        Video => 2,
        Image => 4,
        Document | Spreadsheet | Text | Pdf => 8,
        Archive => 16,
        Executable => 32,
        _ => 0,
    }
}
fn media(e: &rf_core::entry::Entry) -> bool {
    static EXTRA_MEDIA: std::sync::LazyLock<std::collections::HashSet<&str>> =
        std::sync::LazyLock::new(|| EXTRA[..2].iter().flat_map(|s| s.split_whitespace()).collect());
    !e.is_dir() && (matches!(crate::icons::category(e), Category::Audio | Category::Video) || EXTRA_MEDIA.contains(e.ext.as_ref()))
}
fn time_mask(value: &str) -> String {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() || (digits.trim_start_matches('0').is_empty() && value.contains(':') && digits.len() < 5) {
        return String::new();
    }
    let digits = format!("{:0>5}", digits.trim_start_matches('0'));
    let n = digits.len();
    format!("{}:{}:{}", &digits[..n - 4], &digits[n - 4..n - 2], &digits[n - 2..])
}

fn seconds(s: &str) -> Option<u64> {
    let mut n = 0u64;
    for (i, v) in s.trim().split(':').enumerate() {
        let v = v.trim().parse::<u64>().ok()?;
        if i > 2 || (i > 0 && v >= 60) {
            return None;
        }
        n = n.checked_mul(60)?.checked_add(v)?;
    }
    Some(n)
}
fn relative(today: Date, n: u32, unit: usize) -> Option<(Date, Date)> {
    if n == 0 {
        return None;
    }
    let first = if unit == 2 {
        today.checked_sub_months(Months::new(n))?.succ_opt()?
    } else {
        today.checked_sub_days(Days::new(u64::from(n) * if unit == 1 { 7 } else { 1 } - 1))?
    };
    (first.year() >= 1601).then_some((first, today))
}
fn midnight(d: Date) -> Option<i64> {
    (0..24).find_map(|h| {
        Local
            .from_local_datetime(&d.and_hms_opt(h, 0, 0)?)
            .earliest()
            .map(|v| v.timestamp_millis())
    })
}
fn dates(f: &PanelFilter) -> Option<(Date, Date)> {
    let (a, b) = f.dates?;
    Some((
        Local.timestamp_millis_opt(a).single()?.date_naive(),
        Local.timestamp_millis_opt(b - 1).single()?.date_naive(),
    ))
}
fn bytes(s: &str, unit: usize) -> Option<u64> {
    let n = s.replace(',', ".").parse::<f64>().ok()? * (1u64 << (10 * unit)) as f64;
    (n >= 0. && n < u64::MAX as f64).then_some(n.round() as u64)
}
#[derive(Clone, Copy)]
enum Action {
    LiveType,
    Open(usize),
    Clear,
    Close,
    Reset,
    Apply,
    Group(usize),
    Unit(usize),
    Step(usize),
    Preset(u32),
    Month(bool),
}

pub(super) struct Menu {
    tab: Entity<FolderView>,
    path: PathBuf,
    kind: usize,
    inputs: [Entity<InputState>; 2],
    groups: u16,
    unit: usize,
    month: Date,
    range: Option<(Date, Date)>,
    anchor: Option<Date>,
    drag: bool,
    error: bool,
    _subs: Vec<Subscription>,
}
impl Menu {
    fn value(&self, i: usize, cx: &App) -> String {
        self.inputs[i].read(cx).value().trim().to_owned()
    }
    fn range(&self, cx: &App) -> Option<(Date, Date)> {
        let n = self.value(0, cx);
        if n.is_empty() {
            self.range
        } else {
            relative(Local::now().date_naive(), n.parse().ok()?, self.unit)
        }
    }
    fn apply(&self, f: &mut PanelFilter, cx: &App) -> Option<()> {
        let a = self.value(0, cx);
        let b = self.value(1, cx);
        match self.kind {
            0 => {
                f.groups = self.groups;
                f.custom = a.clone();
                f.extensions = KNOWN_EXTS
                    .iter()
                    .filter(|ext| group(ext) & self.groups != 0)
                    .map(|ext| ext.to_string())
                    .collect();
                if self.groups & 64 != 0 {
                    f.extensions.insert(String::new());
                }
                for (i, list) in EXTRA.iter().enumerate() {
                    if self.groups & (1 << i) != 0 {
                        f.extensions.extend(list.split_whitespace().map(String::from));
                    }
                }
                for part in a
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                    .filter(|v| !v.is_empty())
                {
                    let ext = part.trim_start_matches("*.").trim_start_matches('.').to_lowercase();
                    if ext.is_empty() || ext.contains(['*', '?', '/', '\\', ':']) {
                        return None;
                    }
                    f.extensions.insert(ext);
                }
                if a.is_empty() && self.groups != 0 && self.groups & 3 == 0 {
                    f.duration = None;
                }
            }
            1 | 2 => {
                let parse = |s: &str| if self.kind == 1 { bytes(s, self.unit) } else { seconds(s) };
                let lo = if a.is_empty() { 0 } else { parse(&a)? };
                let hi = if b.is_empty() { u64::MAX } else { parse(&b)? };
                if lo > hi {
                    return None;
                }
                let bounds = (!(a.is_empty() && b.is_empty())).then_some((lo, hi));
                if self.kind == 1 {
                    f.size = bounds;
                    f.size_unit = self.unit;
                } else {
                    f.duration = bounds
                }
            }
            _ => {
                let (lo, hi) = self.range(cx)?;
                f.dates = Some((midnight(lo)?, midnight(hi.succ_opt()?)?));
                f.relative = a.parse().ok().map(|n| (n, self.unit));
            }
        }
        Some(())
    }
}

impl FolderView {
    fn set_panel(&mut self, f: PanelFilter, cx: &mut Context<Self>) {
        self.duration_task = None;
        self.filter.panel = f.active().then(|| Arc::new(f));
        self.rebuild_visible();
        cx.notify();
    }
    pub(crate) fn scan_duration(&mut self, cx: &mut Context<Self>) {
        if self.duration_task.is_some() || !self.duration_dirty {
            return;
        }
        self.duration_dirty = false;
        let has = self.entries.iter().any(media);
        if self.has_media != has {
            self.has_media = has;
            cx.notify();
        }
        let Some(f) = self.filter.panel.as_ref().filter(|f| f.duration.is_some()) else {
            return;
        };
        let Some(dir) = self.location().path().map(|p| p.to_owned()) else {
            return;
        };
        let pending: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                media(e)
                    && !f
                        .seconds
                        .get(&e.name)
                        .is_some_and(|&(size, date, _)| size == e.size && date == e.modified_ms)
            })
            .map(|e| (e.name.clone(), e.size, e.modified_ms))
            .collect();
        if pending.is_empty() {
            return;
        }
        self.duration_task = Some(cx.spawn(async move |this, cx| {
            let mut values = Vec::new();
            for batch in pending.chunks(32) {
                let batch = batch.to_vec();
                let dir = dir.clone();
                values.extend(
                    cx.background_spawn(async move {
                        batch
                            .into_iter()
                            .map(|(name, size, date)| {
                                let s = rf_win::props::media_props(&dir.join(name.as_ref()))
                                    .into_iter()
                                    .find(|(key, _)| *key == "Süre")
                                    .and_then(|(_, v)| seconds(&v));
                                (name, (size, date, s))
                            })
                            .collect::<Vec<_>>()
                    })
                    .await,
                );
            }
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = v.filter.panel.as_mut() {
                    Arc::make_mut(&mut Arc::make_mut(p).seconds).extend(values);
                    v.rebuild_visible();
                }
                v.duration_task = None;
                cx.notify();
            });
        }));
    }
}

impl Workspace {
    fn open_panel_flyout(&mut self, kind: usize, pos: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let workspace = cx.entity().downgrade();
        let first = std::cell::Cell::new(true);
        let body: crate::flyout::Body = std::rc::Rc::new(move |p, popup, cx| {
            workspace
                .update(cx, |this, cx| {
                    // Subscribe inputs in the window where they receive keyboard events.
                    if first.replace(false) {
                        this.panel_action(Action::Open(kind), popup, cx);
                    }
                    match &this.panel_menu {
                        Some(m) => this.panel_popup(m, p, cx),
                        None => div().into_any_element(),
                    }
                })
                .unwrap_or_else(|_| div().into_any_element())
        });
        let explorer = cx.global::<crate::settings::Settings>().windows_file_explorer_theme;
        let key = ["filter-type", "filter-size", "filter-duration", "filter-date"][kind];
        w.defer(cx, move |w, cx| crate::flyout::toggle(key, pos, 302., body, explorer, w, cx));
    }

    pub(super) fn clear_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel_menu = None;
        self.filter_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.with_tab(cx, |v, cx| {
            v.filter.query.clear();
            v.set_panel(PanelFilter::default(), cx)
        });
    }
    fn panel_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let tab = self.active_tab().clone();
        let mut f = tab.read(cx).filter.panel.as_deref().cloned().unwrap_or_default();
        match action {
            Action::Clear => return self.clear_panel(w, cx),
            Action::Close => return self.toggle_filter_bar(w, cx),
            Action::Open(kind) => {
                let Some(path) = tab.read(cx).location().path().map(|p| p.to_owned()) else {
                    return;
                };
                let range = dates(&f);
                let month = range.map_or(Local::now().date_naive(), |r| r.1).with_day(1).unwrap();
                let unit = match kind {
                    1 => f.size.map_or(2, |_| f.size_unit),
                    3 => f.relative.map_or(0, |v| v.1),
                    _ => 0,
                };
                let inputs = [0, 1].map(|i| {
                    let hint = match kind {
                        0 => ".exe, .x, .docx",
                        3 => "N",
                        2 => "0:00:00",
                        _ => {
                            if i == 0 {
                                "Mínimo"
                            } else {
                                "Máximo"
                            }
                        }
                    };
                    let input = cx.new(|cx| {
                        let s = InputState::new(w, cx).placeholder(hint);
                        if kind == 2 {
                            s.validate(|v, _| v.len() <= 14 && v.bytes().all(|b| b.is_ascii_digit() || b == b':'))
                        } else {
                            s
                        }
                    });
                    let value = match kind {
                        0 => f.custom.clone(),
                        3 => f.relative.map(|v| v.0.to_string()).unwrap_or_default(),
                        _ => (if kind == 1 { f.size } else { f.duration })
                            .map(|(a, b)| {
                                let n = if i == 0 { a } else { b };
                                if i == 1 && n == u64::MAX {
                                    String::new()
                                } else if kind == 1 {
                                    (n as f64 / (1u64 << (10 * unit)) as f64).to_string()
                                } else {
                                    format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
                                }
                            })
                            .unwrap_or_default(),
                    };
                    input.update(cx, |s, cx| s.set_value(value, w, cx));
                    input
                });
                let sub = cx.subscribe_in(&inputs[0], w, |this, _, ev: &InputEvent, w, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if this.panel_menu.as_ref().is_some_and(|m| m.kind == 0) {
                            this.panel_action(Action::LiveType, w, cx);
                            return;
                        }
                        if let Some(m) = this.panel_menu.as_mut()
                            && m.kind == 3
                            && !m.value(0, cx).is_empty()
                        {
                            m.anchor = None;
                            m.range = None;
                            m.month = Local::now().date_naive().with_day(1).unwrap();
                        }
                        cx.notify();
                    }
                });
                let mut subs = vec![sub];
                if kind == 2 {
                    for input in &inputs {
                        subs.push(cx.subscribe_in(input, w, |_, input, ev: &InputEvent, w, cx| {
                            if matches!(ev, InputEvent::Change) {
                                let value = input.read(cx).value().to_string();
                                let masked = time_mask(&value);
                                if value != masked {
                                    input.update(cx, |s, cx| s.set_value(masked, w, cx));
                                }
                            }
                        }));
                    }
                }
                self.panel_menu = Some(Menu {
                    tab,
                    path,
                    kind,
                    inputs,
                    groups: f.groups,
                    unit,
                    month,
                    range,
                    anchor: None,
                    drag: false,
                    error: false,
                    _subs: subs,
                });
                return;
            }
            _ => (),
        }
        let Some(m) = self.panel_menu.as_mut() else { return };
        if m.tab != tab || tab.read(cx).location().path() != Some(m.path.as_path()) {
            self.panel_menu = None;
            return;
        }
        m.error = false;
        match action {
            Action::Group(i) => {
                m.groups ^= 1 << i;
                self.panel_action(Action::LiveType, w, cx);
            }
            Action::Unit(i) => m.unit = i,
            Action::Step(i) => m.unit = (m.unit + i) % 3,
            Action::Month(next) => {
                let date = if next {
                    m.month.checked_add_months(Months::new(1))
                } else {
                    m.month.checked_sub_months(Months::new(1))
                };
                if let Some(d) = date.filter(|d| (1601..=9999).contains(&d.year())) {
                    m.month = d
                }
            }
            Action::Preset(n) => {
                m.unit = 0;
                m.anchor = None;
                m.range = None;
                m.month = Local::now().date_naive().with_day(1).unwrap();
                m.inputs[0].update(cx, |s, cx| s.set_value(n.to_string(), w, cx));
            }
            Action::Apply | Action::Reset | Action::LiveType => {
                if matches!(action, Action::Reset) {
                    match m.kind {
                        0 => {
                            f.extensions.clear();
                            f.groups = 0;
                            f.custom.clear()
                        }
                        1 => f.size = None,
                        2 => f.duration = None,
                        _ => {
                            f.dates = None;
                            f.relative = None
                        }
                    }
                } else if m.apply(&mut f, cx).is_none() {
                    m.error = true;
                    return;
                }
                if !matches!(action, Action::LiveType) {
                    self.panel_menu = None;
                    cx.defer(crate::flyout::close);
                }
                tab.update(cx, |v, cx| v.set_panel(f, cx));
            }
            _ => (),
        }
    }

    pub(super) fn panel_controls(&mut self, p: &Palette, _w: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tab = self.active_tab().clone();
        let v = tab.read(cx);
        if self
            .panel_menu
            .as_ref()
            .is_some_and(|m| m.tab != tab || v.location().path() != Some(m.path.as_path()))
        {
            self.panel_menu = None;
        }
        let empty = PanelFilter::default();
        let f = v.filter.panel.as_deref().unwrap_or(&empty);
        let active = [!f.extensions.is_empty(), f.size.is_some(), f.duration.is_some(), f.dates.is_some()];
        let enabled = active[2]
            || if active[0] {
                f.extensions.iter().any(|e| group(e) & 3 != 0)
            } else {
                v.has_media
            };
        let mut out = Vec::new();
        for (i, label) in ["Tipo", "Tamaño", "Duración", "Fecha"].iter().enumerate() {
            let open = self.panel_menu.as_ref().filter(|m| m.kind == i && crate::flyout::is_open(cx));
            let mut row = div().relative();
            let label = if i == 2 && v.duration_task.is_some() { "Leyendo…" } else { label };
            let control = button(label, Action::Open(i), active[i] || open.is_some(), p, cx)
                .gap_1()
                .child(Icon::new(L::ChevronDown).size(px(13.)));
            row = row.child(if i == 2 && !enabled {
                div().opacity(0.4).text_sm().child("Duración").into_any_element()
            } else {
                control.into_any_element()
            });
            out.push(row.into_any_element());
        }
        out.push(button("Limpiar", Action::Clear, false, p, cx).into_any_element());
        out.push(button("×", Action::Close, false, p, cx).into_any_element());
        out
    }
    fn panel_popup(&self, m: &Menu, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let mut menu = v_flex()
            .w(px(302.))
            .p_3()
            .gap_2()
            .occlude()
            .text_sm()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                "escape" => {
                    this.panel_menu = None;
                    cx.defer(crate::flyout::close);
                    cx.stop_propagation();
                    cx.notify()
                }
                "enter" => {
                    this.panel_action(Action::Apply, w, cx);
                    cx.stop_propagation()
                }
                _ => (),
            }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(["Tipo de archivo", "Tamaño", "Duración", "Fecha de modificación"][m.kind]),
            );
        let input = |i: usize| div().flex_1().min_w_0().child(crate::text_menu::input(&m.inputs[i]));
        match m.kind {
            0 => {
                for (i, label) in GROUPS.iter().enumerate() {
                    let on = m.groups & (1 << i) != 0;
                    menu = menu.child(
                        button(label, Action::Group(i), on, p, cx)
                            .justify_between()
                            .when(on, |d| d.child(Icon::new(L::Check).size(px(14.)))),
                    );
                }
                menu = menu.child("Extensiones adicionales").child(h_flex().child(input(0)));
            }
            1 | 2 => {
                if m.kind == 1 {
                    menu = menu.child(
                        h_flex().children(
                            ["B", "KB", "MB", "GB"]
                                .iter()
                                .enumerate()
                                .map(|(i, l)| button(l, Action::Unit(i), i == m.unit, p, cx)),
                        ),
                    );
                } else {
                    menu = menu.child(
                        h_flex()
                            .gap_2()
                            .text_color(p.text_secondary)
                            .child(div().flex_1().child("Mínimo"))
                            .child(div().flex_1().child("Máximo")),
                    );
                }
                menu = menu.child(h_flex().gap_2().child(input(0)).child(input(1)));
            }
            _ => menu = menu.child(self.calendar(m, p, cx)),
        }
        if m.error {
            menu = menu.child("Revisa los valores y el rango.");
        }
        menu.child(
            h_flex()
                .justify_between()
                .child(
                    if m.kind == 3
                        && let Some((a, b)) = m.range(cx)
                    {
                        h_flex()
                            .text_xs()
                            .child(format!("{} – {}", a.format("%d/%m/%Y"), b.format("%d/%m/%Y")))
                            .child(button("× ", Action::Reset, false, p, cx))
                            .into_any_element()
                    } else {
                        button("Quitar", Action::Reset, false, p, cx).into_any_element()
                    },
                )
                .when(m.kind != 0, |row| {
                    row.child(button("Aplicar", Action::Apply, true, p, cx).bg(p.accent).text_color(p.accent_text))
                }),
        )
        .into_any_element()
    }
    fn calendar(&self, m: &Menu, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let range = m.range(cx);
        let mut presets = h_flex().rounded(theme::RADIUS_SM).border_1().border_color(p.border);
        for (l, n) in [("Hoy", 1), ("7D", 7), ("30D", 30)] {
            presets = presets.child(button(l, Action::Preset(n), m.unit == 0 && m.value(0, cx) == n.to_string(), p, cx));
        }
        let mut presets = h_flex().gap_1().child(presets);
        let mut arrows = v_flex();
        for (i, ico) in [(1, L::ChevronUp), (2, L::ChevronDown)] {
            arrows = arrows.child(
                button(if i == 1 { " " } else { "  " }, Action::Step(i), false, p, cx)
                    .px_0()
                    .h(px(14.))
                    .w(px(20.))
                    .child(Icon::new(ico).size(px(12.))),
            );
        }
        let unit = h_flex()
            .gap_1()
            .child(["D", "S", "M"][m.unit])
            .child(arrows)
            .on_scroll(cx.listener(|this, e: &ScrollEvent, w, cx| {
                let y = e.delta.pixel_delta(px(20.)).y;
                if y != px(0.) {
                    this.panel_action(Action::Step(if y > px(0.) { 1 } else { 2 }), w, cx)
                }
                cx.stop_propagation();
            }));
        presets = presets.child(
            h_flex()
                .flex_1()
                .min_w_0()
                .px_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.accent)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::text_menu::input(&m.inputs[0]).appearance(false)),
                )
                .child(unit),
        );
        let month = [
            "Enero",
            "Febrero",
            "Marzo",
            "Abril",
            "Mayo",
            "Junio",
            "Julio",
            "Agosto",
            "Septiembre",
            "Octubre",
            "Noviembre",
            "Diciembre",
        ][m.month.month0() as usize];
        let mut grid = v_flex()
            .gap_1()
            .child(presets)
            .child(
                h_flex()
                    .justify_between()
                    .child(button("‹", Action::Month(false), false, p, cx))
                    .child(format!("{} {}", month, m.month.year()))
                    .child(button("›", Action::Month(true), false, p, cx)),
            )
            .child(h_flex().children(
                ["D", "L", "M", "X", "J", "V", "S"].map(|s| h_flex().flex_1().justify_center().text_color(p.text_secondary).child(s)),
            ));
        let start = m.month - Days::new(m.month.weekday().num_days_from_sunday().into());
        for week in 0..6u64 {
            let mut row = h_flex();
            if week >= 4 && (start + Days::new(week * 7)).month() != m.month.month() {
                break;
            }
            for col in 0..7 {
                let d = start + Days::new(week * 7 + col);
                let selected = range.is_some_and(|(a, b)| a <= d && d <= b);
                let end = range.is_some_and(|(a, b)| a == d || b == d);
                let hover = p.hover;
                row = row.child(
                    h_flex()
                        .flex_1()
                        .justify_center()
                        .h(px(27.))
                        .cursor_pointer()
                        .when(d.month() != m.month.month(), |v| v.text_color(p.text_secondary))
                        .when(selected, |v| v.bg(p.selection))
                        .when(end, |v| v.rounded(theme::RADIUS_SM).bg(p.accent).text_color(p.accent_text))
                        .when(!selected, |v| v.hover(move |s| s.bg(hover)))
                        .child(d.day().to_string())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, w, cx| {
                                if let Some(m) = this.panel_menu.as_mut() {
                                    m.inputs[0].update(cx, |s, cx| s.set_value("", w, cx));
                                    if let Some(a) = m.anchor.take() {
                                        m.range = Some((a.min(d), a.max(d)));
                                        m.drag = false
                                    } else {
                                        m.anchor = Some(d);
                                        m.range = Some((d, d));
                                        m.drag = true
                                    }
                                    cx.notify();
                                }
                            }),
                        )
                        .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                            if let Some(m) = this.panel_menu.as_mut()
                                && m.drag
                                && e.pressed_button == Some(MouseButton::Left)
                                && let Some(a) = m.anchor
                            {
                                let r = Some((a.min(d), a.max(d)));
                                if m.range != r {
                                    m.range = r;
                                    cx.notify()
                                }
                            }
                        })),
                );
            }
            grid = grid.child(row);
        }
        grid.on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = this.panel_menu.as_mut()
                    && m.drag
                {
                    m.drag = false;
                    if m.range.is_some_and(|(a, b)| a != b) {
                        m.anchor = None
                    }
                    cx.notify();
                }
            }),
        )
        .into_any_element()
    }
}
fn button(label: &'static str, action: Action, on: bool, p: &Palette, cx: &Context<Workspace>) -> Stateful<Div> {
    let hover = p.hover;
    let control = h_flex()
        .id(SharedString::from(format!("panel-{label}")))
        .h(px(29.))
        .px_2()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .when(on, |v| v.bg(p.selection).border_1().border_color(p.accent))
        .child(label);
    if let Action::Open(kind) = action {
        let anchor = std::rc::Rc::new(std::cell::Cell::new(point(px(0.), px(0.))));
        let bounds = anchor.clone();
        control
            .relative()
            .child(
                canvas(move |b, _, _| bounds.set(point(b.origin.x, b.bottom())), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_click(cx.listener(move |this, _, w, cx| this.open_panel_flyout(kind, anchor.get(), w, cx)))
    } else {
        control.on_click(cx.listener(move |this, _, w, cx| {
            this.panel_action(action, w, cx);
            w.refresh();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Date, KNOWN_EXTS, bytes, group, relative, seconds};
    #[test]
    fn ranges() {
        assert_eq!(super::time_mask("130"), "0:01:30");
        assert_eq!(super::time_mask("0:01:305"), "0:13:05");
        assert_eq!(super::time_mask("0:00:0"), "");
        let d = Date::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(relative(d, 90, 0).unwrap().0.to_string(), "2026-09-08");
        assert_eq!(relative(d, 1, 1), relative(d, 7, 0));
        assert_eq!(relative(d, 1, 2).unwrap().0.to_string(), "2026-11-07");
        assert!(relative(d, 0, 0).is_none());
        assert_eq!(seconds("01:02:03"), Some(3723));
        assert_eq!(seconds("1:60"), None);
        assert_eq!(bytes("1,5", 1), Some(1536));
        for ext in ["doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf"] {
            assert_eq!(group(ext), 8, "{ext}");
            assert!(KNOWN_EXTS.contains(&ext));
        }
    }
}
