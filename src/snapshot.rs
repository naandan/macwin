//! `--snapshot <dir> [scale]`: render every surface with sample data to PNG files, one by one
//! and composed into whole desktops. Used to review the design and as a smoke test in CI.

use tiny_skia::{IntRect, Pixmap, PixmapPaint, Transform};

use crate::config::WidgetCfg;
use crate::gfx::*;
use crate::menu::{Anchor, Popup};
use crate::settings::Pane;
use crate::sys::{Hour, Media, Weather};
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
    let mut cfg = Config { location: config::LocationCfg { city: "Coblong".into(), region: "Kota Bandung, Jawa Barat".into(), latitude: -6.885, longitude: 107.613 }, widgets: config::default_widgets(), ..Default::default() };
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
    let hours = [(10, 29.0, 2, 10), (11, 30.0, 2, 10), (12, 31.0, 1, 20), (13, 32.0, 80, 55), (14, 31.0, 80, 60), (15, 30.0, 61, 45), (16, 29.0, 3, 20), (17, 28.0, 2, 10)]
        .map(|(h, temp, code, rain)| Hour { h, temp, code, is_day: true, rain })
        .to_vec();
    let mut env = Env {
        scr: Screen { s, mon, work: mon },
        cfg: cfg.clone(),
        dark: true,
        sys: SysState {
            weather: Some(Weather { temp: 29.0, high: 32.0, low: 24.0, code: 2, is_day: true, utc_offset: 7.0, feels: 33.0, humidity: 74, hours }),
            media: None,
            wifi: Some(true),
            bluetooth: Some(true),
            locate: Default::default(),
        },
        vol: Some((0.55, false)),
        sound_name: "Speakers (High Definition Audio)".into(),
        displays: vec![bright::Display { name: "Built-in Display".into(), level: 0.7 }],
        panel: None,
        background: true,
        battery: Some(Battery { percent: 82, charging: false }),
        clock: Clock { h: 10, m: 9, wday: 5, day: 16, month: 1, year: 2026, sec: 32 },
        cursor: (-9999, -9999),
        fullscreen: false,
        dock_up: false,
        cc_open: false,
        actions: Vec::new(),
        active_name: "File Explorer".into(),
        active_hwnd: HWND::default(),
        load: sample_load(),
        mb_h: cfg.menubar.height,
        dock_bottom: mon.bottom,
        glass: Default::default(),
        bd_gen: 1,
        fg_rect: None,
        apps: sample_apps(),
        used: Default::default(),
        clips: vec!["Jl. Ganesa No. 10, Bandung".into(), "https://github.com/naandan/macwin".into(), "Rapat jam 10 di ruang 2".into()],
        rates: crate::rates::Rates::sample(),
    };
    let media = Media { title: "Golden Hour".into(), artist: "Sample Artist".into(), source: "Media Player".into(), playing: true, art: Some(cover()), tint: Some(Rgba::rgb(255, 176, 92)), pos: 73.0, len: 214.0, at: None };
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

        // Two screens, picked with the keyboard.
        env.displays.push(bright::Display { name: "DELL U2723QE".into(), level: 0.45 });
        cc.set_open(true);
        cc.snapshot(&env);
        for k in [VK_DOWN, VK_DOWN] {
            cc.key(&mut env, k);
        }
        cc.relayout(&env);
        save(cc.snapshot(&env), &format!("control_two_{tag}"));
        cc.set_open(false);
        env.displays.pop();
        cc.relayout(&env);

        // Desktop 2: open menu, shutdown alert, greeting in the notch.
        let mut d = base.pm.clone();
        mb.demo_open();
        stamp(&mut d, mb.snapshot(&env), 0, 0);
        let (x, y) = (notch.surf.x, notch.surf.y);
        stamp(&mut d, notch.snapshot(&env, 11), x, y);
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
        for (pane, name) in [(Pane::General, "general"), (Pane::Dock, "dock"), (Pane::MenuBar, "menubar"), (Pane::Control, "control"), (Pane::Notch, "notch"), (Pane::Launchpad, "launchpad"), (Pane::Windows, "windows"), (Pane::Notifications, "notifications"), (Pane::Widgets, "widgets")] {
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
            for m in 0..17u8 {
                env.sys.media = matches!(m, 2..=4).then(|| media.clone());
                let mut back = base.pm.clone();
                stamp(&mut back, mb.snapshot(&env), 0, 0);
                let (x, y) = (notch.surf.x, notch.surf.y);
                stamp(&mut back, notch.snapshot(&env, m), x, y);
                if let Some(c) = IntRect::from_xywh(x, y, (480.0 * s) as u32, (240.0 * s) as u32).and_then(|r| back.clone_rect(r)) {
                    save(&c, &format!("{style}_{m}_{tag}"));
                }
            }
            env.sys.media = None;
        }

        // Glass notch.
        env.cfg.notch.style = "notch".into();
        env.cfg.notch.material = "glass".into();
        notch.relayout(&env);
        for m in [0u8, 3] {
            let mut back = base.pm.clone();
            stamp(&mut back, mb.snapshot(&env), 0, 0);
            let (x, y) = (notch.surf.x, notch.surf.y);
            stamp(&mut back, notch.snapshot(&env, m), x, y);
            if let Some(c) = IntRect::from_xywh(x, y, (480.0 * s) as u32, (240.0 * s) as u32).and_then(|r| back.clone_rect(r)) {
                save(&c, &format!("notch_glass_{m}_{tag}"));
            }
        }
        env.cfg = cfg.clone();
        dock.set_cfg(cfg.clone(), &env);

        {
            let mut d = base.pm.clone();
            let old = env.sys.media.replace(media.clone());
            for (i, (kind, text)) in [("music", ""), ("photo", ""), ("notes", "Belanja: kopi, susu, roti\n\nTelepon Bu Rina soal kontrak sebelum jam tiga")].into_iter().enumerate() {
                let c = WidgetCfg { kind: kind.into(), x: 400.0 + i as f32 * 176.0, y: 60.0, size: 164.0 };
                let mut w = widgets::Widget::new(&env, i, &c);
                w.sample(text, cover());
                let (x, y) = (w.surf.x, w.surf.y);
                stamp(&mut d, w.snapshot(&env), x, y);
            }
            env.sys.media = old;
            save(&d, &format!("widgets_new_{tag}"));
        }
        // Search, notifications, window previews.
        let desk = |dock: &mut dock::Dock, mb: &mut menubar::MenuBar| {
            let mut d = base.pm.clone();
            stamp(&mut d, mb.snapshot(&env), 0, 0);
            let (x, y) = (dock.surf.x, dock.surf.y);
            stamp(&mut d, dock.snapshot(&env, None), x, y);
            d
        };
        let mut d = desk(&mut dock, &mut mb);
        let mut sp = spotlight::Spotlight::new(&env, &Default::default());
        let (x, y) = (sp.surf.x, sp.surf.y);
        stamp(&mut d, sp.snapshot(&env, "ca"), x, y);
        save(&d, &format!("search_{tag}"));
        save(sp.snapshot(&env, "125000 * 12%"), &format!("search_sum_{tag}"));
        save(sp.snapshot(&env, "100 usd to idr"), &format!("search_money_{tag}"));
        save(sp.snapshot(&env, "clip"), &format!("search_clip_{tag}"));

        let mut d = desk(&mut dock, &mut mb);
        let mut nt = notify::Notifications::new(&env);
        let shots = nt.demo(&env, sample_notes());
        stamp(&mut d, shots[0].0, shots[0].1, shots[0].2);
        save(&d, &format!("banners_{tag}"));
        let mut d = desk(&mut dock, &mut mb);
        stamp(&mut d, shots[1].0, shots[1].1, shots[1].2);
        save(&d, &format!("notification_center_{tag}"));

        let mut d = desk(&mut dock, &mut mb);
        let icon = (appicons::for_process("windowsterminal.exe").unwrap(), Some(browser::badge("Work", None)));
        let at = (mon.right / 2, mon.bottom - (100.0 * s) as i32);
        let p = preview::Preview::snapshot(&env, "Terminal – Work", icon, &["Release notes – Work", "Mail (3)"], at);
        stamp(&mut d, &p.surf.cv.pm, p.surf.x, p.surf.y);
        save(&d, &format!("preview_{tag}"));

        // Menu bar panels and the volume indicator.
        for (kind, name) in [(panel::Kind::Sound, "sound"), (panel::Kind::Tray, "background")] {
            let mut d = desk(&mut dock, &mut mb);
            let mut p = panel::Panel::new(&env, kind, ((W - if kind == panel::Kind::Sound { 268.0 } else { 370.0 }) * s) as i32);
            let pm = p.snapshot(&env, sample_background()).clone();
            stamp(&mut d, &pm, p.surf.x, p.surf.y);
            let mut o = osd::Osd::new(&env);
            let (x, y) = (o.surf.x, o.surf.y);
            stamp(&mut d, o.snapshot(&env, 0.55), x, y);
            save(&d, &format!("panel_{name}_{tag}"));
        }

        // Windows
        {
            let icon = |n: &str| appicons::for_process(n).unwrap_or_else(|| appicons::letter("A"));
            let open = |title: &str, exe: &str, l: i32, t: i32, w: i32, h: i32| {
                let px = |v: i32| (v as f32 * s) as i32;
                mission::Open { hwnd: HWND::default(), title: title.into(), icon: icon(exe), badge: None, frame: RECT { left: px(l), top: px(t), right: px(l + w), bottom: px(t + h) } }
            };
            let wins = vec![
                open("Inbox", "outlook.exe", 60, 60, 900, 600),
                open("macwin — Visual Studio Code", "code.exe", 200, 40, 1100, 720),
                open("Downloads", "explorer.exe", 700, 300, 620, 420),
                open("Terminal", "windowsterminal.exe", 40, 420, 640, 360),
            ];
            let mut m = mission::Mission::new(&env, wins, (vec!["Desktop 1".into(), "Work".into()], 0), false);
            let mut back = base.pm.clone();
            stamp(&mut back, m.snapshot(&env), 0, 0);
            save(&back, &format!("mission_{tag}"));
            let apps = [("Edge", "msedge.exe"), ("Visual Studio Code", "code.exe"), ("File Explorer", "explorer.exe"), ("Terminal", "windowsterminal.exe"), ("Settings", "systemsettings.exe")];
            let apps = apps.map(|(n, e)| switcher::Entry { name: n.into(), icon: icon(e), badge: None, wins: vec![] }).into_iter().collect();
            let mut sw = switcher::Switcher::new(&env, apps, true, false);
            let (x, y) = (sw.surf.x, sw.surf.y);
            let mut back = base.pm.clone();
            stamp(&mut back, sw.snapshot(&env), x, y);
            save(&back, &format!("switcher_{tag}"));
        }
        {
            let mut l = look::Look::new(&env);
            let pm = l.snapshot(&env, "C:\\Notes\\todo.md", include_str!("clip.rs"));
            save(pm, &format!("look_{tag}"));
        }
        let mut lp = launchpad::Launchpad::new(&env);
        save(lp.snapshot(), &format!("launchpad_{tag}"));
        save(locpicker::Picker::new(&env).snapshot(&env, "coblong"), &format!("location_{tag}"));
    }
}

/// Made-up album cover.
fn cover() -> std::sync::Arc<Pixmap> {
    let mut cv = Canvas::new(128.0, 128.0, 1.0);
    cv.rrect_vgrad(0.0, 0.0, 128.0, 128.0, 0.0, Rgba::rgb(255, 190, 92), Rgba::rgb(214, 72, 98));
    cv.circle(64.0, 70.0, 30.0, Rgba(255, 240, 210, 235));
    cv.rrect_vgrad(0.0, 84.0, 128.0, 44.0, 0.0, Rgba::rgb(120, 48, 110), Rgba::rgb(52, 24, 72));
    std::sync::Arc::new(cv.pm)
}

fn sample_apps() -> apps::Apps {
    let own = [
        ("File Explorer", "explorer.exe"),
        ("Mail", "olk.exe"),
        ("Photos", "photos.exe"),
        ("Camera", "windowscamera.exe"),
        ("Calendar", "hxcalendarappimm.exe"),
        ("Notepad", "notepad.exe"),
        ("Media Player", "wmplayer.exe"),
        ("Microsoft Store", "winstore.app.exe"),
        ("Paint", "mspaint.exe"),
        ("Clock", "time.exe"),
        ("Calculator", "calculatorapp.exe"),
        ("Terminal", "windowsterminal.exe"),
        ("Task Manager", "taskmgr.exe"),
        ("Settings", "systemsettings.exe"),
    ];
    let others = "Atlas,Beacon,Canvas,Drift,Ember,Fjord,Grove,Harbor,Iris,Juniper,Kite,Lumen,Meadow,Nimbus,Orbit,Prism,Quill,Ripple,Summit,Tidal,Umbra,Vector,Willow,Zephyr";
    let app = |n: &str, icon| apps::AppInfo { name: n.into(), id: n.into(), target: None, system: false, icon };
    let a = apps::Apps::default();
    a.set(
        own.iter().map(|(n, p)| app(n, appicons::for_process(p))).chain(others.split(',').map(|n| app(n, Some(appicons::letter(n))))).collect(),
    );
    a
}

fn sample_background() -> Vec<tray::Item> {
    [("Cloud Sync", "Everything is up to date"), ("Chat", "2 unread messages"), ("Password Manager", ""), ("Graphics Control Panel", "Graphics Control Panel"), ("Backup", "Last backup: today, 08:12 · 41 GB")]
        .map(|(n, t)| tray::demo(n, t, Some(appicons::letter(n))))
        .to_vec()
}

fn sample_notes() -> Vec<notify::Note> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + 11_644_473_600;
    let n = |id, app: &str, exe: &str, title: &str, body: &str, ago: i64| notify::Note {
        id,
        app: app.into(),
        aumid: String::new(),
        title: title.into(),
        body: body.into(),
        icon: appicons::for_process(exe),
        time: now - ago * 60,
    };
    vec![
        n(2, "Mail", "olk.exe", "Weekly report", "The numbers for this week are in. Have a look before the meeting at two, please.", 0),
        n(1, "Calendar", "hxcalendarappimm.exe", "Design review", "Starts in 15 minutes", 1),
        n(3, "Photos", "photos.exe", "New memory", "A weekend in the mountains", 48),
        n(4, "Microsoft Store", "winstore.app.exe", "Updates installed", "3 apps were updated", 190),
    ]
}

/// A minute of made-up activity.
fn sample_load() -> crate::meter::Load {
    use crate::meter::{Sample, PAST};
    let at = |i: usize| {
        let t = i as f32 / 6.0;
        Sample {
            cpu: 0.3 + 0.14 * (t * 1.7).sin() + 0.1 * (t * 4.1).sin(),
            ram: 0.56 + 0.02 * (t * 0.6).sin(),
            down: (1.6 + 1.3 * (t * 0.9).sin()).max(0.02) * 1048576.0,
            up: (0.3 + 0.25 * (t * 1.9).cos()).max(0.01) * 1048576.0,
        }
    };
    let past: std::collections::VecDeque<Sample> = (0..PAST).map(at).collect();
    crate::meter::Load { now: past[PAST - 1], ram_used: 9.3, ram_total: 16.0, disk_free: 212.0, disk_total: 476.0, past }
}
