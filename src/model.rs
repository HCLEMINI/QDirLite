use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windui::prelude::*;

use crate::listing::{
    is_this_pc, read_entries, sort_entries, Entry, HEADER_H, ROW_H, THIS_PC,
};
use crate::qdr::{self, QdrParsed, SavedState};
use crate::sys;
use crate::util::{
    copy_recursive, desktop_dir, fmt_time, home_dir, local_offset_secs, move_path,
};

#[derive(Clone)]
pub struct Shared(pub std::rc::Rc<std::cell::RefCell<Core>>);

#[derive(Clone)]
pub struct Tab {
    pub target: PathBuf,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
    pub selected: Option<usize>,
    pub scroll: f32,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub sort_col: usize,
    pub sort_desc: bool,
}

impl Tab {
    pub fn load(target: PathBuf, show_hidden: bool) -> Tab {
        let mut tab = Tab {
            target,
            entries: Vec::new(),
            error: None,
            selected: None,
            scroll: 0.0,
            back: Vec::new(),
            forward: Vec::new(),
            sort_col: 0,
            sort_desc: false,
        };
        tab.reload(show_hidden, false);
        tab
    }

    pub fn reload(&mut self, show_hidden: bool, keep_selection: bool) {
        let prev = if keep_selection {
            self.selected
                .and_then(|i| self.entries.get(i))
                .map(|e| e.path.clone())
        } else {
            None
        };
        match read_entries(&self.target, show_hidden) {
            Ok(mut list) => {
                sort_entries(&mut list, self.sort_col, self.sort_desc);
                self.entries = list;
                self.error = None;
                self.selected = prev.and_then(|p| self.entries.iter().position(|e| e.path == p));
            }
            Err(e) => {
                self.entries.clear();
                self.error = Some(e);
                self.selected = None;
            }
        }
        self.clamp_scroll();
    }

    pub fn clamp_scroll(&mut self) {
        let max = (self.entries.len() as f32 * ROW_H as f32 - 1.0).max(0.0);
        if self.scroll > max {
            self.scroll = max;
        }
        if self.scroll < 0.0 {
            self.scroll = 0.0;
        }
    }

    pub fn display_path(&self) -> String {
        if is_this_pc(&self.target) {
            "此电脑".to_string()
        } else {
            self.target.to_string_lossy().into_owned()
        }
    }

    pub fn title(&self) -> String {
        if is_this_pc(&self.target) {
            "此电脑".to_string()
        } else {
            self.target
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.display_path())
        }
    }
}

pub struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Pane {
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let a = self.active;
        self.tabs.get_mut(a)
    }
}

pub struct Model {
    pub panes: [Pane; 2],
    pub active: usize,
    pub show_hidden: bool,
    pub message: String,
    pub clipboard: Vec<PathBuf>,
    pub clipboard_cut: bool,
    pub offset_secs: i64,
    pub split_init: f32,
}

fn default_side(p: usize, show_hidden: bool) -> Vec<Tab> {
    if p == 0 {
        vec![
            Tab::load(desktop_dir(), show_hidden),
            Tab::load(home_dir(), show_hidden),
        ]
    } else {
        let mut v = vec![Tab::load(PathBuf::from(r"C:\"), show_hidden)];
        let dl = home_dir().join("Downloads");
        if dl.is_dir() {
            v.push(Tab::load(dl, show_hidden));
        }
        v
    }
}

fn tabs_from_saved(saved: SavedState) -> Model {
    let mut panes = Vec::new();
    for p in 0..2 {
        let mut tabs: Vec<Tab> = saved.tabs[p]
            .iter()
            .filter(|t| is_this_pc(t) || t.is_dir())
            .map(|t| Tab::load(t.clone(), saved.show_hidden))
            .collect();
        if tabs.is_empty() {
            tabs = default_side(p, saved.show_hidden);
        }
        let active = saved.active[p].min(tabs.len() - 1);
        panes.push(Pane { tabs, active });
    }
    let mut it = panes.into_iter();
    Model {
        panes: [it.next().unwrap(), it.next().unwrap()],
        active: 0,
        show_hidden: saved.show_hidden,
        message: String::new(),
        clipboard: Vec::new(),
        clipboard_cut: false,
        offset_secs: local_offset_secs(),
        split_init: saved.split,
    }
}

impl Model {
    pub fn load_initial() -> Model {
        // 1) 自己的状态文件
        if let Some(saved) = qdr::load_state_file(&qdr::state_path()) {
            let m = tabs_from_saved(saved);
            if !m.saved_tab_paths()[0].is_empty() && !m.saved_tab_paths()[1].is_empty() {
                return m;
            }
        }
        // 2) 第一次启动：优先读取默认位置的 Q-Dir 配置（可用 QDIRLITE_DEFAULT_QDR 覆盖）
        let qdr_path = qdr::default_qdr_path();
        if let Some(parsed) = qdr::parse_qdr(&qdr_path) {
            let mut panes = Vec::new();
            for p in 0..2 {
                let mut tabs: Vec<Tab> = parsed.panes[p]
                    .iter()
                    .map(|t| Tab::load(t.clone(), false))
                    .collect();
                if tabs.is_empty() {
                    tabs = default_side(p, false);
                }
                let active = parsed.active[p].min(tabs.len() - 1);
                panes.push(Pane { tabs, active });
            }
            let mut it = panes.into_iter();
            return Model {
                panes: [it.next().unwrap(), it.next().unwrap()],
                active: 0,
                show_hidden: false,
                message: String::new(),
                clipboard: Vec::new(),
                clipboard_cut: false,
                offset_secs: local_offset_secs(),
                split_init: 0.5,
            };
        }
        // 3) 从原生 QDirLite 的状态迁移
        if let Some(saved) = qdr::load_state_file(&qdr::legacy_state_path()) {
            return tabs_from_saved(saved);
        }
        // 4) 纯默认
        let mut it = vec![
            Pane {
                tabs: default_side(0, false),
                active: 0,
            },
            Pane {
                tabs: default_side(1, false),
                active: 0,
            },
        ]
        .into_iter();
        Model {
            panes: [it.next().unwrap(), it.next().unwrap()],
            active: 0,
            show_hidden: false,
            message: String::new(),
            clipboard: Vec::new(),
            clipboard_cut: false,
            offset_secs: local_offset_secs(),
            split_init: 0.5,
        }
    }

    pub fn addr_text(&self, p: usize) -> String {
        self.panes[p]
            .active_tab()
            .map(|t| t.display_path())
            .unwrap_or_else(|| "此电脑".to_string())
    }

    pub fn active_pane(&self) -> &Pane {
        &self.panes[self.active]
    }
    pub fn active_pane_mut(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }
    pub fn pane(&self, p: usize) -> &Pane {
        &self.panes[p]
    }
    pub fn pane_mut(&mut self, p: usize) -> &mut Pane {
        &mut self.panes[p]
    }
    pub fn active_tab(&self, p: usize) -> Option<&Tab> {
        self.panes[p].active_tab()
    }
    pub fn active_tab_mut(&mut self, p: usize) -> Option<&mut Tab> {
        self.panes[p].active_tab_mut()
    }

    pub fn saved_tab_paths(&self) -> [Vec<PathBuf>; 2] {
        let mut out: [Vec<PathBuf>; 2] = [Vec::new(), Vec::new()];
        for p in 0..2 {
            for t in &self.panes[p].tabs {
                out[p].push(t.target.clone());
            }
        }
        out
    }

    pub fn save_state(&self, split: f32) {
        let tabs = self.saved_tab_paths();
        let active = [self.panes[0].active, self.panes[1].active];
        qdr::save_state(&tabs, active, self.show_hidden, split);
    }

    pub fn selected_entry(&self, p: usize) -> Option<&Entry> {
        let tab = self.panes[p].active_tab()?;
        let i = tab.selected?;
        tab.entries.get(i)
    }
}

pub struct Core {
    pub model: Model,
    pub active: Signal<usize>,
    pub addr: [Signal<String>; 2],
    pub title: Signal<String>,
    pub split: Signal<f32>,
    pub rename_open: Signal<bool>,
    pub rename_value: Signal<String>,
    pub rename_focus: Signal<u64>,
    pub mkdir_open: Signal<bool>,
    pub mkdir_value: Signal<String>,
    pub mkdir_focus: Signal<u64>,
    pub about_open: Signal<bool>,
    pub shortcuts_open: Signal<bool>,
    pub last_list_h: [i32; 2],
    pub icons: HashMap<String, Image>,
    pub icon_px: u32,
}

pub fn parent_target(path: &Path) -> Option<PathBuf> {
    if is_this_pc(path) {
        return None;
    }
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    let is_root = bytes.len() == 3 && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/');
    if is_root {
        return Some(PathBuf::from(THIS_PC));
    }
    match path.parent() {
        Some(par) if !par.as_os_str().is_empty() => Some(par.to_path_buf()),
        _ => Some(PathBuf::from(THIS_PC)),
    }
}

impl Core {
    pub fn new(model: Model) -> Shared {
        let addr0 = model.addr_text(0);
        let addr1 = model.addr_text(1);
        let active = model.active;
        let title = format!("QDirLite — {}", model.addr_text(active));
        let split_init = model.split_init.clamp(0.25, 0.75);
        let split = signal(split_init);
        Shared(std::rc::Rc::new(std::cell::RefCell::new(Core {
            model,
            active: signal(active),
            addr: [signal(addr0), signal(addr1)],
            title: signal(title),
            split,
            rename_open: signal(false),
            rename_value: signal(String::new()),
            rename_focus: signal(0u64),
            mkdir_open: signal(false),
            mkdir_value: signal(String::new()),
            mkdir_focus: signal(0u64),
            about_open: signal(false),
            shortcuts_open: signal(false),
            last_list_h: [420, 420],
            icons: HashMap::new(),
            icon_px: 0,
        })))
    }

    pub fn publish(&self) {
        let active = self.model.active;
        if self.active.get() != active {
            self.active.set(active);
        }
        for p in 0..2 {
            let t = self.model.addr_text(p);
            if self.addr[p].get() != t {
                self.addr[p].set(t);
            }
        }
        let title = format!("QDirLite — {}", self.model.addr_text(active));
        if self.title.get() != title {
            self.title.set(title);
        }
    }

    pub fn persist(&self) {
        self.model.save_state(self.split.get());
    }

    pub fn set_msg(&mut self, msg: impl Into<String>) {
        self.model.message = msg.into();
    }

    pub fn any_dialog_open(&self) -> bool {
        self.rename_open.get()
            || self.mkdir_open.get()
            || self.about_open.get()
            || self.shortcuts_open.get()
    }

    pub fn close_dialogs(&self) {
        if self.rename_open.get() {
            self.rename_open.set(false);
        }
        if self.mkdir_open.get() {
            self.mkdir_open.set(false);
        }
        if self.about_open.get() {
            self.about_open.set(false);
        }
        if self.shortcuts_open.get() {
            self.shortcuts_open.set(false);
        }
    }

    pub fn icon_for(&mut self, key: &str, path: &Path, px: u32) -> Option<Image> {
        if self.icon_px != px {
            self.icons.clear();
            self.icon_px = px;
        }
        if let Some(img) = self.icons.get(key) {
            return Some(img.clone());
        }
        if self.icons.len() >= 220 {
            self.icons.clear();
        }
        let img = windui::platform::file_icon(path, px);
        if let Some(i) = &img {
            self.icons.insert(key.to_string(), i.clone());
        }
        img
    }

    // ------------------------------------------------------------------ 导航

    pub fn navigate(&mut self, p: usize, target: PathBuf, record: bool) {
        if !is_this_pc(&target) && !target.is_dir() {
            self.set_msg(format!("无法访问：{}", target.display()));
            self.publish();
            return;
        }
        let hidden = self.model.show_hidden;
        let pane = &mut self.model.panes[p];
        if pane.tabs.is_empty() {
            pane.tabs.push(Tab::load(target, hidden));
            pane.active = 0;
        } else {
            let idx = pane.active.min(pane.tabs.len() - 1);
            let tab = &mut pane.tabs[idx];
            if record && tab.target != target {
                tab.back.push(tab.target.clone());
                tab.forward.clear();
            }
            tab.target = target;
            tab.selected = None;
            tab.scroll = 0.0;
            tab.reload(hidden, false);
        }
        self.model.active = p;
        self.set_msg(String::new());
        self.publish();
        self.persist();
    }

    pub fn navigate_text(&mut self, p: usize, text: &str) {
        let t = text.trim().trim_matches('"').trim();
        if t.is_empty() {
            self.publish();
            return;
        }
        let low = t.to_ascii_lowercase();
        let target = if low == "此电脑" || low == "this pc" || low == "shell:mycomputerfolder" {
            PathBuf::from(THIS_PC)
        } else {
            PathBuf::from(t)
        };
        if !is_this_pc(&target) && !target.is_dir() {
            self.set_msg(format!("路径不存在：{}", t));
            self.publish();
            return;
        }
        self.navigate(p, target, true);
    }

    pub fn go_back(&mut self, p: usize) {
        let hidden = self.model.show_hidden;
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            if let Some(prev) = tab.back.pop() {
                let cur = tab.target.clone();
                tab.forward.push(cur);
                tab.target = prev;
                tab.selected = None;
                tab.scroll = 0.0;
                tab.reload(hidden, false);
                self.model.active = p;
                self.publish();
                self.persist();
            }
        }
    }

    pub fn go_forward(&mut self, p: usize) {
        let hidden = self.model.show_hidden;
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            if let Some(next) = tab.forward.pop() {
                let cur = tab.target.clone();
                tab.back.push(cur);
                tab.target = next;
                tab.selected = None;
                tab.scroll = 0.0;
                tab.reload(hidden, false);
                self.model.active = p;
                self.publish();
                self.persist();
            }
        }
    }

    pub fn go_up(&mut self, p: usize) {
        let Some(tab) = self.model.panes[p].active_tab() else {
            return;
        };
        let Some(par) = parent_target(&tab.target) else {
            return;
        };
        self.navigate(p, par, true);
    }

    pub fn refresh(&mut self, p: usize) {
        let hidden = self.model.show_hidden;
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            tab.reload(hidden, true);
        }
        self.set_msg("已刷新");
        self.publish();
    }

    pub fn refresh_all(&mut self) {
        let hidden = self.model.show_hidden;
        for pane in &mut self.model.panes {
            for tab in &mut pane.tabs {
                tab.reload(hidden, true);
            }
        }
    }

    /// 窗口重新获得焦点时调用：只刷新当前可见的两个标签页，
    /// 保留各自选中项与滚动位置，不覆盖状态栏消息。
    pub fn refresh_visible(&mut self) {
        let hidden = self.model.show_hidden;
        for pane in &mut self.model.panes {
            if let Some(tab) = pane.active_tab_mut() {
                tab.reload(hidden, true);
            }
        }
        self.publish();
    }

    pub fn toggle_hidden(&mut self) {
        self.model.show_hidden = !self.model.show_hidden;
        self.refresh_all();
        let on = self.model.show_hidden;
        self.set_msg(if on {
            "已显示隐藏文件"
        } else {
            "已隐藏隐藏文件"
        });
        self.publish();
        self.persist();
    }

    pub fn switch_pane(&mut self, p: usize) {
        self.model.active = p.min(1);
        self.publish();
        self.persist();
    }

    pub fn activate_tab(&mut self, p: usize, idx: usize) {
        let hidden = self.model.show_hidden;
        let pane = &mut self.model.panes[p];
        if idx < pane.tabs.len() {
            pane.active = idx;
            if let Some(tab) = pane.active_tab_mut() {
                tab.reload(hidden, true);
            }
            self.model.active = p;
            self.publish();
            self.persist();
        }
    }

    /// 拖动标签页后移动到新位置；活动标签跟随被拖动的标签或相应调整索引。
    pub fn move_tab(&mut self, p: usize, from: usize, to: usize) {
        let pane = &mut self.model.panes[p];
        let len = pane.tabs.len();
        if from >= len || to >= len || from == to {
            return;
        }
        let tab = pane.tabs.remove(from);
        pane.tabs.insert(to, tab);
        if pane.active == from {
            pane.active = to;
        } else if from < pane.active && to >= pane.active {
            pane.active -= 1;
        } else if from > pane.active && to <= pane.active {
            pane.active += 1;
        }
        self.model.active = p;
        self.set_msg(format!("已移动标签页到第 {} 位", to + 1));
        self.publish();
        self.persist();
    }

    pub fn new_tab(&mut self, p: usize) {
        let target = self
            .model
            .panes[p]
            .active_tab()
            .map(|t| t.target.clone())
            .unwrap_or_else(desktop_dir);
        let hidden = self.model.show_hidden;
        let pane = &mut self.model.panes[p];
        pane.tabs.push(Tab::load(target, hidden));
        pane.active = pane.tabs.len() - 1;
        self.model.active = p;
        let n = pane.tabs.len();
        self.set_msg(format!("已新建标签页（共 {} 个）", n));
        self.publish();
        self.persist();
    }

    pub fn close_tab(&mut self, p: usize, idx: usize) {
        let pane = &mut self.model.panes[p];
        if pane.tabs.len() <= 1 {
            self.set_msg("至少保留一个标签页");
            return;
        }
        if idx >= pane.tabs.len() {
            return;
        }
        pane.tabs.remove(idx);
        if pane.active > idx {
            pane.active -= 1;
        }
        if pane.active >= pane.tabs.len() {
            pane.active = pane.tabs.len() - 1;
        }
        let name = pane.tabs.get(pane.active).map(|t| t.title()).unwrap_or_default();
        self.set_msg(format!("已关闭标签页 · 当前：{}", name));
        self.publish();
        self.persist();
    }

    pub fn close_active_tab(&mut self, p: usize) {
        let idx = self.model.panes[p].active;
        self.close_tab(p, idx);
    }

    // ------------------------------------------------------------------ 打开/选择

    /// 目录/驱动器直接在当前标签内导航；普通文件返回路径，
    /// 由调用方在释放 RefCell 借用后交给 Shell 打开，避免 Shell 启动期间
    /// 消息泵重入导致 UI 卡死或 RefCell 借用冲突。
    pub fn open_entry_at(&mut self, p: usize, idx: usize) -> Option<PathBuf> {
        let e = self
            .model
            .panes[p]
            .active_tab()
            .and_then(|t| t.entries.get(idx))
            .cloned()?;
        if e.is_dir || e.is_drive {
            self.navigate(p, e.path.clone(), true);
            None
        } else {
            Some(e.path)
        }
    }

    pub fn open_entry_new_tab(&mut self, p: usize, idx: usize) {
        let Some(e) = self
            .model
            .panes[p]
            .active_tab()
            .and_then(|t| t.entries.get(idx))
            .cloned()
        else {
            return;
        };
        if !(e.is_dir || e.is_drive) {
            self.set_msg("只有文件夹或驱动器可以在新标签页打开");
            return;
        }
        let hidden = self.model.show_hidden;
        let pane = &mut self.model.panes[p];
        pane.tabs.push(Tab::load(e.path.clone(), hidden));
        pane.active = pane.tabs.len() - 1;
        self.model.active = p;
        self.set_msg(format!("已在新标签页打开：{}", e.name));
        self.publish();
        self.persist();
    }

    pub fn open_selected(&mut self, p: usize) -> Option<PathBuf> {
        let idx = self.model.panes[p].active_tab().and_then(|t| t.selected)?;
        self.open_entry_at(p, idx)
    }

    pub fn select_row(&mut self, p: usize, idx: usize) {
        let pane = &mut self.model.panes[p];
        if let Some(tab) = pane.active_tab_mut() {
            if idx < tab.entries.len() {
                tab.selected = Some(idx);
            }
        }
        self.model.active = p;
        self.publish();
    }

    pub fn clear_selection(&mut self, p: usize) {
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            tab.selected = None;
        }
        self.model.active = p;
        self.publish();
    }

    fn ensure_visible(&mut self, p: usize) {
        let view = (self.last_list_h[p] - HEADER_H).max(ROW_H);
        let tab = match self.model.panes[p].active_tab_mut() {
            Some(t) => t,
            None => return,
        };
        let Some(sel) = tab.selected else { return };
        let top = sel as f32 * ROW_H as f32;
        let bottom = top + ROW_H as f32;
        let mut scroll = tab.scroll;
        if top < scroll {
            scroll = top;
        } else if bottom > scroll + view as f32 {
            scroll = bottom - view as f32;
        }
        let max = (tab.entries.len() as f32 * ROW_H as f32 - view as f32).max(0.0);
        tab.scroll = scroll.clamp(0.0, max);
    }

    pub fn select_step(&mut self, p: usize, delta: i32) {
        let Some(tab) = self.model.panes[p].active_tab() else {
            return;
        };
        let len = tab.entries.len();
        if len == 0 {
            return;
        }
        let cur = tab.selected.unwrap_or(if delta < 0 { 0 } else { usize::MAX });
        let next = if cur == usize::MAX {
            0
        } else {
            (cur as i32 + delta).clamp(0, len as i32 - 1) as usize
        };
        self.model.panes[p].active_tab_mut().unwrap().selected = Some(next);
        self.ensure_visible(p);
        self.model.active = p;
        self.publish();
    }

    pub fn select_edge(&mut self, p: usize, end: bool) {
        let Some(tab) = self.model.panes[p].active_tab() else {
            return;
        };
        if tab.entries.is_empty() {
            return;
        }
        let idx = if end { tab.entries.len() - 1 } else { 0 };
        self.model.panes[p].active_tab_mut().unwrap().selected = Some(idx);
        self.ensure_visible(p);
        self.model.active = p;
        self.publish();
    }

    pub fn select_page(&mut self, p: usize, dir: i32) {
        let view = (self.last_list_h[p] - HEADER_H).max(ROW_H);
        let step = ((view / ROW_H).max(1)) as i32 * if dir >= 0 { 1 } else { -1 };
        self.select_step(p, step);
    }

    pub fn toggle_sort(&mut self, p: usize, col: usize) {
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            if tab.sort_col == col {
                tab.sort_desc = !tab.sort_desc;
            } else {
                tab.sort_col = col;
                tab.sort_desc = false;
            }
            let sc = tab.sort_col;
            let sd = tab.sort_desc;
            sort_entries(&mut tab.entries, sc, sd);
            // keep the same entry selected after sorting
            if let Some(sel) = tab.selected {
                // selection index now points at a different item; clear to avoid surprises
                tab.selected = Some(sel.min(tab.entries.len().saturating_sub(1)));
            }
        }
        self.persist();
    }

    // ------------------------------------------------------------------ 文件操作

    pub fn copy_selected(&mut self, cut: bool) {
        let p = self.model.active;
        let Some(e) = self.model.selected_entry(p).cloned() else {
            self.set_msg("请先选择一个文件或文件夹");
            return;
        };
        if e.is_drive {
            self.set_msg("不能复制驱动器");
            return;
        }
        self.model.clipboard = vec![e.path.clone()];
        self.model.clipboard_cut = cut;
        self.set_msg(format!(
            "{}：{}",
            if cut { "已剪切" } else { "已复制" },
            e.name
        ));
    }

    pub fn paste(&mut self) {
        let p = self.model.active;
        let Some(tab) = self.model.panes[p].active_tab() else {
            return;
        };
        if is_this_pc(&tab.target) {
            self.set_msg("不能粘贴到“此电脑”");
            return;
        }
        let dst_dir = tab.target.clone();
        if self.model.clipboard.is_empty() {
            self.set_msg("剪贴板为空");
            return;
        }
        let items = self.model.clipboard.clone();
        let cut = self.model.clipboard_cut;
        let mut done = 0usize;
        let mut last_err: Option<String> = None;
        for src in &items {
            let Some(name) = src.file_name() else { continue };
            let dst = dst_dir.join(name);
            if dst.exists() {
                last_err = Some(format!("目标已存在：{}", name.to_string_lossy()));
                continue;
            }
            if dst.starts_with(src) {
                last_err = Some("不能把文件夹复制到它自身内部".to_string());
                continue;
            }
            let r = if cut {
                move_path(src, &dst)
            } else {
                copy_recursive(src, &dst)
            };
            match r {
                Ok(_) => done += 1,
                Err(e) => last_err = Some(format!("{}：{}", name.to_string_lossy(), e)),
            }
        }
        if cut && done == items.len() {
            self.model.clipboard.clear();
        }
        if let Some(err) = last_err {
            self.set_msg(err);
        } else {
            self.set_msg(format!("已粘贴 {} 项到 {}", done, dst_dir.display()));
        }
        self.refresh_all();
        self.publish();
        self.persist();
    }

    pub fn delete_selected(&mut self) -> Result<(), String> {
        let p = self.model.active;
        let Some(e) = self.model.selected_entry(p).cloned() else {
            return Err("请先选择要删除的文件或文件夹".to_string());
        };
        if e.is_drive {
            return Err("不能删除驱动器".to_string());
        }
        sys::recycle_path(&e.path)?;
        let name = e.name.clone();
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            let hidden = self.model.show_hidden;
            tab.reload(hidden, false);
            tab.selected = None;
        }
        self.set_msg(format!("已放入回收站：{}", name));
        self.publish();
        self.persist();
        Ok(())
    }

    pub fn open_rename_dialog(&mut self) {
        let p = self.model.active;
        let Some(e) = self.model.selected_entry(p).cloned() else {
            self.set_msg("请先选择要重命名的文件或文件夹");
            self.publish();
            return;
        };
        if e.is_drive {
            self.set_msg("不能重命名驱动器");
            self.publish();
            return;
        }
        self.rename_value.set(e.name);
        self.rename_open.set(true);
        let f = self.rename_focus.get();
        self.rename_focus.set(f.wrapping_add(1));
    }

    pub fn confirm_rename(&mut self) -> Result<(), String> {
        let new_name = self.rename_value.get().trim().to_string();
        if new_name.is_empty() {
            return Err("名称不能为空".to_string());
        }
        if new_name.contains(['\\', '/']) || new_name == "." || new_name == ".." {
            return Err("名称不能包含路径分隔符".to_string());
        }
        let p = self.model.active;
        let old = self
            .model
            .selected_entry(p)
            .map(|e| (e.path.clone(), e.name.clone()))
            .ok_or_else(|| "找不到要重命名的项目".to_string())?;
        if old.1 == new_name {
            self.rename_open.set(false);
            return Ok(());
        }
        let Some(parent) = old.0.parent() else {
            return Err("无法重命名此位置".to_string());
        };
        let dst = parent.join(&new_name);
        if dst.exists() {
            return Err(format!("“{}”已存在", new_name));
        }
        std::fs::rename(&old.0, &dst).map_err(|e| format!("重命名失败：{}", e))?;
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            let hidden = self.model.show_hidden;
            tab.reload(hidden, false);
            tab.selected = tab.entries.iter().position(|e| e.path == dst);
        }
        self.set_msg(format!("已重命名为：{}", new_name));
        self.rename_open.set(false);
        self.publish();
        self.persist();
        Ok(())
    }

    pub fn open_mkdir_dialog(&mut self) {
        let p = self.model.active;
        if self
            .model
            .panes[p]
            .active_tab()
            .map(|t| is_this_pc(&t.target))
            .unwrap_or(true)
        {
            self.set_msg("不能在“此电脑”中新建文件夹");
            self.publish();
            return;
        }
        self.mkdir_value.set("新建文件夹".to_string());
        self.mkdir_open.set(true);
        let f = self.mkdir_focus.get();
        self.mkdir_focus.set(f.wrapping_add(1));
    }

    pub fn confirm_mkdir(&mut self) -> Result<(), String> {
        let name = self.mkdir_value.get().trim().to_string();
        if name.is_empty() {
            return Err("文件夹名称不能为空".to_string());
        }
        if name.contains(['\\', '/']) || name == "." || name == ".." {
            return Err("名称不能包含路径分隔符".to_string());
        }
        let p = self.model.active;
        let dir = self
            .model
            .panes[p]
            .active_tab()
            .map(|t| t.target.clone())
            .ok_or_else(|| "当前没有活动目录".to_string())?;
        let dst = dir.join(&name);
        if dst.exists() {
            return Err(format!("“{}”已存在", name));
        }
        std::fs::create_dir(&dst).map_err(|e| format!("新建文件夹失败：{}", e))?;
        if let Some(tab) = self.model.panes[p].active_tab_mut() {
            let hidden = self.model.show_hidden;
            tab.reload(hidden, false);
            tab.selected = tab.entries.iter().position(|e| e.path == dst);
        }
        self.set_msg(format!("已新建文件夹：{}", name));
        self.mkdir_open.set(false);
        self.publish();
        self.persist();
        Ok(())
    }

    // ------------------------------------------------------------------ 导入/导出

    pub fn apply_qdr(&mut self, parsed: QdrParsed) -> usize {
        let hidden = self.model.show_hidden;
        let mut count = 0usize;
        for p in 0..2 {
            if parsed.panes[p].is_empty() {
                continue;
            }
            let tabs: Vec<Tab> = parsed.panes[p]
                .iter()
                .map(|t| Tab::load(t.clone(), hidden))
                .collect();
            count += tabs.len();
            let active = parsed.active[p].min(tabs.len() - 1);
            self.model.panes[p] = Pane { tabs, active };
        }
        self.model.active = 0;
        self.publish();
        self.persist();
        count
    }

    pub fn export_qdr(&mut self, path: &Path) -> Result<usize, String> {
        let tabs = self.model.saved_tab_paths();
        let active = [self.model.panes[0].active, self.model.panes[1].active];
        let count: usize = tabs[0].len() + tabs[1].len();
        qdr::write_qdr(path, &tabs, active)?;
        self.set_msg(format!(
            "已保存 Q-Dir 配置：{}（{} 个标签页）",
            path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            count
        ));
        Ok(count)
    }
}

pub fn fmt_mtime(t: Option<SystemTime>, offset: i64) -> String {
    match t {
        Some(t) => fmt_time(t, offset),
        None => "—".to_string(),
    }
}