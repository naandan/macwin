//! `--snapshot <dir> [scale]`: render every surface with sample data to PNG files, one by one
//! and composed into whole desktops. Used to review the design and as a smoke test in CI.

use tiny_skia::{IntRect, Pixmap, PixmapPaint, Transform};

use crate::config::WidgetCfg;
use crate::gfx::*;
use crate::menu::{Anchor, Popup};
use crate::settings::Pane;
use crate::sys::{Media, Weather};
use crate::*;

const W: f32 = 1440.0;
const H: f32 = 900.0;

/// Abstract dunes, so results don't depend on the machine's wallpaper.
fn wallpaper(dark: bool) -> Pixmap {
    let mut cv = Canvas::new(W, H, 1.0);
    let c = |h: u32| Rgba::rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
    let (sky, layers) = if dark {
        ((0x141a3c, 0x5a2f74), [(0x7a3b86, 0x3b2766), (0x43307c, 0x1f2458), (0x22356e, 0x121a3e), (0x142347, 0x0a0f24)])
    } else {
        ((0x6db7f5, 0xffd9b8), [(0xffb38a, 0xf08a8f), (0xef8aa4, 0xb56fc0), (0x9a78d8, 0x5f6bd0), (0x4f86dc, 0x2b57ad)])
    };
    cv.rrect_vgrad(0.0, 0.0, W, H, 0.0, c(sky.0), c(sky.1));
    cv.circle(1040.0, 300.0, 78.0, c(if dark { 0xf3e6d8 } else { 0xfff3df }).alpha(0.9));
    for (i, (a, b)) in layers.into_iter().enumerate() {
        let y = 390.0 + i as f32 * 115.0;
        let s = if i % 2 == 0 { 1.0 } else { -1.0 };
        let d = format!("M0 {} C360 {} 620 {} 860 {} C1080 {} 1270 {} 1440 {} L1440 900 L0 900 Z", y + 40.0 * s, y - 120.0 * s, y + 130.0 * s, y, y - 110.0 * s, y - 30.0, y + 50.0 * s);
        if let Some(p) = symbols::path(&d) {
            cv.fill_vgrad(&p, c(a), c(b));
        }
    }
    cv.pm
}

fn stamp(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    dst.draw_pixmap(x, y, src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

pub fn run(dir: &str, scale: f32) {
    let _ = std::fs::create_dir_all(dir);
    let s = scale;
    let apps = |n: &str, exe: &str| AppEntry { name: n.into(), path: exe.into(), args: String::new(), process: Some(exe.into()), icon: None };
    let mut cfg = Config { widgets: config::default_widgets(), ..Default::default() };
    cfg.dock.show_running_apps = false;
    cfg.apps = vec![
        apps("File Explorer", "explorer.exe"),
        apps("Mail", "olk.exe"),
        apps("Photos", "photos.exe"),
        apps("Camera", "windowscamera.exe"),
        apps("Calendar", "hxcalendarappimm.exe"),
        apps("Notepad", "notepad.exe"),
        apps("Media Player", "wmplayer.exe"),
        apps("Microsoft Store", "winstore.app.exe"),
        apps("Paint", "mspaint.exe"),
        apps("Clock", "time.exe"),
        apps("Calculator", "calculatorapp.exe"),
        apps("Terminal", "windowsterminal.exe"),
        apps("Task Manager", "taskmgr.exe"),
        apps("Settings", "systemsettings.exe"),
    ];
    let mon = RECT { left: 0, top: 0, right: (W * s) as i32, bottom: (H * s) as i32 };
    let mut env = Env {
        scr: Screen { s, mon, work: mon },
        cfg: cfg.clone(),
        dark: true,
        sys: SysState {
            weather: Some(Weather { temp: 29.0, high: 32.0, low: 24.0, code: 2, is_day: true, utc_offset: 7.0 }),
            media: None,
            wifi: Some(true),
            bluetooth: Some(true),
            brightness: Some(0.7),
        },
        vol: Some((0.55, false)),
        battery: Some(Battery { percent: 82, charging: false }),
        clock: Clock { h: 10, m: 9, wday: 5, day: 16, month: 1, year: 2026, sec: 32 },
        cursor: (-9999, -9999),
        fullscreen: false,
        cc_open: false,
        actions: Vec::new(),
        active_name: "File Explorer".into(),
        active_hwnd: HWND::default(),
        stats: (0.34, 0.58, 9.3, 16.0),
        mb_h: cfg.menubar.height,
        dock_bottom: mon.bottom,
        glass: Default::default(),
        bd_gen: 1,
        fg_rect: None,
    };
    let media = Media { title: "Golden Hour".into(), artist: "Sample Artist".into(), source: "Media Player".into(), playing: true, art: None };
    let save = |pm: &Pixmap, name: &str| {
        pm.save_png(std::path::Path::new(dir).join(format!("{name}.png"))).expect("write snapshot");
    };
    set_style(&cfg.appearance);
    save(appicons::macwin().level(f32::MAX), "app_icon");

    for dark in [true, false] {
        let tag = if dark { "dark" } else { "light" };
        env.dark = dark;
        env.cfg = cfg.clone();
        let mut store = glass::Store::default();
        let wall = wallpaper(dark);
        store.set_wallpaper(wall.clone());
        env.glass = store.materials(mon, &cfg);

        let mut base = Canvas::new(W, H, s);
        base.image(&wall, 0.0, 0.0, W, H, 0.0, 1.0);
        for (i, c) in cfg.widgets.iter().enumerate() {
            let mut w = widgets::Widget::new(&env, i, &WidgetCfg { y: c.y - 6.0, ..c.clone() });
            let (x, y) = (w.surf.x, w.surf.y);
            let pm = w.snapshot(&env);
            save(pm, &format!("widget_{}_{tag}", c.kind));
            stamp(&mut base.pm, pm, x, y);
        }
        let mut dock = dock::Dock::new(cfg.clone(), &mut env);
        let mut mb = menubar::MenuBar::new(&env);
        let mut notch = island::Island::new(&env);
        let mut cc = control::Control::new(&env);

        // Desktop 1: Control Center, hovered Dock.
        let mut d = base.pm.clone();
        stamp(&mut d, mb.snapshot(&env), 0, 0);
        env.sys.media = Some(media.clone());
        let (x, y) = (cc.surf.x, cc.surf.y);
        stamp(&mut d, cc.snapshot(&env), x, y);
        let (x, y) = (notch.surf.x, notch.surf.y);
        stamp(&mut d, notch.snapshot(&env, 3), x, y);
        env.sys.media = None;
        let (x, y) = (dock.surf.x, dock.surf.y);
        stamp(&mut d, dock.snapshot(&env, Some(4)), x, y);
        save(&d, &format!("desktop_{tag}"));

        // Desktop 2: open menu, shutdown alert, greeting in the notch.
        let mut d = base.pm.clone();
        mb.demo_open();
        stamp(&mut d, mb.snapshot(&env), 0, 0);
        let (x, y) = (notch.surf.x, notch.surf.y);
        stamp(&mut d, notch.snapshot(&env, 7), x, y);
        let (x, y) = (dock.surf.x, dock.surf.y);
        stamp(&mut d, dock.snapshot(&env, None), x, y);
        let mut a = dialog::Dialog::new(&env, dialog::Kind::Shutdown);
        let (x, y) = (a.surf.x, a.surf.y);
        stamp(&mut d, a.snapshot(&env), x, y);
        let mut m = Menu::new();
        system_menu(&mut m);
        let mut p = Popup::open(&env, m, MenuKind::System, Anchor::Below((10.0 * s) as i32, (29.0 * s) as i32));
        for (pm, x, y) in p.demo(&env, 2) {
            stamp(&mut d, pm, x, y);
        }
        drop(p);
        save(&d, &format!("desktop_menu_{tag}"));

        // Every settings pane.
        for (pane, name) in [(Pane::General, "general"), (Pane::Dock, "dock"), (Pane::MenuBar, "menubar"), (Pane::Control, "control"), (Pane::Notch, "notch"), (Pane::Widgets, "widgets")] {
            let mut st = settings::Settings::new(&env, pane);
            let (x, y) = (st.surf.x, st.surf.y);
            let pm = st.snapshot(&env);
            let mut back = Canvas::new(W, H, s);
            back.image(&wall, 0.0, 0.0, W, H, 0.0, 1.0);
            stamp(&mut back.pm, pm, x, y);
            if let Some(c) = IntRect::from_xywh(x, y, pm.width(), pm.height()).and_then(|r| back.pm.clone_rect(r)) {
                save(&c, &format!("settings_{name}_{tag}"));
            }
        }
        for (kind, name) in [(dialog::Kind::Restart, "restart"), (dialog::Kind::LogOut, "logout"), (dialog::Kind::EmptyTrash, "trash"), (dialog::Kind::About, "about")] {
            save(dialog::Dialog::new(&env, kind).snapshot(&env), &format!("dialog_{name}_{tag}"));
        }

        // Dock and notch styles.
        for style in ["floating", "attached", "full"] {
            let mut c = cfg.clone();
            c.dock.style = style.into();
            dock.set_cfg(c, &env);
            let mut back = base.pm.clone();
            let (x, y) = (dock.surf.x, dock.surf.y);
            stamp(&mut back, dock.snapshot(&env, None), x, y);
            let h = (110.0 * s) as u32;
            if let Some(c) = IntRect::from_xywh(0, mon.bottom - h as i32, mon.right as u32, h).and_then(|r| back.clone_rect(r)) {
                save(&c, &format!("dock_{style}_{tag}"));
            }
        }
        for style in ["notch", "island"] {
            env.cfg.notch.style = style.into();
            notch.relayout(&env);
            for m in 0..8u8 {
                env.sys.media = matches!(m, 2 | 3).then(|| media.clone());
                let mut back = base.pm.clone();
                stamp(&mut back, mb.snapshot(&env), 0, 0);
                let (x, y) = (notch.surf.x, notch.surf.y);
                stamp(&mut back, notch.snapshot(&env, m), x, y);
                if let Some(c) = IntRect::from_xywh(x, y, (480.0 * s) as u32, (220.0 * s) as u32).and_then(|r| back.clone_rect(r)) {
                    save(&c, &format!("{style}_{m}_{tag}"));
                }
            }
            env.sys.media = None;
        }
    }
}
