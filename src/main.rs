#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod listing;
mod model;
mod qdr;
mod sys;
mod util;
mod widgets;

use std::path::PathBuf;

use windui::core::EventCtx;
use windui::event::MenuItem;
use windui::prelude::*;
use windui::ui::TextContent;

use listing::THIS_PC;
use model::{Core, Model, Shared};
use widgets::{
    FileList, StatusBar, TabBar, C_ACCENT, C_ACCENT_SOFT, C_BG, C_CARD_BORDER, C_SUBTEXT,
    C_TEXT, C_WHITE,
};

enum AppMsg {
    ImportDone(Option<PathBuf>),
    SaveDone(Option<PathBuf>),
}

fn color(hex: u32) -> Color {
    Color::hex(hex)
}

fn begin_import(ctx: &mut EventCtx, tx: &Sender<AppMsg>) {
    let tx = tx.clone();
    ctx.defer_blocking(move || {
        let picked = PickDialog::new()
            .title("导入 Q-Dir 配置")
            .filter("Q-Dir 配置 (*.qdr)", &["qdr"])
            .filter("所有文件 (*.*)", &["*"])
            .pick_file();
        let _ = tx.send(AppMsg::ImportDone(picked));
    });
}

fn begin_save(ctx: &mut EventCtx, tx: &Sender<AppMsg>) {
    let tx = tx.clone();
    ctx.defer_blocking(move || {
        let picked = PickDialog::new()
            .title("保存 Q-Dir 配置")
            .filter("Q-Dir 配置 (*.qdr)", &["qdr"])
            .directory(qdr::save_dialog_dir())
            .file_name(qdr::default_save_name())
            .save_file();
        let _ = tx.send(AppMsg::SaveDone(picked));
    });
}

fn confirm_rename(shared: &Shared, ctx: &mut EventCtx) {
    let res = {
        let mut c = shared.0.borrow_mut();
        c.confirm_rename()
    };
    match res {
        Ok(()) => {
            ctx.release_focus();
            ctx.mark_layout_dirty();
            ctx.mark_dirty_all();
        }
        Err(e) => ctx.toast_err(e),
    }
}

fn confirm_mkdir(shared: &Shared, ctx: &mut EventCtx) {
    let res = {
        let mut c = shared.0.borrow_mut();
        c.confirm_mkdir()
    };
    match res {
        Ok(()) => {
            ctx.release_focus();
            ctx.mark_layout_dirty();
            ctx.mark_dirty_all();
        }
        Err(e) => ctx.toast_err(e),
    }
}

fn build_title_bar(shared: Shared, tx: Sender<AppMsg>) -> Element {
    // ---------------- menus ----------------
    let sh = shared.clone();
    let tx_file = tx.clone();
    let file_btn = Element::button("文件")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| {
            let sh1 = sh.clone();
            let tx1 = tx_file.clone();
            let items = file_menu_items(sh1, tx1);
            let mut req = MenuRequest::below(ctx.bounds(), items);
            req.click_through = false;
            ctx.show_menu_request(req);
        });

    let sh = shared.clone();
    let edit_btn = Element::button("编辑")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| {
            let items = edit_menu_items(sh.clone());
            let mut req = MenuRequest::below(ctx.bounds(), items);
            req.click_through = false;
            ctx.show_menu_request(req);
        });

    let sh = shared.clone();
    let view_btn = Element::button("视图")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| {
            let items = view_menu_items(sh.clone());
            let mut req = MenuRequest::below(ctx.bounds(), items);
            req.click_through = false;
            ctx.show_menu_request(req);
        });

    let sh = shared.clone();
    let help_btn = Element::button("帮助")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| {
            let items = help_menu_items(sh.clone());
            let mut req = MenuRequest::below(ctx.bounds(), items);
            req.click_through = false;
            ctx.show_menu_request(req);
        });

    // ---------------- right actions ----------------
    let tx_import = tx.clone();
    let import_btn = Element::button("导入 Q-Dir")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| begin_import(ctx, &tx_import));

    let tx_save = tx.clone();
    let save_btn = Element::button("保存 Q-Dir")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| begin_save(ctx, &tx_save));

    let sh = shared.clone();
    let new_tab_btn = Element::button("＋ 新建标签页")
        .small()
        .corner(8.0)
        .on_click(move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.new_tab(p);
            }
            ctx.mark_layout_dirty();
            ctx.mark_dirty_all();
        });

    Element::row()
        .width_match()
        .height(50)
        .cross(Align::Stretch)
        .window_drag()
        .child(
            Element::row()
                .padding_edges(Insets::new(14, 0, 0, 0))
                .cross(Align::Center)
                .spacing(9)
                .child(
                    Element::image_bytes(include_bytes!("../app-icon-64.png"))
                        .width(24)
                        .height(24),
                )
                .child(
                    Element::label("QDirLite")
                        .font_size(15.0)
                        .font_weight(700)
                        .fg(color(C_TEXT)),
                )
                .child(
                    Element::label("windui")
                        .font_size(10.5)
                        .font_weight(700)
                        .fg(color(C_ACCENT))
                        .padding_xy(7, 2)
                        .bg(color(0xDCEAFF))
                        .corner(6.0),
                ),
        )
        .child(
            Element::row()
                .padding_edges(Insets::new(14, 0, 0, 0))
                .cross(Align::Center)
                .spacing(4)
                .child(file_btn)
                .child(edit_btn)
                .child(view_btn)
                .child(help_btn),
        )
        .child(Element::flex_spacer())
        .child(
            Element::row()
                .padding_edges(Insets::new(0, 0, 10, 0))
                .cross(Align::Center)
                .spacing(6)
                .child(import_btn)
                .child(save_btn)
                .child(new_tab_btn),
        )
        .child(Element::window_button(WindowButtonKind::Minimize))
        .child(Element::window_button(WindowButtonKind::Maximize))
        .child(Element::window_button(WindowButtonKind::Close))
}

fn file_menu_items(shared: Shared, tx: Sender<AppMsg>) -> Vec<MenuItem> {
    let mut items = Vec::new();
    let tx1 = tx.clone();
    items.push(MenuItem::run(
        "导入 Q-Dir 配置…",
        move |ctx| begin_import(ctx, &tx1),
        false,
    ));
    let tx2 = tx.clone();
    items.push(MenuItem::run(
        "保存 Q-Dir 配置…",
        move |ctx| begin_save(ctx, &tx2),
        false,
    ));
    items.push(MenuItem::separator());

    let sh = shared.clone();
    items.push(MenuItem::run(
        "新建标签页",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.new_tab(p);
            }
            ctx.mark_layout_dirty();
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "新建文件夹…",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.open_mkdir_dialog();
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "刷新",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.refresh(p);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    items.push(MenuItem::separator());
    let autostart_on = sys::is_autostart_enabled();
    let sh = shared.clone();
    items.push(MenuItem::run(
        "开机自启动",
        move |ctx| {
            let enable = !autostart_on;
            match sys::set_autostart(enable) {
                Ok(()) => {
                    let msg = if enable {
                        "已开启开机自启动"
                    } else {
                        "已关闭开机自启动"
                    };
                    {
                        let mut c = sh.0.borrow_mut();
                        c.set_msg(msg);
                        c.publish();
                    }
                    ctx.toast_ok(msg);
                    ctx.mark_dirty_all();
                }
                Err(e) => ctx.toast_err(e),
            }
        },
        autostart_on,
    ));
    items.push(MenuItem::separator());
    items.push(MenuItem::run(
        "退出 QDirLite",
        move |ctx| ctx.request_close(),
        false,
    ));
    items
}

fn edit_menu_items(shared: Shared) -> Vec<MenuItem> {
    let mut items = Vec::new();
    let sh = shared.clone();
    items.push(MenuItem::run(
        "复制",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.copy_selected(false);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "剪切",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.copy_selected(true);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "粘贴",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.paste();
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    items.push(MenuItem::separator());
    let sh = shared.clone();
    items.push(MenuItem::run(
        "重命名…",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.open_rename_dialog();
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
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
    ));
    items.push(MenuItem::separator());
    let sh = shared.clone();
    items.push(MenuItem::run(
        "新建文件夹…",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.open_mkdir_dialog();
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    items
}

fn view_menu_items(shared: Shared) -> Vec<MenuItem> {
    let hidden_on = shared.0.borrow().model.show_hidden;
    let mut items = Vec::new();
    let sh = shared.clone();
    items.push(MenuItem::run(
        "上一级",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.go_up(p);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "后退",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.go_back(p);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "前进",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.go_forward(p);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "刷新",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.refresh(p);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    items.push(MenuItem::separator());
    let sh = shared.clone();
    items.push(MenuItem::run(
        "显示隐藏文件",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                c.toggle_hidden();
            }
            ctx.mark_dirty_all();
        },
        hidden_on,
    ));
    let sh = shared.clone();
    items.push(MenuItem::run(
        "此电脑",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let p = c.model.active;
                c.navigate(p, PathBuf::from(THIS_PC), true);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    items.push(MenuItem::separator());
    let sh = shared.clone();
    items.push(MenuItem::run(
        "切换活动栏",
        move |ctx| {
            {
                let mut c = sh.0.borrow_mut();
                let other = 1 - c.model.active;
                c.switch_pane(other);
            }
            ctx.mark_dirty_all();
        },
        false,
    ));
    items
}

fn help_menu_items(shared: Shared) -> Vec<MenuItem> {
    let sh = shared.clone();
    let shortcuts = MenuItem::run(
        "快捷键一览",
        move |ctx| {
            {
                let c = sh.0.borrow();
                c.shortcuts_open.set(true);
            }
            ctx.mark_layout_dirty();
            ctx.mark_dirty_all();
        },
        false,
    );
    let sh = shared.clone();
    let about = MenuItem::run(
        "关于 QDirLite",
        move |ctx| {
            {
                let c = sh.0.borrow();
                c.about_open.set(true);
            }
            ctx.mark_layout_dirty();
            ctx.mark_dirty_all();
        },
        false,
    );
    vec![shortcuts, MenuItem::separator(), about]
}

fn nav_button(glyph: &str, tip: &str) -> Element {
    Element::icon_button(glyph.to_string())
        .size(28, 28)
        .fg(color(C_SUBTEXT))
        .tooltip(tip.to_string())
}

fn build_pane(shared: Shared, pane: usize) -> Element {
    let (addr, split) = {
        let c = shared.0.borrow();
        (c.addr[pane], c.split)
    };

    // tab bar
    let tabbar = Element::leaf()
        .widget(TabBar::new(shared.clone(), pane))
        .width_match();

    // navigation buttons
    let sh = shared.clone();
    let back = nav_button("←", "后退").on_click(move |ctx| {
        {
            let mut c = sh.0.borrow_mut();
            c.go_back(pane);
        }
        ctx.mark_dirty_all();
    });
    let sh = shared.clone();
    let forward = nav_button("→", "前进").on_click(move |ctx| {
        {
            let mut c = sh.0.borrow_mut();
            c.go_forward(pane);
        }
        ctx.mark_dirty_all();
    });
    let sh = shared.clone();
    let up = nav_button("↑", "上一级").on_click(move |ctx| {
        {
            let mut c = sh.0.borrow_mut();
            c.go_up(pane);
        }
        ctx.mark_dirty_all();
    });
    let sh = shared.clone();
    let refresh = nav_button("↻", "刷新 (F5)").on_click(move |ctx| {
        {
            let mut c = sh.0.borrow_mut();
            c.refresh(pane);
        }
        ctx.mark_dirty_all();
    });

    // disk / this-pc menu
    let sh = shared.clone();
    let disk_btn = Element::button("磁盘 ▾")
        .small()
        .neutral()
        .outline_soft()
        .corner(8.0)
        .on_click(move |ctx| {
            let mut items = Vec::new();
            {
                let sh1 = sh.clone();
                items.push(MenuItem::run(
                    "此电脑",
                    move |ctx| {
                        {
                            let mut c = sh1.0.borrow_mut();
                            c.navigate(pane, PathBuf::from(THIS_PC), true);
                        }
                        ctx.mark_dirty_all();
                    },
                    false,
                ));
                items.push(MenuItem::separator());
                for letter in b'C'..=b'Z' {
                    let root = PathBuf::from(format!("{}:\\", letter as char));
                    if !root.exists() {
                        continue;
                    }
                    let label = format!("本地磁盘 ({}:)", letter as char);
                    let sh2 = sh.clone();
                    items.push(MenuItem::run(
                        label,
                        move |ctx| {
                            {
                                let mut c = sh2.0.borrow_mut();
                                c.navigate(pane, root.clone(), true);
                            }
                            ctx.mark_dirty_all();
                        },
                        false,
                    ));
                }
            }
            let mut req = MenuRequest::below(ctx.bounds(), items);
            req.click_through = false;
            ctx.show_menu_request(req);
        });

    // address input
    let sh = shared.clone();
    let addr_input = Element::text_input(addr, "输入路径后按回车跳转…")
        .weight(1.0)
        .on_submit(move |ctx| {
            let text = addr.get();
            {
                let mut c = sh.0.borrow_mut();
                c.navigate_text(pane, &text);
            }
            ctx.release_focus();
            ctx.mark_dirty_all();
        });

    let nav_row = Element::row()
        .width_match()
        .height(46)
        .padding_edges(Insets::new(8, 0, 8, 0))
        .cross(Align::Center)
        .spacing(3)
        .child(back)
        .child(forward)
        .child(up)
        .child(refresh)
        .child(disk_btn)
        .child(addr_input);

    let file_list = Element::leaf()
        .widget(FileList::new(shared.clone(), pane))
        .width_match()
        .weight(1.0);

    let _ = split;
    Element::col()
        .fill()
        .bg(color(C_WHITE))
        .corner(14.0)
        .border(color(C_CARD_BORDER), 1)
        .child(tabbar)
        .child(nav_row)
        .child(file_list)
}

fn field_dialog(
    open: Signal<bool>,
    title: &'static str,
    hint: &'static str,
    placeholder: &'static str,
    value: Signal<String>,
    focus: Signal<u64>,
    shared: Shared,
    on_confirm: fn(&Shared, &mut EventCtx),
) -> Element {
    let sh_close = shared.clone();
    let sh_close2 = shared.clone();
    let sh_ok = shared.clone();
    let sh_submit = shared.clone();
    let panel = Element::col()
        .width(430)
        .bg(color(C_WHITE))
        .corner(16.0)
        .border(color(C_CARD_BORDER), 1)
        .padding(20)
        .spacing(12)
        .child(
            Element::row()
                .width_match()
                .cross(Align::Center)
                .child(
                    Element::label(title)
                        .font_size(16.0)
                        .font_weight(700)
                        .fg(color(C_TEXT))
                        .weight(1.0),
                )
                .child(
                    Element::icon_button("×".to_string())
                        .size(28, 28)
                        .fg(color(C_SUBTEXT))
                        .on_click(move |ctx| {
                            sh_close.0.borrow().close_dialogs();
                            ctx.release_focus();
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }),
                ),
        )
        .child(
            Element::label(hint)
                .font_size(12.0)
                .fg(color(C_SUBTEXT)),
        )
        .child(
            Element::text_input(value, placeholder)
                .width_match()
                .focus_select_all_when(focus)
                .on_submit(move |ctx| on_confirm(&sh_submit, ctx)),
        )
        .child(
            Element::row()
                .width_match()
                .spacing(8)
                .child(Element::flex_spacer())
                .child(
                    Element::button("取消")
                        .neutral()
                        .outline_soft()
                        .on_click(move |ctx| {
                            sh_close2.0.borrow().close_dialogs();
                            ctx.release_focus();
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }),
                )
                .child(
                    Element::button("确定").on_click(move |ctx| {
                        on_confirm(&sh_ok, ctx);
                    }),
                ),
        );
    Element::dialog(open, panel)
}

fn shortcut_row(key: &str, desc: &str) -> Element {
    Element::row()
        .width_match()
        .spacing(12)
        .cross(Align::Center)
        .child(
            Element::label(key.to_string())
                .font_size(11.5)
                .font_weight(600)
                .fg(color(C_ACCENT))
                .bg(color(C_ACCENT_SOFT))
                .padding_xy(8, 3)
                .corner(6.0)
                .width(134),
        )
        .child(
            Element::label(desc.to_string())
                .font_size(12.5)
                .fg(color(C_SUBTEXT)),
        )
}

fn build_dialogs(shared: Shared) -> Vec<Element> {
    let (rename_open, rename_value, rename_focus, mkdir_open, mkdir_value, mkdir_focus, about_open, shortcuts_open) = {
        let c = shared.0.borrow();
        (
            c.rename_open,
            c.rename_value,
            c.rename_focus,
            c.mkdir_open,
            c.mkdir_value,
            c.mkdir_focus,
            c.about_open,
            c.shortcuts_open,
        )
    };

    let rename_dialog = field_dialog(
        rename_open,
        "重命名",
        "输入新的文件或文件夹名称",
        "名称",
        rename_value,
        rename_focus,
        shared.clone(),
        confirm_rename,
    );
    let mkdir_dialog = field_dialog(
        mkdir_open,
        "新建文件夹",
        "输入新文件夹的名称",
        "文件夹名称",
        mkdir_value,
        mkdir_focus,
        shared.clone(),
        confirm_mkdir,
    );

    // about
    let sh = shared.clone();
    let sh2 = sh.clone();
    let about_panel = Element::col()
        .width(500)
        .bg(color(C_WHITE))
        .corner(16.0)
        .border(color(C_CARD_BORDER), 1)
        .padding(22)
        .spacing(12)
        .child(
            Element::row()
                .width_match()
                .cross(Align::Center)
                .spacing(10)
                .child(
                    Element::image_bytes(include_bytes!("../app-icon-64.png"))
                        .width(36)
                        .height(36),
                )
                .child(
                    Element::col()
                        .weight(1.0)
                        .child(
                            Element::label("QDirLite · windui 版")
                                .font_size(17.0)
                                .font_weight(700)
                                .fg(color(C_TEXT)),
                        )
                        .child(
                            Element::label("轻量双栏多标签文件管理器")
                                .font_size(12.0)
                                .fg(color(C_SUBTEXT)),
                        ),
                )
                .child(
                    Element::icon_button("×".to_string())
                        .size(28, 28)
                        .fg(color(C_SUBTEXT))
                        .on_click(move |ctx| {
                            sh2.0.borrow().about_open.set(false);
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }),
                ),
        )
        .child(Element::divider())
        .child(
            Element::label(
                "基于 Rust + windui 0.40.0 重写的原生 GUI 版本：左右双栏、每栏多标签、标签自动换行、\
                 文件虚拟列表与系统图标、Q-Dir 12.28 .qdr 配置导入与保存、文件复制/剪切/粘贴/重命名/回收站 / 新建文件夹、\
                 地址栏与常用快捷键、右键在资源管理器中打开/查看属性、开机自启动开关。",
            )
            .font_size(12.5)
            .fg(color(C_SUBTEXT)),
        )
        .child(
            Element::label(format!(
                "windui {}  ·  Software 光栅渲染（原生 DirectWrite 文字）",
                windui::VERSION
            ))
            .font_size(12.0)
            .fg(color(C_SUBTEXT)),
        )
        .child(
            Element::label(
                "内存说明：已把 windui 软光栅的整窗缓冲从 2 份降为 1 份，并改用 64/256 px 图标避免解码 1024 px 大图。\
                 在高 DPI 测试环境下，本窗口实测私有内存约 17 MB（优化前约 43 MB）；旧的原生 Win32 + GDI 版本约 3 MB。若必须 ≤10 MB，请使用旧版。",
            )
            .font_size(12.0)
            .fg(color(0x8A5A00))
            .bg(color(0xFFF7E8))
            .padding(10)
            .corner(8.0),
        )
        .child(
            Element::row()
                .width_match()
                .child(Element::flex_spacer())
                .child(
                    Element::button("知道了")
                        .corner(8.0)
                        .on_click(move |ctx| {
                            sh.0.borrow().about_open.set(false);
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }),
                ),
        );
    let about_dialog = Element::dialog(about_open, about_panel);

    // shortcuts
    let sh = shared.clone();
    let sh2 = sh.clone();
    let shortcuts_panel = Element::col()
        .width(570)
        .bg(color(C_WHITE))
        .corner(16.0)
        .border(color(C_CARD_BORDER), 1)
        .padding(22)
        .spacing(9)
        .child(
            Element::row()
                .width_match()
                .cross(Align::Center)
                .child(
                    Element::label("快捷键一览")
                        .font_size(16.0)
                        .font_weight(700)
                        .fg(color(C_TEXT))
                        .weight(1.0),
                )
                .child(
                    Element::icon_button("×".to_string())
                        .size(28, 28)
                        .fg(color(C_SUBTEXT))
                        .on_click(move |ctx| {
                            sh2.0.borrow().shortcuts_open.set(false);
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }),
                ),
        )
        .child(shortcut_row("Ctrl + T", "在当前栏新建标签页"))
        .child(shortcut_row("Ctrl + W", "关闭当前标签页"))
        .child(shortcut_row("F6", "切换活动栏（左 / 右）"))
        .child(shortcut_row("Enter / 双击", "打开选中的文件夹或文件"))
        .child(shortcut_row("Backspace", "返回上一级目录"))
        .child(shortcut_row("↑ ↓ / Home / End", "在文件列表中选择"))
        .child(shortcut_row("F2", "重命名选中的项目"))
        .child(shortcut_row("Delete", "把选中的项目移到回收站"))
        .child(shortcut_row("Ctrl + C / X / V", "复制 / 剪切 / 粘贴"))
        .child(shortcut_row("Ctrl + Shift + N", "新建文件夹"))
        .child(shortcut_row("F5 / Ctrl + H", "刷新 / 显示或隐藏隐藏文件"))
        .child(
            Element::row()
                .width_match()
                .child(Element::flex_spacer())
                .child(
                    Element::button("关闭")
                        .corner(8.0)
                        .on_click(move |ctx| {
                            sh.0.borrow().shortcuts_open.set(false);
                            ctx.mark_layout_dirty();
                            ctx.mark_dirty_all();
                        }),
                ),
        );
    let shortcuts_dialog = Element::dialog(shortcuts_open, shortcuts_panel);

    vec![rename_dialog, mkdir_dialog, about_dialog, shortcuts_dialog]
}

fn handle_shortcut(ctx: &windui::event::ShortcutCtx, ev: &windui::event::KeyEvent, shared: &Shared) -> bool {
    if !ev.pressed {
        return false;
    }
    let mut c = shared.0.borrow_mut();
    if c.any_dialog_open() {
        if ev.key == Key::Escape {
            c.close_dialogs();
            return true;
        }
        return false;
    }
    if ctx.focus_accepts_text() {
        return false;
    }
    let p = c.model.active;
    if ev.key == Key::Enter {
        let pending = c.open_selected(p);
        drop(c);
        if let Some(path) = pending {
            if let Err(err) = sys::open_with_shell(&path) {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                let mut c = shared.0.borrow_mut();
                c.set_msg(format!("{}：{}", err, name));
                c.publish();
            }
        }
        return true;
    }
    match ev.key {
        Key::F(6) => {
            let other = 1 - p;
            c.switch_pane(other);
            true
        }
        Key::F(5) => {
            c.refresh(p);
            true
        }
        Key::F(2) => {
            c.open_rename_dialog();
            true
        }
        Key::Delete => {
            if let Err(e) = c.delete_selected() {
                c.set_msg(e);
                c.publish();
            }
            true
        }
        Key::Backspace => {
            c.go_up(p);
            true
        }
        Key::Up => {
            c.select_step(p, -1);
            true
        }
        Key::Down => {
            c.select_step(p, 1);
            true
        }
        Key::Home => {
            c.select_edge(p, false);
            true
        }
        Key::End => {
            c.select_edge(p, true);
            true
        }
        Key::PageUp => {
            c.select_page(p, -1);
            true
        }
        Key::PageDown => {
            c.select_page(p, 1);
            true
        }
        Key::Other(code) if ev.ctrl => match code {
            0x54 => {
                c.new_tab(p);
                true
            }
            0x57 => {
                c.close_active_tab(p);
                true
            }
            0x43 => {
                c.copy_selected(false);
                true
            }
            0x58 => {
                c.copy_selected(true);
                true
            }
            0x56 => {
                c.paste();
                true
            }
            0x48 => {
                c.toggle_hidden();
                true
            }
            0x4E if ev.shift => {
                c.open_mkdir_dialog();
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn main() {
    let shared = Core::new(Model::load_initial());
    let (title_sig, split) = {
        let c = shared.0.borrow();
        (c.title, c.split)
    };

    let mut app = App::new("QDirLite", 1160, 720)
        .title(TextContent::from(title_sig))
        .icon(
            WindowIcon::from_image(&Image::from_png_bytes(include_bytes!("../app-icon-256.png")).unwrap())
                .unwrap(),
        )
        .frameless()
        .min_size(1020, 600)
        .bg(color(C_BG))
        .escape_closes_window(false)
        .screenshot_from_args();

    // Channel for native dialogs (import/save .qdr)
    let sh_msg = shared.clone();
    let tx = app.channel::<AppMsg>(move |ctx, msg| match msg {
        AppMsg::ImportDone(Some(path)) => {
            match qdr::parse_qdr(&path) {
                Some(parsed) => {
                    let count = {
                        let mut c = sh_msg.0.borrow_mut();
                        let n = c.apply_qdr(parsed);
                        c.set_msg(format!(
                            "已导入 Q-Dir 配置：{}（{} 个标签页）",
                            path.file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                            n
                        ));
                        n
                    };
                    ctx.mark_layout_dirty();
                    ctx.mark_dirty_all();
                    ctx.toast_ok(format!("已导入 Q-Dir 配置（{} 个标签页）", count));
                }
                None => {
                    {
                        let mut c = sh_msg.0.borrow_mut();
                        c.set_msg("导入失败：不是可识别的 Q-Dir .qdr 文件");
                        c.publish();
                    }
                    ctx.mark_dirty_all();
                    ctx.toast_err("无法解析这个 Q-Dir 配置文件");
                }
            }
        }
        AppMsg::ImportDone(None) => {}
        AppMsg::SaveDone(Some(mut path)) => {
            if path.extension().is_none() {
                path.set_extension("qdr");
            }
            let res = {
                let mut c = sh_msg.0.borrow_mut();
                c.export_qdr(&path)
            };
            match res {
                Ok(count) => {
                    ctx.mark_dirty_all();
                    ctx.toast_ok(format!("已保存 Q-Dir 配置（{} 个标签页）", count));
                }
                Err(e) => {
                    {
                        let mut c = sh_msg.0.borrow_mut();
                        c.set_msg(format!("保存失败：{}", e));
                    }
                    ctx.mark_dirty_all();
                    ctx.toast_err(e);
                }
            }
        }
        AppMsg::SaveDone(None) => {}
    });

    // Save state when the window is closed
    let sh_close = shared.clone();
    app = app.on_close_request(move |_ctx| {
        {
            let c = sh_close.0.borrow();
            c.persist();
        }
        true
    });

    // 自动刷新：窗口重新获得焦点时刷新左右两栏当前标签页
    let sh_focus = shared.clone();
    app = app.on_window_activated(move |ctx, active| {
        if active {
            {
                sh_focus.0.borrow_mut().refresh_visible();
            }
            ctx.mark_dirty_all();
        }
    });

    // Global shortcuts
    let sh_key = shared.clone();
    app = app.on_shortcut(move |ctx, ev| handle_shortcut(ctx, &ev, &sh_key));

    // ---- UI ----
    let title_bar = build_title_bar(shared.clone(), tx.clone());

    let pane0 = build_pane(shared.clone(), 0);
    let pane1 = build_pane(shared.clone(), 1);
    let split_view = Element::split_opts(
        Axis::Horizontal,
        pane0,
        pane1,
        split,
        SplitOpts {
            thickness: 10,
            min: 0.25,
            max: 0.75,
        },
    )
    .fill();

    let body = Element::col()
        .width_match()
        .weight(1.0)
        .padding_edges(Insets::new(12, 4, 12, 0))
        .child(split_view);

    let status = Element::row()
        .width_match()
        .padding_edges(Insets::new(12, 6, 12, 10))
        .child(
            Element::leaf()
                .widget(StatusBar::new(shared.clone()))
                .height(32)
                .weight(1.0),
        );

    let main_col = Element::col()
        .fill()
        .child(title_bar)
        .child(body)
        .child(status);
    let mut root = Element::stack().fill().bg(color(C_BG)).child(main_col);
    for d in build_dialogs(shared.clone()) {
        root = root.child(d);
    }

    app = app.content(root);
    app.run();
}