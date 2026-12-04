//! lab-gesture CLI. Throwaway prototype; decisions live in plans/gesture-lab.md.
//!
//!   just try gesture                       fullscreen instrument (Esc quits)
//!   just try gesture --secs 20 --windowed  short windowed run
//!   flags: --haptics (detent ticks), --buffer 64, --vol 0.5, --pressure-scale 120, --no-touch, --no-log, --selftest
//!   just try gesture replay <log.jsonl> [--wav out.wav] [--png-dir dir] [--png-every 0.5]
//!   just try gesture synth <out.jsonl>     write the deterministic demo session
//!   just try gesture unlock                re-couple the cursor (panic button)
//!   just try gesture gestures              show trackpad system-gesture settings (read-only)

use lab_audio::clock;
use lab_gesture::edge::{cursor, keys::key_from_winit};
use lab_gesture::live::{self, Audio, Latency, Shared};
use lab_gesture::session::Session;
use lab_gesture::ui::{self, Hud};
use lab_gesture::{demo, frames, replay};
use lab_gfx_wgpu::Renderer;
use oqo_io::{InputEvent, Key, KeyEvent, LogWriter, Nanos};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::PhysicalKey;
use winit::platform::macos::WindowExtMacOS;
use winit::window::{Window, WindowId};

// The audio callback runs under assert_no_alloc: allocating there aborts.
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

struct Args(Vec<String>);

impl Args {
    fn flag(&mut self, name: &str) -> bool {
        let n = self.0.len();
        self.0.retain(|a| a != name);
        self.0.len() != n
    }
    fn opt<T: std::str::FromStr>(&mut self, name: &str) -> Option<T> {
        let i = self.0.iter().position(|a| a == name)?;
        self.0.remove(i);
        if i < self.0.len() {
            self.0.remove(i).parse().ok()
        } else {
            None
        }
    }
}

fn main() {
    let mut a = Args(std::env::args().skip(1).collect());
    let cmd = match a.0.first().map(String::as_str) {
        Some("replay" | "synth" | "gestures" | "unlock" | "play") => a.0.remove(0),
        _ => "play".to_string(),
    };
    let r = match cmd.as_str() {
        "replay" => cmd_replay(&mut a),
        "synth" => cmd_synth(&mut a),
        "gestures" => cmd_gestures(),
        "unlock" => {
            // Panic button: re-couple the cursor if a crashed run left it detached.
            cursor::set_decoupled(false);
            println!("cursor re-associated with the trackpad");
            Ok(())
        }
        _ => cmd_play(&mut a),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn cmd_synth(a: &mut Args) -> Result<(), String> {
    let out = a.0.first().ok_or("usage: synth <out.jsonl>")?;
    std::fs::write(out, demo::to_jsonl(&demo::events())).map_err(|e| e.to_string())?;
    println!("wrote {out}");
    Ok(())
}

fn cmd_gestures() -> Result<(), String> {
    println!("System trackpad gesture settings (com.apple.AppleMultitouchTrackpad), read-only.");
    println!(
        "2 = enabled for that gesture family; 0 = off. Changing them is up to you (see plans/gesture-lab.md)."
    );
    let keys = [
        "TrackpadThreeFingerHorizSwipeGesture",
        "TrackpadThreeFingerVertSwipeGesture",
        "TrackpadFourFingerHorizSwipeGesture",
        "TrackpadFourFingerVertSwipeGesture",
        "TrackpadFourFingerPinchGesture",
        "TrackpadFiveFingerPinchGesture",
        "TrackpadTwoFingerFromRightEdgeSwipeGesture",
        "TrackpadPinch",
        "TrackpadRotate",
        "TrackpadThreeFingerDrag",
        "ForceSuppressed",
    ];
    for k in keys {
        let o = std::process::Command::new("defaults")
            .args(["read", "com.apple.AppleMultitouchTrackpad", k])
            .output()
            .map_err(|e| e.to_string())?;
        println!("  {k:<46} {}", String::from_utf8_lossy(&o.stdout).trim());
    }
    Ok(())
}

fn cmd_replay(a: &mut Args) -> Result<(), String> {
    let wav: Option<PathBuf> = a.opt("--wav");
    let png_dir: Option<PathBuf> = a.opt("--png-dir");
    let every: f64 = a.opt("--png-every").unwrap_or(0.5);
    let scale: f32 = a.opt("--pressure-scale").unwrap_or(DEFAULT_PRESSURE_SCALE);
    let size: String = a.opt("--size").unwrap_or_else(|| "1920x1080".into());
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("bad --size")?;
    let log =
        a.0.first()
            .ok_or("usage: replay <log.jsonl> [--wav f] [--png-dir d]")?;
    let events = lab_input::load_log(std::path::Path::new(log)).map_err(|e| e.to_string())?;
    let rp = replay::run(&events, replay::SAMPLE_RATE, scale, 256);
    let st = lab_audio::offline::stats(&rp.samples);
    println!(
        "{} events -> {:.2}s audio: peak {:.3} rms {:.4} nan {} denormal {}",
        events.len(),
        rp.samples.len() as f64 / rp.sr as f64,
        st.peak,
        st.rms,
        st.nan,
        st.denormal
    );
    let on = lab_audio::offline::onsets(&rp.samples, rp.sr, 0.01, 0.05);
    println!(
        "note onsets (s): {:?}",
        on.iter()
            .map(|&i| (i as f64 / rp.sr as f64 * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>()
    );
    let m = &rp.session.mapper;
    println!(
        "final values {:?}  variant {:?}  max raw pressure {:.1}",
        m.values().map(|v| (v * 1000.0).round() / 1000.0),
        m.variant,
        m.raw_pressure_max
    );
    if let Some(p) = wav {
        lab_audio::offline::write_wav(&p, &rp.samples, rp.sr).map_err(|e| e.to_string())?;
        println!("wrote {}", p.display());
    }
    if let Some(d) = png_dir {
        let fr =
            frames::render_frames(&events, scale, &d, every, (w, h)).map_err(|e| e.to_string())?;
        println!("wrote {} frames to {}", fr.len(), d.display());
    }
    Ok(())
}

/// Raw-pressure value that counts as "full" for pressure axes until calibrated.
const DEFAULT_PRESSURE_SCALE: f32 = 120.0;

// ---------------------------------------------------------------- live app

enum UserEvent {
    FakeKey(Key, bool),
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    r: Renderer,
}

struct App {
    gfx: Option<Gfx>,
    windowed: bool,
    secs: Option<f64>,
    start: Instant,
    tx: Sender<InputEvent>,
    shared: Arc<Shared>,
    audio: Audio,
    lat: Latency,
    held: Vec<Key>,
    buffer: u32,
    device_line: String,
    frame_dt: Vec<f64>,
    last_frame: Instant,
    haptics: bool,
    last_detent: u64,
    last_tick: Instant,
    cursor_guard: Option<cursor::CursorGuard>,
}

impl App {
    fn send_key(&mut self, key: Key, down: bool) {
        // Stamped on arrival in the handler, on the host clock.
        let t = clock::now_ns();
        if key.is_reserved() {
            return; // Caps Lock / F13: Ed's remap, never ours
        }
        self.held.retain(|&k| k != key);
        if down {
            self.held.push(key);
        }
        let _ = self.tx.send(InputEvent::Key(KeyEvent {
            t: Nanos(t),
            key,
            down,
        }));
    }

    fn grab(&mut self, on: bool) {
        if let Some(g) = &self.gfx {
            g.window.set_cursor_visible(!on);
        }
        let r = cursor::set_decoupled(on);
        if r != 0 {
            eprintln!("CGAssociateMouseAndMouseCursorPosition -> {r}");
        }
        self.cursor_guard = on.then_some(cursor::CursorGuard);
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let mut attrs = Window::default_attributes().with_title("oqo gesture lab");
        if self.windowed {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1280, 800));
        } else {
            attrs = attrs.with_decorations(false);
        }
        let window = Arc::new(el.create_window(attrs).unwrap());
        if !self.windowed {
            // No Space transition (native fullscreen would add a swipe-able Space).
            window.set_simple_fullscreen(true);
        }
        window.focus_window();
        let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = inst.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .unwrap();
        let (d, q) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .unwrap();
        let caps = surface.get_capabilities(&adapter);
        let format = *caps
            .formats
            .iter()
            .find(|f| !f.is_srgb())
            .unwrap_or(&caps.formats[0]);
        let sz = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: sz.width.max(1),
            height: sz.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&d, &config);
        let r = Renderer::new(d, q, format, config.width, config.height);
        self.gfx = Some(Gfx {
            window,
            surface,
            config,
            r,
        });
        self.grab(true);
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, ev: UserEvent) {
        let UserEvent::FakeKey(k, down) = ev;
        self.send_key(k, down);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(f) => {
                if !f {
                    // Don't leave notes hanging, and give the cursor back.
                    for k in std::mem::take(&mut self.held) {
                        self.send_key(k, false);
                    }
                }
                self.grab(f);
            }
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                if let Some(g) = self.gfx.as_mut() {
                    g.config.width = s.width;
                    g.config.height = s.height;
                    g.surface.configure(g.r.device(), &g.config);
                    g.r.resize(s.width, s.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if !event.repeat => {
                let key = key_from_winit(event.physical_key);
                let down = event.state == ElementState::Pressed;
                if down && key == Key::Escape {
                    el.exit();
                    return;
                }
                if matches!(event.physical_key, PhysicalKey::Unidentified(_)) {
                    return;
                }
                self.send_key(key, down);
            }
            WindowEvent::RedrawRequested => self.redraw(el),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(s) = self.secs
            && self.start.elapsed().as_secs_f64() > s
        {
            el.exit();
        }
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }
}

impl App {
    fn redraw(&mut self, _el: &ActiveEventLoop) {
        self.lat.drain(&mut self.audio.probes);
        let sr = self.audio.sample_rate;
        let session: Session = self.shared.session.lock().unwrap().clone();
        let key_ms = self.lat.recent_key_ours_ms(sr);
        let hud = Hud {
            lines: vec![
                format!(
                    "key->samples {}  touch frames {}  keys {}",
                    key_ms.map_or("--".to_string(), |m| format!("{m:.2}ms")),
                    session.n_touch_frames,
                    session.n_keys
                ),
                self.device_line.clone(),
            ],
        };
        if self.haptics && session.detents != self.last_detent {
            self.last_detent = session.detents;
            // at most ~25 ticks/s, or it turns into a buzz
            if self.last_tick.elapsed() > Duration::from_millis(40) {
                self.last_tick = Instant::now();
                lab_gesture::edge::haptic::tick();
            }
        }
        let t = self.start.elapsed().as_secs_f32();
        let Some(g) = self.gfx.as_mut() else { return };
        let frame = match g.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                g.surface.configure(g.r.device(), &g.config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        g.r.render(&ui::build(&session, t, &hud), t, &view);
        g.window.pre_present_notify();
        frame.present();
        self.frame_dt
            .push(self.last_frame.elapsed().as_secs_f64() * 1e3);
        self.last_frame = Instant::now();
    }
}

fn cmd_play(a: &mut Args) -> Result<(), String> {
    let windowed = a.flag("--windowed");
    let secs: Option<f64> = a.opt("--secs");
    let buffer: u32 = a.opt("--buffer").unwrap_or(64);
    let vol: f32 = a.opt("--vol").unwrap_or(0.5);
    let scale: f32 = a.opt("--pressure-scale").unwrap_or(DEFAULT_PRESSURE_SCALE);
    let no_touch = a.flag("--no-touch");
    let no_log = a.flag("--no-log");
    let selftest = a.flag("--selftest");
    let haptics = a.flag("--haptics");
    if let Some(i) = lab_audio::device::default_output()
        && i.transport.is_some_and(|t| t.is_bluetooth())
    {
        eprintln!("warning: Bluetooth output adds ~150ms+ latency; use built-in or wired");
    }

    let (audio, ring_tx) = live::start_audio(buffer, vol)?;
    let device_line = format!(
        "{} {}Hz buf {}",
        audio.device_name, audio.sample_rate, buffer
    );
    let shared = Arc::new(Shared {
        session: Mutex::new(Session::new(scale)),
        stats: Mutex::new(Default::default()),
        stop: Default::default(),
    });
    let (tx, rx) = channel::<InputEvent>();

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let log_path = format!("scratch/gesture-{stamp}.jsonl");
    let log = if no_log {
        None
    } else {
        std::fs::create_dir_all("scratch").map_err(|e| e.to_string())?;
        let f = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
        Some(LogWriter::new(std::io::BufWriter::new(f)).map_err(|e| e.to_string())?)
    };
    let control = live::spawn_control(rx, ring_tx, shared.clone(), log);

    if !no_touch {
        // Raw pressure goes in the log; the mapper scales it (so logs stay replayable at any scale).
        match lab_input::edge::touch::start(tx.clone(), 1.0) {
            Ok(d) => println!("multitouch: {d:?}"),
            Err(e) => eprintln!("multitouch unavailable: {e}"),
        }
    }

    let ev = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    ev.set_control_flow(ControlFlow::Poll);
    if selftest {
        spawn_selftest(ev.create_proxy(), tx.clone(), secs.unwrap_or(10.0));
    }
    let mut app = App {
        gfx: None,
        windowed,
        secs,
        start: Instant::now(),
        tx: tx.clone(),
        shared: shared.clone(),
        audio,
        lat: Latency::default(),
        held: vec![],
        buffer,
        device_line,
        frame_dt: vec![],
        last_frame: Instant::now(),
        haptics,
        last_detent: 0,
        last_tick: Instant::now(),
        cursor_guard: None,
    };
    // Safety net: never leave the cursor decoupled, even on panic.
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        cursor::set_decoupled(false);
        prev(i)
    }));
    let res = ev.run_app(&mut app);
    cursor::set_decoupled(false);
    drop(app.cursor_guard.take());

    // wrap up
    std::thread::sleep(Duration::from_millis(100));
    shared.stop.store(true, Ordering::Relaxed);
    let _ = control.join();
    app.lat.drain(&mut app.audio.probes);
    let stats = shared.stats.lock().unwrap();
    let mut rep = live::report(
        &app.lat,
        &stats,
        app.audio.sample_rate,
        &app.audio.device_name,
    );
    let sess = shared.session.lock().unwrap();
    rep += &format!(
        "\nframe interval (render): n={} p50 {:.2} p99 {:.2} ms\n",
        app.frame_dt.len(),
        lab_audio::report::pct(&mut app.frame_dt.clone(), 0.5),
        lab_audio::report::pct(&mut app.frame_dt.clone(), 0.99)
    );
    rep += &format!(
        "max raw pressure seen: {:.1}   touch frames {}   keys {}\n",
        sess.mapper.raw_pressure_max, sess.n_touch_frames, sess.n_keys
    );
    if !sess.rollover.results.is_empty() {
        rep += "\nrollover report:\n";
        rep += &sess.rollover.report();
    }
    if selftest {
        rep += "\nSELFTEST: keys are synthetic window-handler events and touch frames are synthetic\n(stamped at injection), so these numbers cover the software path only.\n";
    }
    println!("{rep}");
    if !no_log {
        let rp = format!("scratch/gesture-{stamp}.report.txt");
        let _ = std::fs::write(&rp, &rep);
        println!(
            "log: {log_path}\nreport: {rp}\nreplay: just try gesture replay {log_path} --wav scratch/gesture.wav --png-dir scratch/gesture-frames"
        );
    }
    let _ = app.buffer;
    res.map_err(|e| e.to_string())
}

/// Synthetic key presses (through the window event path) and touch frames (through
/// the touch channel) so the software path can be measured without hands.
fn spawn_selftest(proxy: EventLoopProxy<UserEvent>, tx: Sender<InputEvent>, secs: f64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        let t_end = Instant::now() + Duration::from_secs_f64((secs - 1.5).max(1.0));
        let keys = [Key::A, Key::D, Key::G, Key::K];
        let mut i = 0usize;
        let mut seed = 12345u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let mut phase_y = 0.0f32;
        let mut next_key = Instant::now();
        let mut key_up_at: Option<(Instant, Key)> = None;
        while Instant::now() < t_end {
            let now = Instant::now();
            if now >= next_key {
                let k = keys[i % keys.len()];
                i += 1;
                let _ = proxy.send_event(UserEvent::FakeKey(k, true));
                key_up_at = Some((now + Duration::from_millis(120), k));
                next_key = now + Duration::from_millis(250 + (rnd() * 150.0) as u64);
            }
            if let Some((at, k)) = key_up_at
                && now >= at
            {
                let _ = proxy.send_event(UserEvent::FakeKey(k, false));
                key_up_at = None;
            }
            // one synthetic finger sliding on strip 0 at ~125 Hz
            phase_y = (phase_y + 0.004) % 1.0;
            let y = 0.2 + 0.6 * (phase_y * std::f32::consts::TAU).sin().abs();
            let touches = vec![demo::finger(
                live::SYNTHETIC_ID,
                oqo_io::TouchPhase::Touching,
                0.1,
                y,
                10.0,
            )];
            let _ = tx.send(InputEvent::Touch(oqo_io::TouchFrame {
                t: clock::now_ns().into_nanos(),
                touches,
            }));
            std::thread::sleep(Duration::from_micros(8000));
        }
        let _ = tx.send(InputEvent::Touch(oqo_io::TouchFrame {
            t: clock::now_ns().into_nanos(),
            touches: vec![],
        }));
    });
}

trait IntoNanos {
    fn into_nanos(self) -> Nanos;
}
impl IntoNanos for u64 {
    fn into_nanos(self) -> Nanos {
        Nanos(self)
    }
}
