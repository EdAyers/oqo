//! The window: winit event loop + wgpu surface. Turns window key events into
//! `oqo_io` keys stamped on the host clock (at arrival), draws whatever scene
//! the app gives it, and applies the app's wish to capture the trackpad
//! (hide + decouple the cursor). Raw winit/wgpu types stop here.

use crate::cursor;
use crate::keys::key_from_winit;
use crate::{clock, haptic};
use oqo_gfx::Renderer;
use oqo_gfx::scene::Scene;
use oqo_io::{ClickEvent, InputEvent, Key, KeyEvent};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::PhysicalKey;
use winit::platform::macos::WindowExtMacOS;
use winit::window::{Window as WinitWindow, WindowId};

/// What the window needs from the app, once per frame.
pub trait Frontend {
    /// The scene to draw; `t` is seconds since the window opened.
    fn scene(&mut self, t: f32) -> Scene;
    /// Should the trackpad belong to oqo right now (cursor hidden and
    /// decoupled)? Applied only while the window has focus.
    fn wants_capture(&self) -> bool;
    /// Quit (cmd-q handled by the session)?
    fn quit_requested(&self) -> bool {
        false
    }
    /// A trackpad haptic tick is wanted (polled each frame; edge rate-limits).
    fn haptic_tick(&mut self) -> bool {
        false
    }
}

pub struct WindowConfig {
    pub title: String,
    /// Windowed (default) or simple fullscreen (no Space transition).
    pub windowed: bool,
    /// Close by itself after this many seconds (`--secs`).
    pub secs: Option<f64>,
    /// `--kiosk`: hide the Dock/menu bar, block cmd-tab and gesture events while focused.
    pub kiosk: bool,
}

enum UserEvent {
    Key(Key, bool),
    Click(bool),
}

/// Pushes synthetic keys through the real window-event path (self-test).
#[derive(Clone)]
pub struct Injector(EventLoopProxy<UserEvent>);

impl Injector {
    pub fn key(&self, key: Key, down: bool) {
        let _ = self.0.send_event(UserEvent::Key(key, down));
    }

    /// A synthetic trackpad click through the same path as the real button.
    pub fn click(&self, down: bool) {
        let _ = self.0.send_event(UserEvent::Click(down));
    }
}

#[derive(Default, Debug)]
pub struct WindowStats {
    /// Render frame intervals, ms.
    pub frame_ms: Vec<f64>,
}

pub struct Window {
    ev: EventLoop<UserEvent>,
}

impl Window {
    pub fn new() -> Result<Self, String> {
        let ev = EventLoop::<UserEvent>::with_user_event()
            .build()
            .map_err(|e| e.to_string())?;
        ev.set_control_flow(ControlFlow::Poll);
        Ok(Self { ev })
    }

    pub fn injector(&self) -> Injector {
        Injector(self.ev.create_proxy())
    }

    /// Runs until closed, `secs` elapse, or the frontend asks to quit. Always
    /// gives the cursor back on the way out (also on panic and cmd-q).
    pub fn run(
        self,
        cfg: WindowConfig,
        tx: Sender<InputEvent>,
        frontend: &mut dyn Frontend,
    ) -> Result<WindowStats, String> {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            cursor::set_decoupled(false);
            crate::kiosk::release();
            prev(i)
        }));
        let kiosk = cfg.kiosk.then(crate::kiosk::Kiosk::start);
        let mut app = App {
            kiosk,
            cfg,
            tx,
            frontend,
            gfx: None,
            start: Instant::now(),
            last_frame: Instant::now(),
            held: Vec::new(),
            click_down: false,
            focused: true,
            captured: false,
            last_tick: Instant::now(),
            stats: WindowStats::default(),
        };
        let r = self.ev.run_app(&mut app);
        cursor::set_decoupled(false);
        if let Some(k) = app.kiosk.as_mut() {
            k.release();
        }
        r.map_err(|e| e.to_string())?;
        Ok(app.stats)
    }
}

struct Gfx {
    window: Arc<WinitWindow>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    r: Renderer,
}

struct App<'a> {
    kiosk: Option<crate::kiosk::Kiosk>,
    cfg: WindowConfig,
    tx: Sender<InputEvent>,
    frontend: &'a mut dyn Frontend,
    gfx: Option<Gfx>,
    start: Instant,
    last_frame: Instant,
    held: Vec<Key>,
    /// The click is down (we sent the press; the release must follow whatever happens).
    click_down: bool,
    focused: bool,
    captured: bool,
    last_tick: Instant,
    stats: WindowStats,
}

impl App<'_> {
    fn send_key(&mut self, key: Key, down: bool) {
        // stamped on arrival, host clock
        let t = clock::now();
        if key.is_reserved() {
            return; // Caps Lock / F13: Ed's remap, never ours
        }
        self.held.retain(|&k| k != key);
        if down {
            self.held.push(key);
        }
        let _ = self.tx.send(InputEvent::Key(KeyEvent { t, key, down }));
    }

    /// The trackpad click, only while oqo owns the trackpad (cursor decoupled): otherwise it
    /// is an ordinary click for the system (`forced`: the self-test's, which may run unfocused).
    /// A release is always passed on after a press.
    fn send_click(&mut self, down: bool, forced: bool) {
        if down == self.click_down || (down && !self.captured && !forced) {
            return;
        }
        self.click_down = down;
        let t = clock::now();
        let _ = self.tx.send(InputEvent::Click(ClickEvent { t, down }));
    }

    /// Put the (frozen) cursor inside the window. With the cursor decoupled it stays where it
    /// was; if that was over another window, a click would activate that window and send oqo
    /// to the background.
    fn park_cursor(&self) {
        let Some(g) = &self.gfx else { return };
        let (Ok(pos), sz) = (g.window.inner_position(), g.window.inner_size()) else {
            return;
        };
        let k = g.window.scale_factor();
        let cx = (pos.x as f64 + sz.width as f64 / 2.0) / k;
        let cy = (pos.y as f64 + sz.height as f64 / 2.0) / k;
        cursor::warp(cx, cy);
    }

    /// Cursor follows `wants_capture && focused`.
    fn sync_capture(&mut self) {
        let want = self.frontend.wants_capture() && self.focused;
        if want == self.captured {
            return;
        }
        self.captured = want;
        if want {
            self.park_cursor();
        } else if self.click_down {
            self.send_click(false, false);
        }
        if let Some(g) = &self.gfx {
            g.window.set_cursor_visible(!want);
        }
        let r = cursor::set_decoupled(want);
        if r != 0 {
            eprintln!("CGAssociateMouseAndMouseCursorPosition -> {r}");
        }
    }

    fn redraw(&mut self) {
        let t = self.start.elapsed().as_secs_f32();
        if self.frontend.haptic_tick() && self.last_tick.elapsed().as_millis() > 40 {
            self.last_tick = Instant::now();
            haptic::tick();
        }
        let scene = self.frontend.scene(t);
        let Some(g) = self.gfx.as_mut() else { return };
        let frame = match g.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                g.surface.configure(g.r.device(), &g.config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        g.r.render(&scene, t, &view);
        g.window.pre_present_notify();
        frame.present();
        self.stats
            .frame_ms
            .push(self.last_frame.elapsed().as_secs_f64() * 1e3);
        self.last_frame = Instant::now();
    }
}

impl ApplicationHandler<UserEvent> for App<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let mut attrs = WinitWindow::default_attributes().with_title(self.cfg.title.clone());
        if self.cfg.windowed {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1280, 800));
        } else {
            attrs = attrs.with_decorations(false);
        }
        let window = Arc::new(el.create_window(attrs).unwrap());
        if !self.cfg.windowed {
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
        self.sync_capture();
        if let Some(k) = self.kiosk.as_mut() {
            k.set_focused(self.focused);
        }
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Key(k, down) => self.send_key(k, down),
            UserEvent::Click(down) => self.send_click(down, true),
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(f) => {
                self.focused = f;
                if !f {
                    // don't leave notes hanging
                    for k in std::mem::take(&mut self.held) {
                        self.send_key(k, false);
                    }
                    self.send_click(false, false);
                }
                self.sync_capture();
                if let Some(k) = self.kiosk.as_mut() {
                    k.set_focused(f);
                }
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
                if matches!(event.physical_key, PhysicalKey::Unidentified(_)) {
                    return;
                }
                let key = key_from_winit(event.physical_key);
                self.send_key(key, event.state == ElementState::Pressed);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.send_click(state == ElementState::Pressed, false),
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(s) = self.cfg.secs
            && self.start.elapsed().as_secs_f64() > s
        {
            el.exit();
        }
        if self.frontend.quit_requested() {
            el.exit();
        }
        self.sync_capture();
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }

    /// Also runs when the system menu's Quit (cmd-q) terminates the app.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        cursor::set_decoupled(false);
        if let Some(k) = self.kiosk.as_mut() {
            k.release();
        }
    }
}
