use std::cell::{Cell, RefCell};

use windui::core::{EventCtx, Widget};
use windui::event::{CursorShape, Event, MouseButton, PointerKind};
use windui::geometry::{Color, Corners, Point, Rect, Size};
use windui::render::image::Fit;
use windui::render::{Canvas, Paint};
use windui::spec::Align;
use windui::style::Style;
use windui::text::{TextEngine, TextStyle};

use crate::listing::{is_this_pc, Entry, HEADER_H, ROW_H};
use crate::model::{fmt_mtime, Shared};
use crate::sys;
use crate::util::{fmt_size, path_texts};

// Cobalt & Porcelain palette (same family as the native version)
pub const C_BG: u32 = 0xE9F0F9;
pub const C_WHITE: u32 = 0xFFFFFF;
pub const C_TEXT: u32 = 0x0F172A;
pub const C_SUBTEXT: u32 = 0x5B6B82;
pub const C_MUTED: u32 = 0x8496AE;
pub const C_ACCENT: u32 = 0x2563EB;
pub const C_ACCENT_SOFT: u32 = 0xDBEAFE;
pub const C_TAB_BG: u32 = 0xEDF4FC;
pub const C_CARD_BORDER: u32 = 0xD3DFEF;
pub const C_SELECT: u32 = 0xD7E8FF;
pub const C_SELECT_INACTIVE: u32 = 0xE9F1FC;
pub const C_HOVER: u32 = 0xF0F6FE;
pub const C_LINE: u32 = 0xE3ECF8;

fn paint(hex: u32) -> Paint {
    Paint::fill(Color::hex(hex))
}

const TAB_H: i32 = 32;
const TAB_GAP: i32 = 4;
const TAB_PAD_X: i32 = 8;
const TAB_PAD_TOP: i32 = 7;
const TAB_ROW_GAP: i32 = 4;
const PLUS_W: i32 = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabHit {
    Tab(usize),
    Close(usize),
    Plus,
    Blank,
}

struct TabBarCache {
    hits: Vec<(Rect, TabHit)>,
    widths: Vec<i32>,
    tab_rects: Vec<Rect>,
}

pub struct TabBar {
    shared: Shared,
    pane: usize,
    hover_tab: Cell<i32>,
    hover_close: Cell<i32>,
    hover_plus: Cell<bool>,
    press_tab: Cell<i32>,
    press_pos: Cell<(i32, i32)>,
    drag_active: Cell<bool>,
    drag_to: Cell<i32>,
    drag_marker: Cell<Rect>,
    cache: RefCell<TabBarCache>,
}

impl TabBar {
    pub fn new(shared: Shared, pane: usize) -> Self {
        TabBar {
            shared,
            pane,
            hover_tab: Cell::new(-1),
            hover_close: Cell::new(-1),
            hover_plus: Cell::new(false),
            press_tab: Cell::new(-1),
            press_pos: Cell::new((0, 0)),
            drag_active: Cell::new(false),
            drag_to: Cell::new(-1),
            drag_marker: Cell::new(Rect::default()),
            cache: RefCell::new(TabBarCache {
                hits: Vec::new(),
                widths: Vec::new(),
                tab_rects: Vec::new(),
            }),
        }
    }

    /// 根据指针位置计算拖放落点（最终索引与插入指示条位置）。
    /// 返回 true 表示指示状态发生变化，需要重绘。
    fn update_drag_target(&self, pos: Point) -> bool {
        let cache = self.cache.borrow();
        let rects = &cache.tab_rects;
        let n = rects.len();
        let from = self.press_tab.get();
        if n == 0 || from < 0 || (from as usize) >= n {
            return false;
        }
        let from = from as usize;

        // 按行分组：windui 的标签等宽等高，行内 y 相同。
        let mut row_start = 0usize;
        let mut best_row_start = 0usize;
        let mut best_dist = i32::MAX;
        while row_start < n {
            let mut row_end = row_start + 1;
            while row_end < n && rects[row_end].y == rects[row_start].y {
                row_end += 1;
            }
            let r = rects[row_start];
            let top = r.y;
            let bottom = r.y + r.h;
            let dist = if pos.y < top {
                top - pos.y
            } else if pos.y > bottom {
                pos.y - bottom
            } else {
                0
            };
            if dist < best_dist {
                best_dist = dist;
                best_row_start = row_start;
            }
            row_start = row_end;
        }

        // 拖出标签栏上下范围时取消落点，避免松手时意外排序。
        if best_dist > 14 {
            let changed = self.drag_to.get() != -1 || self.drag_marker.get().w > 0;
            self.drag_to.set(-1);
            self.drag_marker.set(Rect::default());
            return changed;
        }

        let row_y = rects[best_row_start].y;
        let mut row_end = best_row_start + 1;
        while row_end < n && rects[row_end].y == row_y {
            row_end += 1;
        }
        let row_len = row_end - best_row_start;
        let mut gap_in_row = row_len;
        for (k, r) in rects[best_row_start..row_end].iter().enumerate() {
            if pos.x < r.x + r.w / 2 {
                gap_in_row = k;
                break;
            }
        }
        let gap = best_row_start + gap_in_row;
        let to = if gap > from { gap - 1 } else { gap };
        let marker = if to != from {
            let x = if gap_in_row == 0 {
                rects[best_row_start].x - 2
            } else if gap_in_row == row_len {
                let last = rects[row_end - 1];
                last.x + last.w + 1
            } else {
                let left = rects[best_row_start + gap_in_row - 1];
                let right = rects[best_row_start + gap_in_row];
                (left.x + left.w + right.x) / 2 - 1
            };
            Rect::new(x, row_y + 3, 3, TAB_H - 6)
        } else {
            Rect::default()
        };
        let new_to = if marker.w > 0 { to as i32 } else { -1 };
        let old_to = self.drag_to.get();
        let old_marker = self.drag_marker.get();
        self.drag_to.set(new_to);
        self.drag_marker.set(marker);
        old_to != new_to || old_marker != marker
    }

    fn compute_widths(&self, text: &mut dyn TextEngine) -> Vec<i32> {
        let core = self.shared.0.borrow();
        let ts = TextStyle::new(12.5).with_weight(600);
        core.model.panes[self.pane]
            .tabs
            .iter()
            .map(|t| {
                let w = text.advance(&t.title(), &ts).ceil() as i32 + 44;
                w.clamp(88, 190)
            })
            .collect()
    }

    fn hit_at(&self, pos: Point) -> TabHit {
        let cache = self.cache.borrow();
        for (r, h) in cache.hits.iter().rev() {
            if r.contains(pos) {
                return *h;
            }
        }
        TabHit::Blank
    }
}

struct TabLayoutOut {
    rects: Vec<Rect>,
    plus: Rect,
    height: i32,
}

fn layout_tabs(avail_w: i32, widths: &[i32]) -> TabLayoutOut {
    let pad_x = TAB_PAD_X;
    let top = TAB_PAD_TOP;
    let avail_w = avail_w.max(pad_x * 2 + 120);
    let max_w = (avail_w - pad_x * 2).max(60);
    let mut rects = Vec::with_capacity(widths.len());
    let mut row = 0i32;
    let mut x = pad_x;
    for &w0 in widths {
        let w = w0.min(max_w);
        if x > pad_x && x + w > avail_w - pad_x {
            row += 1;
            x = pad_x;
        }
        rects.push(Rect::new(x, top + row * (TAB_H + TAB_ROW_GAP), w, TAB_H));
        x += w + TAB_GAP;
    }
    if x > pad_x && x + PLUS_W > avail_w - pad_x {
        row += 1;
        x = pad_x;
    }
    let plus = Rect::new(x, top + row * (TAB_H + TAB_ROW_GAP), PLUS_W, TAB_H);
    let rows = row + 1;
    let height = top + rows * TAB_H + (rows - 1) * TAB_ROW_GAP + 6;
    TabLayoutOut {
        rects,
        plus,
        height,
    }
}

impl Widget for TabBar {
    fn measure(&self, avail: Size, _style: &Style, text: &mut dyn TextEngine) -> Size {
        let widths = self.compute_widths(text);
        let w = if avail.w > 80 { avail.w } else { 360 };
        let lay = layout_tabs(w, &widths);
        let h = lay.height;
        self.cache.borrow_mut().widths = widths;
        Size::new(w, h)
    }

    fn paint(
        &self,
        bounds: Rect,
        content: Rect,
        _focused: bool,
        _enabled: bool,
        canvas: &mut dyn Canvas,
        _style: &Style,
    ) {
        // soft dock background with rounded top corners, matching the pane card
        canvas.fill_round_rect_corners(
            bounds.x as f32,
            bounds.y as f32,
            bounds.w as f32,
            bounds.h as f32,
            Corners::top(14.0),
            &paint(C_TAB_BG),
        );
        // subtle bottom divider
        canvas.fill_rect(
            content.x as f32,
            (content.bottom() - 1) as f32,
            content.w as f32,
            1.0,
            &paint(0xDCE8F7),
        );

        let (tabs_info, active_idx, widths) = {
            let core = self.shared.0.borrow();
            let pane = &core.model.panes[self.pane];
            let info: Vec<(String, bool)> = pane
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| (t.title(), i == pane.active))
                .collect();
            let widths = self.cache.borrow().widths.clone();
            (info, pane.active, widths)
        };
        let widths_owned;
        let widths_ref: &[i32] = if widths.len() == tabs_info.len() {
            &widths
        } else {
            let ts = TextStyle::new(12.5).with_weight(600);
            widths_owned = tabs_info
                .iter()
                .map(|(name, _)| {
                    (canvas.text_advance(name, &ts).ceil() as i32 + 44).clamp(88, 190)
                })
                .collect::<Vec<_>>();
            &widths_owned
        };
        let lay = layout_tabs(content.w, widths_ref);
        let ox = content.x;
        let oy = content.y;
        let drag_active = self.drag_active.get();
        let drag_from = if drag_active { self.press_tab.get() } else { -1 };
        let mut tab_rects: Vec<Rect> = Vec::with_capacity(lay.rects.len());

        let mut hits: Vec<(Rect, TabHit)> = vec![(content, TabHit::Blank)];
        for (i, r0) in lay.rects.iter().enumerate() {
            let r = Rect::new(ox + r0.x, oy + r0.y, r0.w, r0.h);
            tab_rects.push(r);
            let is_active = i == active_idx;
            let is_dragging = drag_active && i as i32 == drag_from;
            let hovered = !drag_active && self.hover_tab.get() == i as i32;
            let close_hover = !drag_active && self.hover_close.get() == i as i32;
            if is_dragging {
                canvas.fill_round_rect(
                    r.x as f32,
                    r.y as f32,
                    r.w as f32,
                    r.h as f32,
                    10.0,
                    &paint(C_ACCENT_SOFT),
                );
                canvas.stroke_round_rect(
                    r.x as f32 + 0.75,
                    r.y as f32 + 0.75,
                    r.w as f32 - 1.5,
                    r.h as f32 - 1.5,
                    10.0,
                    1.5,
                    &paint(C_ACCENT),
                );
            } else if is_active {
                canvas.fill_round_rect(
                    r.x as f32,
                    r.y as f32,
                    r.w as f32,
                    r.h as f32,
                    10.0,
                    &paint(C_WHITE),
                );
                canvas.stroke_round_rect(
                    r.x as f32 + 0.5,
                    r.y as f32 + 0.5,
                    r.w as f32 - 1.0,
                    r.h as f32 - 1.0,
                    10.0,
                    1.0,
                    &paint(0xC7DAF5),
                );
            } else if hovered {
                canvas.fill_round_rect(
                    r.x as f32,
                    r.y as f32,
                    r.w as f32,
                    r.h as f32,
                    10.0,
                    &paint(0xDFECFC),
                );
            }
            let (label, _) = &tabs_info[i];
            let ts = TextStyle::new(12.5).with_weight(if is_active { 600 } else { 500 });
            let color = if is_active || is_dragging {
                Color::hex(C_ACCENT)
            } else if hovered {
                Color::hex(0x334155)
            } else {
                Color::hex(C_SUBTEXT)
            };
            let label_rect = Rect::new(r.x + 12, r.y, (r.w - 38).max(10), r.h);
            let shown = elide(canvas, label, &ts, (r.w - 42).max(10) as f32);
            canvas.draw_text(&shown, label_rect, color, Align::Start, &ts);

            // small × close affordance: active, hovered, or close-hovered tabs
            let show_close = (is_active || hovered || close_hover) && !drag_active;
            let cr = Rect::new(r.x + r.w - 24, r.y + (TAB_H - 16) / 2, 16, 16);
            if show_close {
                if close_hover {
                    canvas.fill_circle(
                        cr.x as f32 + 8.0,
                        cr.y as f32 + 8.0,
                        8.0,
                        &paint(0xD5E4FB),
                    );
                }
                let cx = cr.x as f32 + 8.0;
                let cy = cr.y as f32 + 8.0;
                let pc = if close_hover {
                    Color::hex(0x1D4ED8)
                } else if is_active {
                    Color::hex(0x5B7BAF)
                } else {
                    Color::hex(0x8AA0BF)
                };
                canvas.draw_line(cx - 3.0, cy - 3.0, cx + 3.0, cy + 3.0, 1.4, &Paint::fill(pc));
                canvas.draw_line(cx + 3.0, cy - 3.0, cx - 3.0, cy + 3.0, 1.4, &Paint::fill(pc));
            }
            if is_active && !is_dragging {
                // accent underline inside the active tab
                canvas.fill_round_rect(
                    (r.x + 12) as f32,
                    (r.bottom() - 4) as f32,
                    (r.w - 24) as f32,
                    2.5,
                    1.25,
                    &paint(C_ACCENT),
                );
            }
            hits.push((r, TabHit::Tab(i)));
            if show_close {
                hits.push((cr, TabHit::Close(i)));
            }
        }

        // "+" new tab button
        let pr = Rect::new(ox + lay.plus.x, oy + lay.plus.y, lay.plus.w, lay.plus.h);
        let plus_hover = self.hover_plus.get();
        canvas.fill_round_rect(
            pr.x as f32 + 1.0,
            pr.y as f32 + 1.0,
            pr.w as f32 - 2.0,
            pr.h as f32 - 2.0,
            9.0,
            &paint(if plus_hover { 0xC7DDFB } else { 0xDCEAFC }),
        );
        let px = pr.x as f32 + pr.w as f32 / 2.0;
        let py = pr.y as f32 + pr.h as f32 / 2.0;
        let pc = Paint::fill(Color::hex(C_ACCENT));
        canvas.draw_line(px - 5.0, py, px + 5.0, py, 1.8, &pc);
        canvas.draw_line(px, py - 5.0, px, py + 5.0, 1.8, &pc);
        hits.push((pr, TabHit::Plus));

        if drag_active {
            let marker = self.drag_marker.get();
            if marker.w > 0 {
                canvas.fill_round_rect(
                    marker.x as f32,
                    marker.y as f32,
                    marker.w as f32,
                    marker.h as f32,
                    1.5,
                    &paint(C_ACCENT),
                );
            }
        }

        let mut cache = self.cache.borrow_mut();
        cache.hits = hits;
        cache.tab_rects = tab_rects;
    }

    fn on_event(&mut self, ctx: &mut EventCtx, ev: &Event) -> bool {
        let Event::Pointer(p) = ev else {
            return false;
        };
        match p.kind {
            PointerKind::Move => {
                if self.press_tab.get() >= 0 {
                    if !self.drag_active.get() {
                        let (sx, sy) = self.press_pos.get();
                        let dx = p.pos.x - sx;
                        let dy = p.pos.y - sy;
                        if dx * dx + dy * dy >= 36 {
                            self.drag_active.set(true);
                            self.hover_tab.set(-1);
                            self.hover_close.set(-1);
                            self.hover_plus.set(false);
                            ctx.mark_dirty();
                        }
                    }
                    if self.drag_active.get() {
                        if self.update_drag_target(p.pos) {
                            ctx.mark_dirty();
                        }
                        return true;
                    }
                }
                let hit = self.hit_at(p.pos);
                let (mut t, mut c, mut pl) = (-1i32, -1i32, false);
                match hit {
                    TabHit::Tab(i) => {
                        t = i as i32;
                    }
                    TabHit::Close(i) => {
                        t = i as i32;
                        c = i as i32;
                    }
                    TabHit::Plus => pl = true,
                    TabHit::Blank => {}
                }
                let changed = self.hover_tab.get() != t
                    || self.hover_close.get() != c
                    || self.hover_plus.get() != pl;
                if changed {
                    self.hover_tab.set(t);
                    self.hover_close.set(c);
                    self.hover_plus.set(pl);
                    ctx.mark_dirty();
                }
                true
            }
            PointerKind::Leave => {
                if self.hover_tab.get() >= 0 || self.hover_close.get() >= 0 || self.hover_plus.get() {
                    self.hover_tab.set(-1);
                    self.hover_close.set(-1);
                    self.hover_plus.set(false);
                    ctx.mark_dirty();
                }
                false
            }
            PointerKind::Down if p.button == MouseButton::Left => {
                // 清理可能残留的上一次按压 / 拖拽状态
                if self.press_tab.get() >= 0 {
                    self.press_tab.set(-1);
                    self.drag_active.set(false);
                    self.drag_to.set(-1);
                    self.drag_marker.set(Rect::default());
                    ctx.release_capture();
                }
                match self.hit_at(p.pos) {
                    TabHit::Tab(i) => {
                        {
                            let mut core = self.shared.0.borrow_mut();
                            core.activate_tab(self.pane, i);
                        }
                        self.press_tab.set(i as i32);
                        self.press_pos.set((p.pos.x, p.pos.y));
                        self.drag_active.set(false);
                        self.drag_to.set(-1);
                        self.drag_marker.set(Rect::default());
                        ctx.capture();
                        ctx.mark_dirty_all();
                    }
                    TabHit::Close(i) => {
                        {
                            let mut core = self.shared.0.borrow_mut();
                            core.close_tab(self.pane, i);
                        }
                        ctx.mark_layout_dirty();
                        ctx.mark_dirty_all();
                    }
                    TabHit::Plus => {
                        {
                            let mut core = self.shared.0.borrow_mut();
                            core.new_tab(self.pane);
                        }
                        ctx.mark_layout_dirty();
                        ctx.mark_dirty_all();
                    }
                    TabHit::Blank => {
                        if p.click_count >= 2 {
                            {
                                let mut core = self.shared.0.borrow_mut();
                                core.new_tab(self.pane);
                            }
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }
                    }
                }
                true
            }
            PointerKind::Up if p.button == MouseButton::Left => {
                if self.press_tab.get() < 0 {
                    return false;
                }
                let from = self.press_tab.get();
                let was_drag = self.drag_active.get();
                let to = self.drag_to.get();
                self.press_tab.set(-1);
                self.drag_active.set(false);
                self.drag_to.set(-1);
                self.drag_marker.set(Rect::default());
                ctx.release_capture();
                if was_drag && from >= 0 && to >= 0 && to != from {
                    {
                        let mut core = self.shared.0.borrow_mut();
                        core.move_tab(self.pane, from as usize, to as usize);
                    }
                    ctx.mark_layout_dirty();
                }
                ctx.mark_dirty_all();
                true
            }
            _ => false,
        }
    }

    fn cursor(&self) -> CursorShape {
        if self.drag_active.get() {
            CursorShape::SizeAll
        } else {
            CursorShape::Arrow
        }
    }
}

// ---------------------------------------------------------------------------
// File list
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Cols {
    name_x: i32,
    name_w: i32,
    date_x: i32,
    date_w: i32,
    type_x: i32,
    type_w: i32,
    size_x: i32,
    size_w: i32,
    show_type: bool,
}

fn column_layout(w: i32) -> Cols {
    let right = (w - 14).max(120);
    let size_w = 62;
    let size_x = right - size_w;
    let date_w = if w >= 520 { 122 } else { 108 };
    let date_x = size_x - 10 - date_w;
    let show_type = w >= 430;
    let type_w = if show_type { 68 } else { 0 };
    let type_x = if show_type { date_x - 10 - type_w } else { date_x };
    let name_x = 40;
    let name_w = (type_x - 8 - name_x).max(60);
    Cols {
        name_x,
        name_w,
        date_x,
        date_w,
        type_x,
        type_w,
        size_x,
        size_w,
        show_type,
    }
}

struct FileHits {
    bounds: Rect,
    cols: Cols,
    headers: [Rect; 4],
    track: Rect,
    thumb: Option<Rect>,
    max_scroll: f32,
}

impl Default for FileHits {
    fn default() -> Self {
        FileHits {
            bounds: Rect::default(),
            cols: column_layout(400),
            headers: [Rect::default(); 4],
            track: Rect::default(),
            thumb: None,
            max_scroll: 0.0,
        }
    }
}

fn schedule_open_with_shell(ctx: &mut EventCtx, sh: Shared, path: std::path::PathBuf) {
    ctx.defer_blocking(move || {
        if let Err(err) = sys::open_with_shell(&path) {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let mut c = sh.0.borrow_mut();
            c.set_msg(format!("{}：{}", err, name));
            c.publish();
        }
    });
}

pub struct FileList {
    shared: Shared,
    pane: usize,
    hover_row: Cell<i32>,
    hover_header: Cell<i32>,
    drag_active: Cell<bool>,
    drag_grab: Cell<i32>,
    thumb_h: Cell<i32>,
    hits: RefCell<FileHits>,
}

impl FileList {
    pub fn new(shared: Shared, pane: usize) -> Self {
        FileList {
            shared,
            pane,
            hover_row: Cell::new(-1),
            hover_header: Cell::new(-1),
            drag_active: Cell::new(false),
            drag_grab: Cell::new(0),
            thumb_h: Cell::new(0),
            hits: RefCell::new(FileHits::default()),
        }
    }

    fn header_col_at(&self, pos: Point) -> i32 {
        let hits = self.hits.borrow();
        for (i, r) in hits.headers.iter().enumerate() {
            if r.contains(pos) {
                return i as i32;
            }
        }
        -1
    }

    fn apply_scroll_drag(&self, pos: Point) -> bool {
        let hits = self.hits.borrow();
        if hits.max_scroll <= 0.5 {
            return false;
        }
        let track = hits.track;
        let thumb_h = self.thumb_h.get().max(1);
        let span = (track.h - thumb_h).max(1) as f32;
        let top = pos.y - self.drag_grab.get() - track.y;
        let ratio = (top as f32 / span).clamp(0.0, 1.0);
        let scroll = ratio * hits.max_scroll;
        drop(hits);
        if let Some(tab) = self.shared.0.borrow_mut().model.panes[self.pane].active_tab_mut() {
            tab.scroll = scroll;
            tab.clamp_scroll();
        }
        true
    }

    fn row_at(&self, pos: Point) -> Option<usize> {
        let hits = self.hits.borrow();
        let b = hits.bounds;
        let view_top = b.y + HEADER_H;
        if pos.y < view_top || pos.y >= b.bottom() {
            return None;
        }
        let core = self.shared.0.borrow();
        let tab = core.model.panes[self.pane].active_tab()?;
        let idx = ((pos.y - view_top) as f32 + tab.scroll) / ROW_H as f32;
        if idx < 0.0 {
            return None;
        }
        let idx = idx as usize;
        if idx < tab.entries.len() {
            Some(idx)
        } else {
            None
        }
    }

    fn icon_key(e: &Entry) -> String {
        if e.is_drive {
            return "drive".to_string();
        }
        if e.is_dir {
            return "dir".to_string();
        }
        let ext = e
            .path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext.is_empty() {
            "file".to_string()
        } else if ext == "exe" || ext == "lnk" || ext == "ico" || ext == "cur" {
            format!("p:{}", e.path.to_string_lossy())
        } else {
            format!("e:{}", ext)
        }
    }

    fn build_menu(self_shared: &Shared, pane: usize, row: Option<usize>) -> Vec<windui::event::MenuItem> {
        use windui::event::MenuItem;
        let has_sel = row.is_some();
        let entry_info = row.and_then(|i| {
            let core = self_shared.0.borrow();
            core.model.panes[pane]
                .active_tab()
                .and_then(|t| t.entries.get(i))
                .map(|e| (e.path.clone(), e.is_dir || e.is_drive))
        });
        let entry_paths = entry_info.as_ref().map(|(p, _)| path_texts(p));
        let is_dir_sel = entry_info.as_ref().map(|(_, is_dir)| *is_dir).unwrap_or(false);
        let (in_pc, has_clip, sel_is_drive) = {
            let core = self_shared.0.borrow();
            let in_pc = core.model.panes[pane]
                .active_tab()
                .map(|t| is_this_pc(&t.target))
                .unwrap_or(true);
            let has_clip = !core.model.clipboard.is_empty();
            let sel_is_drive = row
                .and_then(|i| {
                    core.model.panes[pane]
                        .active_tab()
                        .and_then(|t| t.entries.get(i))
                        .map(|e| e.is_drive)
                })
                .unwrap_or(false);
            (in_pc, has_clip, sel_is_drive)
        };

        let mut items = Vec::new();
        if let Some(i) = row {
            let sh = self_shared.clone();
            items.push(
                MenuItem::run(
                    "打开",
                    move |ctx| {
                        let pending = {
                            let mut c = sh.0.borrow_mut();
                            let pending = c.open_entry_at(pane, i);
                            c.publish();
                            pending
                        };
                        if let Some(path) = pending {
                            schedule_open_with_shell(ctx, sh.clone(), path);
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                )
                .enabled(has_sel),
            );
            if is_dir_sel {
                let sh = self_shared.clone();
                items.push(
                    MenuItem::run(
                        "在新标签页打开",
                        move |ctx| {
                            {
                                let mut c = sh.0.borrow_mut();
                                c.open_entry_new_tab(pane, i);
                            }
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        },
                        false,
                    )
                    .enabled(has_sel),
                );
            }
            if let Some((target_path, is_dir_or_drive)) = entry_info {
                let reveal_path = target_path.clone();
                items.push(
                    MenuItem::run(
                        if is_dir_or_drive {
                            "在资源管理器中打开"
                        } else {
                            "在资源管理器中显示"
                        },
                        move |ctx| {
                            if let Err(e) = sys::reveal_in_explorer(&reveal_path, is_dir_or_drive) {
                                ctx.toast_err(e);
                            }
                        },
                        false,
                    )
                    .enabled(has_sel),
                );
                let sh = self_shared.clone();
                items.push(
                    MenuItem::run(
                        "查看属性",
                        move |ctx| {
                            let path = target_path.clone();
                            let sh = sh.clone();
                            ctx.defer_blocking(move || {
                                if let Err(e) = sys::show_properties(&path) {
                                    let mut c = sh.0.borrow_mut();
                                    c.set_msg(e);
                                    c.publish();
                                }
                            });
                        },
                        false,
                    )
                    .enabled(has_sel),
                );
            }
            items.push(MenuItem::separator());
            let sh = self_shared.clone();
            items.push(
                MenuItem::run(
                    "复制",
                    move |ctx| {
                        {
                            let mut c = sh.0.borrow_mut();
                            c.copy_selected(false);
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                )
                .enabled(has_sel && !sel_is_drive),
            );
            let sh = self_shared.clone();
            items.push(
                MenuItem::run(
                    "剪切",
                    move |ctx| {
                        {
                            let mut c = sh.0.borrow_mut();
                            c.copy_selected(true);
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                )
                .enabled(has_sel && !sel_is_drive),
            );
            let sh = self_shared.clone();
            items.push(
                MenuItem::run(
                    "粘贴",
                    move |ctx| {
                        {
                            let mut c = sh.0.borrow_mut();
                            c.paste();
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                )
                .enabled(has_clip && !in_pc),
            );
            if let Some((full_path, parent_path)) = entry_paths.clone() {
                let sh = self_shared.clone();
                items.push(MenuItem::run(
                    "复制路径",
                    move |ctx| {
                        ctx.clipboard_set(&full_path);
                        {
                            let mut c = sh.0.borrow_mut();
                            c.set_msg("已复制路径到剪贴板");
                            c.publish();
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                ));
                if let Some(parent_path) = parent_path {
                    let sh = self_shared.clone();
                    items.push(MenuItem::run(
                        "复制所在目录",
                        move |ctx| {
                            ctx.clipboard_set(&parent_path);
                            {
                                let mut c = sh.0.borrow_mut();
                                c.set_msg("已复制所在目录到剪贴板");
                                c.publish();
                            }
                            ctx.mark_dirty_all();
                        },
                        false,
                    ));
                }
            }
            items.push(MenuItem::separator());
            let sh = self_shared.clone();
            items.push(
                MenuItem::run(
                    "重命名…",
                    move |ctx| {
                        {
                            let mut c = sh.0.borrow_mut();
                            c.open_rename_dialog();
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                )
                .enabled(has_sel && !sel_is_drive),
            );
            let sh = self_shared.clone();
            items.push(
                MenuItem::run(
                    "删除（移到回收站）",
                    move |ctx| {
                        let res = {
                            let mut c = sh.0.borrow_mut();
                            c.delete_selected()
                        };
                        match res {
                            Ok(()) => ctx.mark_dirty_all(),
                            Err(e) => ctx.toast_err(e),
                        }
                    },
                    false,
                )
                .enabled(has_sel && !sel_is_drive),
            );
            items.push(MenuItem::separator());
        }
        let sh = self_shared.clone();
        items.push(MenuItem::run(
            "刷新",
            move |ctx| {
                {
                    let mut c = sh.0.borrow_mut();
                    c.switch_pane(pane);
                    c.refresh(pane);
                }
                ctx.mark_dirty_all();
            },
            false,
        ));
        if !in_pc {
            let sh = self_shared.clone();
            items.push(MenuItem::run(
                "在此新建文件夹…",
                move |ctx| {
                    {
                        let mut c = sh.0.borrow_mut();
                        c.switch_pane(pane);
                        c.open_mkdir_dialog();
                    }
                    ctx.mark_dirty_all();
                },
                false,
            ));
        }
        items
    }
}

impl Widget for FileList {
    fn measure(&self, _avail: Size, _style: &Style, _text: &mut dyn TextEngine) -> Size {
        Size::new(120, 80)
    }

    fn paint(
        &self,
        bounds: Rect,
        content: Rect,
        _focused: bool,
        _enabled: bool,
        canvas: &mut dyn Canvas,
        _style: &Style,
    ) {
        let b = content;
        if b.w <= 20 || b.h <= 20 {
            return;
        }
        // remember view height for keyboard auto-scrolling
        self.shared.0.borrow_mut().last_list_h[self.pane] = b.h;

        let cols = column_layout(b.w);
        let view_top = b.y + HEADER_H;
        let view_h = (b.h - HEADER_H).max(1);

        // snapshot visible state so we can release the borrow before icon loading
        let (entries_snap, first, scroll, selected, sort_col, sort_desc, tab_err, total_len, offset_secs, is_active, is_this_pc_tab) = {
            let core = self.shared.0.borrow();
            let m = &core.model;
            let active = m.active == self.pane;
            match m.panes[self.pane].active_tab() {
                Some(tab) => {
                    let total = tab.entries.len();
                    let first = ((tab.scroll / ROW_H as f32).floor().max(0.0) as usize)
                        .min(total);
                    let approx = ((view_h as f32 / ROW_H as f32).ceil() as usize) + 2;
                    let last = (first + approx).min(total);
                    let snap: Vec<Entry> = tab.entries[first..last].to_vec();
                    (
                        snap,
                        first,
                        tab.scroll,
                        tab.selected,
                        tab.sort_col,
                        tab.sort_desc,
                        tab.error.clone(),
                        total,
                        m.offset_secs,
                        active,
                        is_this_pc(&tab.target),
                    )
                }
                None => (
                    Vec::new(),
                    0,
                    0.0,
                    None,
                    0,
                    false,
                    None,
                    0,
                    m.offset_secs,
                    active,
                    false,
                ),
            }
        };

        // ---- header ----
        canvas.fill_rect(
            b.x as f32,
            b.y as f32,
            b.w as f32,
            HEADER_H as f32,
            &paint(0xF7FAFF),
        );
        canvas.fill_rect(
            b.x as f32,
            (view_top - 1) as f32,
            b.w as f32,
            1.0,
            &paint(C_LINE),
        );
        let headers = [
            Rect::new(b.x + cols.name_x, b.y, cols.name_w, HEADER_H),
            Rect::new(b.x + cols.date_x, b.y, cols.date_w, HEADER_H),
            Rect::new(b.x + cols.type_x, b.y, cols.type_w, HEADER_H),
            Rect::new(b.x + cols.size_x, b.y, cols.size_w, HEADER_H),
        ];
        let header_ts = TextStyle::new(11.5).with_weight(600);
        let header_color = Color::hex(0x677A94);
        let labels = ["名称", "修改日期", "类型", "大小"];
        for (i, label) in labels.iter().enumerate() {
            if i == 2 && !cols.show_type {
                continue;
            }
            let align = if i == 3 { Align::End } else { Align::Start };
            canvas.draw_text(label, headers[i], header_color, align, &header_ts);
            if sort_col == i {
                let w_label = canvas.text_advance(label, &header_ts);
                let ax = if i == 3 {
                    headers[i].x as f32 + headers[i].w as f32 - w_label - 12.0
                } else {
                    headers[i].x as f32 + w_label + 5.0
                };
                let ay = headers[i].y as f32 + HEADER_H as f32 / 2.0;
                let tri: [(f32, f32); 3] = if sort_desc {
                    [(ax, ay - 2.5), (ax + 6.0, ay - 2.5), (ax + 3.0, ay + 3.0)]
                } else {
                    [(ax, ay + 2.5), (ax + 6.0, ay + 2.5), (ax + 3.0, ay - 3.0)]
                };
                canvas.fill_polygon(&[&tri], &paint(C_ACCENT));
            }
        }

        // ---- rows (clipped to viewport) ----
        canvas.save();
        canvas.clip_rect(Rect::new(b.x, view_top, b.w, view_h));

        if total_len == 0 {
            let cx = b.x as f32 + b.w as f32 / 2.0;
            let cy = view_top as f32 + (view_h as f32 * 0.40).max(50.0);
            if let Some(err) = tab_err {
                canvas.fill_circle(cx, cy - 10.0, 24.0, &paint(0xFEF3E2));
                canvas.fill_circle(cx, cy - 10.0, 4.0, &paint(0xD97706));
                canvas.fill_round_rect(cx - 2.0, cy - 2.0, 4.0, 12.0, 2.0, &paint(0xD97706));
                let ts = TextStyle::new(14.0).with_weight(600);
                canvas.draw_text(
                    "无法访问此文件夹",
                    Rect::new(b.x, (cy + 22.0) as i32, b.w, 24),
                    Color::hex(C_TEXT),
                    Align::Center,
                    &ts,
                );
                let ts2 = TextStyle::new(11.5);
                let shown = elide(canvas, &err, &ts2, (b.w - 60).max(80) as f32);
                canvas.draw_text(
                    &shown,
                    Rect::new(b.x + 20, (cy + 46.0) as i32, b.w - 40, 20),
                    Color::hex(C_SUBTEXT),
                    Align::Center,
                    &ts2,
                );
            } else {
                // vector empty-folder illustration
                let fx = cx - 30.0;
                let fy = cy - 26.0;
                canvas.fill_round_rect(fx + 2.0, fy - 6.0, 24.0, 14.0, 4.0, &paint(0xB9D3F6));
                canvas.fill_round_rect(fx, fy, 60.0, 44.0, 8.0, &paint(0xE4F0FF));
                canvas.stroke_round_rect(fx, fy, 60.0, 44.0, 8.0, 1.5, &paint(0x9FC1EB));
                canvas.draw_line(fx + 10.0, fy + 16.0, fx + 50.0, fy + 16.0, 1.5, &paint(0xC3DAF6));
                canvas.draw_line(fx + 10.0, fy + 24.0, fx + 40.0, fy + 24.0, 1.5, &paint(0xC3DAF6));
                let ts = TextStyle::new(14.0).with_weight(600);
                canvas.draw_text(
                    if is_this_pc_tab { "没有可用的驱动器" } else { "此文件夹为空" },
                    Rect::new(b.x, (cy + 26.0) as i32, b.w, 24),
                    Color::hex(C_SUBTEXT),
                    Align::Center,
                    &ts,
                );
                let ts2 = TextStyle::new(11.5);
                canvas.draw_text(
                    "切换其它标签页，或双击空白处新建标签",
                    Rect::new(b.x, (cy + 50.0) as i32, b.w, 20),
                    Color::hex(C_MUTED),
                    Align::Center,
                    &ts2,
                );
            }
        } else {
            // Load file icons for the visible rows first (mutates icon cache).
            let px = (18.0 * canvas.dpi_scale()).round().max(16.0) as u32;
            let reqs: Vec<(String, std::path::PathBuf)> = entries_snap
                .iter()
                .map(|e| (Self::icon_key(e), e.path.clone()))
                .collect();
            let icons: Vec<Option<windui::render::image::Image>> = {
                let mut core = self.shared.0.borrow_mut();
                reqs.iter()
                    .map(|(key, path)| core.icon_for(key, path, px))
                    .collect()
            };

            let ts_name = TextStyle::new(12.5).with_weight(500);
            let ts_meta = TextStyle::new(11.5);
            let text_color = Color::hex(C_TEXT);
            let meta_color = Color::hex(C_SUBTEXT);
            let hover = self.hover_row.get();
            let active_pane = is_active;

            for (j, e) in entries_snap.iter().enumerate() {
                let idx = first + j;
                let y = view_top as f32 + idx as f32 * ROW_H as f32 - scroll;
                if y + (ROW_H as f32) < (view_top as f32) || y > (b.bottom() as f32) {
                    continue;
                }
                let y = y.round() as i32;
                let is_sel = selected == Some(idx);
                let is_hover = hover == idx as i32;
                if is_sel {
                    canvas.fill_round_rect(
                        (b.x + 5) as f32,
                        (y + 2) as f32,
                        (b.w - 11) as f32,
                        (ROW_H - 4) as f32,
                        8.0,
                        &paint(if active_pane { C_SELECT } else { C_SELECT_INACTIVE }),
                    );
                    if active_pane {
                        canvas.fill_round_rect(
                            (b.x + 6) as f32,
                            (y + 7) as f32,
                            3.0,
                            (ROW_H - 14) as f32,
                            1.5,
                            &paint(C_ACCENT),
                        );
                    }
                } else if is_hover {
                    canvas.fill_round_rect(
                        (b.x + 5) as f32,
                        (y + 2) as f32,
                        (b.w - 11) as f32,
                        (ROW_H - 4) as f32,
                        8.0,
                        &paint(C_HOVER),
                    );
                }

                // icon
                let ix = b.x + 14;
                let iy = y + (ROW_H - 18) / 2;
                if let Some(Some(img)) = icons.get(j) {
                    canvas.draw_image(
                        img,
                        Rect::new(ix, iy, 18, 18),
                        Fit::Contain,
                        0.0,
                        1.0,
                    );
                } else {
                    draw_fallback_icon(canvas, ix, iy, 18, e);
                }

                // name
                let name = elide(canvas, &e.name, &ts_name, cols.name_w as f32);
                canvas.draw_text(
                    &name,
                    Rect::new(b.x + cols.name_x, y, cols.name_w, ROW_H),
                    text_color,
                    Align::Start,
                    &ts_name,
                );
                // date
                let date = fmt_mtime(e.modified, offset_secs);
                canvas.draw_text(
                    &date,
                    Rect::new(b.x + cols.date_x, y, cols.date_w, ROW_H),
                    meta_color,
                    Align::Start,
                    &ts_meta,
                );
                // type
                if cols.show_type {
                    let ty = elide(canvas, &e.type_label(), &ts_meta, cols.type_w as f32);
                    canvas.draw_text(
                        &ty,
                        Rect::new(b.x + cols.type_x, y, cols.type_w, ROW_H),
                        meta_color,
                        Align::Start,
                        &ts_meta,
                    );
                }
                // size
                let size = if e.is_dir || e.is_drive {
                    "—".to_string()
                } else {
                    fmt_size(e.size)
                };
                canvas.draw_text(
                    &size,
                    Rect::new(b.x + cols.size_x, y, cols.size_w, ROW_H),
                    meta_color,
                    Align::End,
                    &ts_meta,
                );
            }
        }
        canvas.restore();

        // ---- custom slim scrollbar ----
        let total_h = total_len as f32 * ROW_H as f32;
        let max_scroll = (total_h - view_h as f32).max(0.0);
        let track = Rect::new(b.x + b.w - 8, view_top + 2, 5, (view_h - 4).max(4));
        let mut thumb_rect = None;
        if max_scroll > 0.5 {
            let raw_h = (view_h as f32 / total_h) * track.h as f32;
            let th = (raw_h.round() as i32).clamp(24, track.h);
            let span = (track.h - th).max(1) as f32;
            let ty = track.y + ((scroll / max_scroll).clamp(0.0, 1.0) * span).round() as i32;
            let tr = Rect::new(track.x, ty, track.w, th);
            let dragging = self.drag_active.get();
            canvas.fill_round_rect(
                tr.x as f32,
                tr.y as f32,
                tr.w as f32,
                tr.h as f32,
                2.5,
                &paint(if dragging { 0x93B8EE } else { 0xC5D8F0 }),
            );
            self.thumb_h.set(th);
            thumb_rect = Some(tr);
        }

        *self.hits.borrow_mut() = FileHits {
            bounds: b,
            cols,
            headers,
            track,
            thumb: thumb_rect,
            max_scroll,
        };
    }

    fn on_event(&mut self, ctx: &mut EventCtx, ev: &Event) -> bool {
        let Event::Pointer(p) = ev else {
            return false;
        };
        match p.kind {
            PointerKind::Move => {
                if self.drag_active.get() {
                    if self.apply_scroll_drag(p.pos) {
                        ctx.mark_dirty();
                    }
                    return true;
                }
                let row = self.row_at(p.pos).map(|i| i as i32).unwrap_or(-1);
                let hcol = self.header_col_at(p.pos);
                if self.hover_row.get() != row || self.hover_header.get() != hcol {
                    self.hover_row.set(row);
                    self.hover_header.set(hcol);
                    ctx.mark_dirty();
                }
                true
            }
            PointerKind::Leave => {
                if self.hover_row.get() >= 0 || self.hover_header.get() >= 0 {
                    self.hover_row.set(-1);
                    self.hover_header.set(-1);
                    ctx.mark_dirty();
                }
                false
            }
            PointerKind::Wheel(delta) => {
                let moved = {
                    let mut core = self.shared.0.borrow_mut();
                    let view = (core.last_list_h[self.pane] - HEADER_H).max(ROW_H);
                    if let Some(tab) = core.model.panes[self.pane].active_tab_mut() {
                        let total = tab.entries.len() as f32 * ROW_H as f32;
                        let max = (total - view as f32).max(0.0);
                        let before = tab.scroll;
                        let dy = -(delta as f32 / 120.0) * 3.0 * ROW_H as f32;
                        tab.scroll = (tab.scroll + dy).clamp(0.0, max);
                        tab.scroll != before
                    } else {
                        false
                    }
                };
                if moved {
                    ctx.mark_dirty();
                }
                true
            }
            PointerKind::Down if p.button == MouseButton::Left => {
                self.hover_header.set(self.header_col_at(p.pos));
                let hcol = self.header_col_at(p.pos);
                if let Some((r, _)) = self
                    .hits
                    .borrow()
                    .headers
                    .iter()
                    .enumerate()
                    .find(|(i, r)| *i as i32 == hcol && r.contains(p.pos))
                {
                    let _ = r;
                    if hcol >= 0 && !(hcol == 2 && !self.hits.borrow().cols.show_type) {
                        {
                            let mut core = self.shared.0.borrow_mut();
                            core.switch_pane(self.pane);
                            core.toggle_sort(self.pane, hcol as usize);
                        }
                        ctx.mark_dirty_all();
                    }
                    return true;
                }
                // scrollbar thumb drag
                let thumb_hit = self
                    .hits
                    .borrow()
                    .thumb
                    .map(|t| t.contains(p.pos))
                    .unwrap_or(false);
                if thumb_hit {
                    let thumb = self.hits.borrow().thumb.unwrap();
                    self.drag_active.set(true);
                    self.drag_grab.set(p.pos.y - thumb.y);
                    ctx.capture();
                    return true;
                }
                // row click / double click
                if let Some(idx) = self.row_at(p.pos) {
                    if p.click_count >= 2 {
                        let pending = {
                            let mut core = self.shared.0.borrow_mut();
                            core.select_row(self.pane, idx);
                            let pending = core.open_entry_at(self.pane, idx);
                            core.publish();
                            pending
                        };
                        if let Some(path) = pending {
                            schedule_open_with_shell(ctx, self.shared.clone(), path);
                        }
                        ctx.mark_dirty_all();
                    } else {
                        {
                            let mut core = self.shared.0.borrow_mut();
                            core.select_row(self.pane, idx);
                        }
                        ctx.mark_dirty_all();
                    }
                } else if p.pos.y >= self.hits.borrow().bounds.y + HEADER_H {
                    {
                        let mut core = self.shared.0.borrow_mut();
                        core.clear_selection(self.pane);
                    }
                    ctx.mark_dirty_all();
                }
                true
            }
            PointerKind::Up if p.button == MouseButton::Left => {
                if self.drag_active.get() {
                    self.drag_active.set(false);
                    ctx.release_capture();
                    ctx.mark_dirty();
                }
                true
            }
            PointerKind::Down if p.button == MouseButton::Right => {
                let row = self.row_at(p.pos);
                if let Some(idx) = row {
                    {
                        let mut core = self.shared.0.borrow_mut();
                        core.select_row(self.pane, idx);
                    }
                    ctx.mark_dirty_all();
                }
                {
                    let mut core = self.shared.0.borrow_mut();
                    core.model.active = self.pane;
                    core.publish();
                }
                let items = Self::build_menu(&self.shared, self.pane, row);
                let mut req = windui::event::MenuRequest::new(p.pos, items);
                req.click_through = false;
                ctx.show_menu_request(req);
                true
            }
            _ => false,
        }
    }

    fn wants_right_click(&self) -> bool {
        true
    }

    fn cursor(&self) -> CursorShape {
        if self.drag_active.get() {
            CursorShape::SizeNS
        } else if self.hover_header.get() >= 0 {
            CursorShape::Hand
        } else {
            CursorShape::Arrow
        }
    }
}

fn draw_fallback_icon(canvas: &mut dyn Canvas, x: i32, y: i32, s: i32, e: &Entry) {
    let fx = x as f32;
    let fy = y as f32;
    let fs = s as f32;
    if e.is_drive {
        canvas.fill_round_rect(fx + 1.0, fy + 5.0, fs - 2.0, fs - 10.0, 3.0, &paint(0xB9C8DB));
        canvas.fill_circle(fx + fs - 5.0, fy + fs / 2.0, 1.5, &paint(0x34D399));
        canvas.draw_line(fx + 3.0, fy + 8.0, fx + fs - 7.0, fy + 8.0, 1.2, &paint(0xE9F1FB));
    } else if e.is_dir {
        canvas.fill_round_rect(fx + 1.0, fy + 3.0, 8.0, 5.0, 1.5, &paint(0xF3B94B));
        canvas.fill_round_rect(fx + 1.0, fy + 5.0, fs - 2.0, fs - 8.0, 2.5, &paint(0xFFD36B));
        canvas.fill_round_rect(fx + 3.0, fy + 7.0, fs - 6.0, 2.0, 1.0, &paint(0xFFE3A3));
    } else {
        canvas.fill_round_rect(fx + 3.0, fy + 1.5, fs - 6.0, fs - 3.0, 2.0, &paint(0xFFFFFF));
        canvas.stroke_round_rect(fx + 3.0, fy + 1.5, fs - 6.0, fs - 3.0, 2.0, 1.2, &paint(0xA9C4E8));
        canvas.draw_line(fx + 6.0, fy + 7.0, fx + fs - 6.0, fy + 7.0, 1.2, &paint(0xB9D2F2));
        canvas.draw_line(fx + 6.0, fy + 10.0, fx + fs - 6.0, fy + 10.0, 1.2, &paint(0xB9D2F2));
        canvas.draw_line(fx + 6.0, fy + 13.0, fx + fs - 8.0, fy + 13.0, 1.2, &paint(0xB9D2F2));
    }
}

fn elide(canvas: &mut dyn Canvas, text: &str, ts: &TextStyle, max_w: f32) -> String {
    if max_w <= 4.0 {
        return String::new();
    }
    if canvas.text_advance(text, ts) <= max_w {
        return text.to_string();
    }
    let ell = "…";
    let ell_w = canvas.text_advance(ell, ts);
    let mut out = String::new();
    let mut w = 0.0f32;
    for ch in text.chars() {
        let mut tmp = [0u8; 4];
        let s = ch.encode_utf8(&mut tmp);
        let cw = canvas.text_advance(s, ts);
        if w + cw + ell_w > max_w {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// Status bar
// ---------------------------------------------------------------------------

pub struct StatusBar {
    shared: Shared,
}

impl StatusBar {
    pub fn new(shared: Shared) -> Self {
        StatusBar { shared }
    }
}

impl Widget for StatusBar {
    fn measure(&self, avail: Size, _style: &Style, _text: &mut dyn TextEngine) -> Size {
        Size::new(avail.w.max(200), 32)
    }

    fn paint(
        &self,
        bounds: Rect,
        content: Rect,
        _focused: bool,
        _enabled: bool,
        canvas: &mut dyn Canvas,
        _style: &Style,
    ) {
        canvas.fill_round_rect(
            bounds.x as f32,
            bounds.y as f32,
            bounds.w as f32,
            bounds.h as f32,
            11.0,
            &paint(C_WHITE),
        );
        canvas.stroke_round_rect(
            bounds.x as f32 + 0.5,
            bounds.y as f32 + 0.5,
            bounds.w as f32 - 1.0,
            bounds.h as f32 - 1.0,
            11.0,
            1.0,
            &paint(C_CARD_BORDER),
        );

        let (active, left_text, msg, sel_name) = {
            let core = self.shared.0.borrow();
            let m = &core.model;
            let p = m.active;
            let pane = &m.panes[p];
            let tab = pane.active_tab();
            let total: usize = if p == 0 {
                m.panes[0].tabs.len()
            } else {
                m.panes[1].tabs.len()
            };
            let count = tab.map(|t| t.entries.len()).unwrap_or(0);
            let sel = tab.and_then(|t| t.selected).and_then(|i| tab.and_then(|t| t.entries.get(i)));
            let left = format!(
                "{}栏  ·  {} 个标签  ·  {} 项",
                if p == 0 { "左" } else { "右" },
                total,
                count
            );
            (
                p,
                left,
                m.message.clone(),
                sel.map(|e| e.name.clone()),
            )
        };

        let ts = TextStyle::new(11.5).with_weight(500);
        let ts_b = TextStyle::new(11.5).with_weight(600);
        let dot_color = if active == 0 { C_ACCENT } else { 0x10B981 };
        let cy = bounds.y as f32 + bounds.h as f32 / 2.0;
        canvas.fill_circle(bounds.x as f32 + 15.0, cy, 4.0, &paint(dot_color));

        let right_text = format!(
            "内存 {:.1} MB  ·  windui {}",
            sys::private_mb(),
            windui::VERSION
        );
        let right_w = canvas.text_advance(&right_text, &ts) as i32;
        let right_x = bounds.right() - 14 - right_w;
        canvas.draw_text(
            &right_text,
            Rect::new(right_x, bounds.y, right_w + 4, bounds.h),
            Color::hex(C_MUTED),
            Align::Start,
            &ts,
        );

        let mut text_x = bounds.x + 26;
        let max_x = right_x - 16;
        canvas.draw_text(
            &left_text,
            Rect::new(text_x, bounds.y, (max_x - text_x).max(10), bounds.h),
            Color::hex(C_SUBTEXT),
            Align::Start,
            &ts_b,
        );
        text_x += canvas.text_advance(&left_text, &ts_b) as i32 + 6;

        if text_x < max_x - 20 {
            let extra = if !msg.is_empty() {
                format!("·  {}", msg)
            } else if let Some(name) = sel_name {
                format!("·  已选：{}", name)
            } else {
                String::new()
            };
            if !extra.is_empty() {
                let shown = elide(canvas, &extra, &ts, (max_x - text_x) as f32);
                let color = if !msg.is_empty() && msg.contains("失败") || msg.contains("不能") || msg.contains("不存在") {
                    Color::hex(0xB91C1C)
                } else {
                    Color::hex(C_ACCENT)
                };
                canvas.draw_text(
                    &shown,
                    Rect::new(text_x, bounds.y, max_x - text_x, bounds.h),
                    color,
                    Align::Start,
                    &ts,
                );
            }
        }
    }
}