//! ZapFaster Wear OS UI in Rust (egui), rebuilt from the official WhatsApp
//! Wear interface: exact dark palette, pill rows, pill bubbles, clock header
//! and the two circular mic/keyboard controls.
//!
//! Vector icons were converted from the official drawables into `icons.rs`.

mod icons;

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use egui_wgpu::{winit::Painter, RendererOptions};
use egui_winit::{winit, State};
use serde_json::Value;
use winit::event::Event::*;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::android::activity::AndroidApp;

// Official WhatsApp dark palette (extracted from the Wear APK resources).
const BLACK: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
const SURFACE: Color32 = Color32::from_rgb(0x20, 0x2C, 0x33);
const BUBBLE_OUT: Color32 = Color32::from_rgb(0x14, 0x4D, 0x37);
const TEXT: Color32 = Color32::from_rgb(0xEC, 0xE5, 0xDD);
const DIM: Color32 = Color32::from_rgb(0x86, 0x96, 0xA0);
const GREEN: Color32 = Color32::from_rgb(0x00, 0xA8, 0x84);
const BUTTON_GREEN: Color32 = Color32::from_rgb(0x1D, 0xAA, 0x61);
const BLUE: Color32 = Color32::from_rgb(0x53, 0xBD, 0xEB);

#[derive(Clone)]
enum Screen {
    Pairing,
    Chats,
    Conversation(String),
}

struct AppState {
    screen: Screen,
    chats: Vec<Value>,
    messages: Vec<Value>,
    qr: String,
    clock: String,
    incoming: Vec<egui::Pos2>,
}

impl AppState {
    fn new() -> Self {
        Self {
            screen: Screen::Chats,
            chats: Vec::new(),
            messages: Vec::new(),
            qr: String::new(),
            clock: String::new(),
            incoming: Vec::new(),
        }
    }

    fn refresh(&mut self) {
        self.clock = chrono::Local::now().format("%H:%M").to_string();
        if let Ok(snap) = serde_json::from_str::<Value>(&zapfaster_core::ui_snapshot()) {
            self.qr = snap
                .get("qr")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            match snap.get("state").and_then(|v| v.as_str()).unwrap_or("") {
                "unlinked" => self.screen = Screen::Pairing,
                "logged_out" => self.screen = Screen::Pairing,
                _ => {}
            }
        }
        if let Ok(chats) = serde_json::from_str::<Vec<Value>>(&zapfaster_core::ui_chats()) {
            self.chats = chats;
        }
        if let Screen::Conversation(chat) = &self.screen {
            if let Ok(msgs) = serde_json::from_str::<Vec<Value>>(&zapfaster_core::ui_messages(chat))
            {
                self.messages = msgs;
            }
        }
    }
}

fn fill_round(p: &egui::Painter, rect: Rect, radius: f32, color: Color32) {
    p.add(Shape::Rect(egui::epaint::RectShape {
        rect,
        rounding: CornerRadius::same(radius as u8),
        fill: color,
        stroke: Stroke::NONE,
    }));
}

fn draw_icon(p: &egui::Painter, polys: &[icons::Poly], rect: Rect, color: Color32) {
    let sx = rect.width() / 24.0;
    let sy = rect.height() / 24.0;
    for poly in polys {
        let points: Vec<Pos2> = poly
            .points
            .iter()
            .map(|(x, y)| Pos2::new(rect.left() + x * sx, rect.top() + y * sy))
            .collect();
        if points.len() >= 3 {
            p.add(Shape::Path(egui::epaint::PathShape {
                points,
                closed: poly.closed,
                fill: color,
                stroke: Stroke::NONE.into(),
            }));
        }
    }
}

fn draw_clock(p: &egui::Painter, rect: Rect, clock: &str) {
    p.text(
        Pos2::new(rect.center().x, rect.top() + 12.0),
        Align2::CENTER_CENTER,
        clock,
        FontId::proportional(19.0),
        TEXT,
    );
}

fn draw_pairing(ui: &mut egui::Ui, state: &mut AppState) {
    let rect = ui.available_rect_before_wrap();
    let p = ui.painter();
    draw_clock(p, rect, &state.clock);
    p.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 38.0),
        Align2::LEFT_CENTER,
        "WhatsApp",
        FontId::proportional(17.0),
        TEXT,
    );
    let size = 130.0;
    let card = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + 118.0),
        Vec2::splat(size),
    );
    fill_round(p, card, 14.0, Color32::WHITE);
    let rows: Vec<&str> = state.qr.lines().collect();
    let n = rows.len();
    if n > 0 {
        let quiet = 9.0;
        let module = (size - 2.0 * quiet) / n as f32;
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                if ch == '1' {
                    let l = card.left() + quiet + x as f32 * module;
                    let t = card.top() + quiet + y as f32 * module;
                    p.add(Shape::Rect(egui::epaint::RectShape {
                        rect: Rect::from_min_size(Pos2::new(l, t), Vec2::splat(module + 0.4)),
                        rounding: CornerRadius::ZERO,
                        fill: BLACK,
                        stroke: Stroke::NONE,
                    }));
                }
            }
        }
    }
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 26.0),
        Align2::CENTER_CENTER,
        "Escaneie no WhatsApp do celular",
        FontId::proportional(11.0),
        DIM,
    );
}

fn draw_chats(ui: &mut egui::Ui, state: &mut AppState) {
    let rect = ui.available_rect_before_wrap();
    let p = ui.painter();
    draw_clock(p, rect, &state.clock);

    let menu_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 16.0, rect.top() + 28.0),
        Vec2::splat(20.0),
    );
    draw_icon(p, icons::MENU, menu_rect, TEXT);
    p.text(
        Pos2::new(rect.left() + 44.0, rect.top() + 38.0),
        Align2::LEFT_CENTER,
        "WhatsApp",
        FontId::proportional(17.0),
        TEXT,
    );

    let row_h = 48.0;
    let gap = 7.0;
    let mut y = rect.top() + 60.0;
    for (idx, chat) in state.chats.iter().enumerate() {
        if y + row_h > rect.bottom() - 6.0 {
            break;
        }
        let row = Rect::from_min_size(
            Pos2::new(rect.left() + 8.0, y),
            Vec2::new(rect.width() - 16.0, row_h),
        );
        fill_round(p, row, row_h / 2.0, SURFACE);

        let avatar_side = 36.0;
        let avatar = Rect::from_center_size(
            Pos2::new(row.left() + 8.0 + avatar_side / 2.0, row.center().y),
            Vec2::splat(avatar_side),
        );
        p.add(Shape::circle_filled(
            avatar.center(),
            avatar_side / 2.0,
            GREEN,
        ));
        let name = chat.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let initial = name
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        p.text(
            avatar.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(15.0),
            TEXT,
        );

        let tx = avatar.right() + 9.0;
        p.text(
            Pos2::new(tx, row.top() + 17.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(14.0),
            TEXT,
        );
        let last = chat.get("last").and_then(|v| v.as_str()).unwrap_or("");
        p.text(
            Pos2::new(tx, row.top() + 33.0),
            Align2::LEFT_CENTER,
            last,
            FontId::proportional(11.0),
            DIM,
        );
        let time = chat.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
        let time_str = chrono::DateTime::from_timestamp(time, 0)
            .map(|d| d.format("%H:%M").to_string())
            .unwrap_or_default();
        p.text(
            Pos2::new(row.right() - 12.0, row.top() + 17.0),
            Align2::RIGHT_CENTER,
            time_str,
            FontId::proportional(9.5),
            DIM,
        );
        if chat.get("unread").and_then(|v| v.as_i64()).unwrap_or(0) > 0 {
            p.add(Shape::circle_filled(
                Pos2::new(row.right() - 14.0, row.top() + 34.0),
                4.0,
                GREEN,
            ));
        }
        let response = ui.interact(row, egui::Id::new(("chat", idx)), Sense::click());
        if response.clicked() {
            if let Some(id) = chat.get("id").and_then(|v| v.as_str()) {
                state.screen = Screen::Conversation(id.to_string());
                zapfaster_core::ui_mark_read(id);
            }
        }
        y += row_h + gap;
    }
}

fn draw_ticks(p: &egui::Painter, pos: Pos2, status: i64) {
    let color = if status == 3 { BLUE } else { DIM };
    let icon = Rect::from_min_size(Pos2::new(pos.x, pos.y - 6.0), Vec2::splat(10.0));
    draw_icon(p, icons::CHECK, icon, color);
    if status >= 2 {
        let icon2 = Rect::from_min_size(Pos2::new(pos.x + 9.0, pos.y - 6.0), Vec2::splat(10.0));
        draw_icon(p, icons::CHECK, icon2, color);
    }
}

fn draw_conversation(ui: &mut egui::Ui, state: &mut AppState, chat_id: &str) {
    let rect = ui.available_rect_before_wrap();
    let p = ui.painter();
    draw_clock(p, rect, &state.clock);

    let back = Rect::from_min_size(
        Pos2::new(rect.left() + 14.0, rect.top() + 28.0),
        Vec2::splat(36.0),
    );
    p.add(Shape::circle_filled(back.center(), 18.0, SURFACE));
    p.text(
        back.center(),
        Align2::CENTER_CENTER,
        "‹",
        FontId::proportional(26.0),
        TEXT,
    );
    if ui
        .interact(back, egui::Id::new("back"), Sense::click())
        .clicked()
    {
        state.screen = Screen::Chats;
        return;
    }
    let name = state
        .chats
        .iter()
        .find(|c| c.get("id").and_then(|v| v.as_str()) == Some(chat_id))
        .and_then(|c| c.get("name").and_then(|v| v.as_str()))
        .unwrap_or("Conversa");
    p.text(
        Pos2::new(back.right() + 8.0, back.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.0),
        TEXT,
    );

    let controls_y = rect.bottom() - 56.0;
    let list_bottom = controls_y - 4.0;
    let mut y = rect.top() + 76.0;
    let max_msg_w = rect.width() - 56.0;

    for (idx, msg) in state.messages.iter().enumerate() {
        let from_me = msg.get("fromMe").and_then(|v| v.as_bool()).unwrap_or(false);
        let text = msg.get("text").and_then(|v| v.as_str()).unwrap_or("");
        let ts = msg.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
        let status = msg.get("status").and_then(|v| v.as_i64()).unwrap_or(0);
        let time_str = chrono::DateTime::from_timestamp(ts, 0)
            .map(|d| d.format("%H:%M").to_string())
            .unwrap_or_default();
        let char_w = 6.5;
        let lines = ((text.len() as f32 * char_w) / max_msg_w).ceil().max(1.0) as usize;
        let bubble_h = (18.0 + lines as f32 * 16.0).max(34.0);
        if y + bubble_h + 18.0 > list_bottom {
            break;
        }
        let bubble_w = (text.len() as f32 * char_w + 24.0).min(max_msg_w);
        let bx = if from_me {
            rect.right() - 12.0 - bubble_w
        } else {
            rect.left() + 12.0
        };
        let bubble = Rect::from_min_size(Pos2::new(bx, y), Vec2::new(bubble_w, bubble_h));
        fill_round(p, bubble, 10.0, if from_me { BUBBLE_OUT } else { SURFACE });
        p.text(
            Pos2::new(bubble.left() + 12.0, bubble.top() + 11.0),
            Align2::LEFT_TOP,
            text,
            FontId::proportional(12.5),
            TEXT,
        );
        if from_me {
            p.text(
                Pos2::new(bubble.right() - 4.0, bubble.bottom() + 9.0),
                Align2::RIGHT_CENTER,
                time_str,
                FontId::proportional(9.0),
                DIM,
            );
            draw_ticks(
                p,
                Pos2::new(bubble.right() - 2.0, bubble.bottom() + 9.0),
                status,
            );
        }
        let resp = ui.interact(bubble, egui::Id::new(("msg", idx)), Sense::click());
        if resp.clicked() && text.starts_with("🎤") {
            if let Some(id) = msg.get("id").and_then(|v| v.as_str()) {
                zapfaster_core::ui_download_audio(id);
            }
        }
        y += bubble_h + 22.0;
    }

    let btn_side = 44.0;
    let gap = 18.0;
    let cx = rect.center().x;
    let mic = Rect::from_center_size(
        Pos2::new(cx - (btn_side + gap) / 2.0, controls_y + btn_side / 2.0),
        Vec2::splat(btn_side),
    );
    let keyboard = Rect::from_center_size(
        Pos2::new(cx + (btn_side + gap) / 2.0, controls_y + btn_side / 2.0),
        Vec2::splat(btn_side),
    );
    p.add(Shape::circle_filled(
        mic.center(),
        btn_side / 2.0,
        BUTTON_GREEN,
    ));
    p.add(Shape::circle_filled(
        keyboard.center(),
        btn_side / 2.0,
        BUTTON_GREEN,
    ));
    draw_icon(p, icons::MICROPHONE, mic.shrink(11.0), Color32::WHITE);
    draw_icon(p, icons::KEYBOARD, keyboard.shrink(11.0), Color32::WHITE);
    let _ = ui.interact(mic, egui::Id::new("mic"), Sense::click());
    let _ = ui.interact(keyboard, egui::Id::new("keyboard"), Sense::click());
}

#[derive(Clone)]
enum Event {
    RequestRedraw,
}

struct Window {
    window: std::sync::Arc<winit::window::Window>,
    state: State,
}

fn run(event_loop: EventLoop<Event>) {
    let ctx = egui::Context::default();
    let proxy = event_loop.create_proxy();
    let repaint_proxy = std::sync::Arc::new(std::sync::Mutex::new(proxy));
    ctx.set_request_repaint_callback(move |_| {
        let _ = repaint_proxy
            .lock()
            .unwrap()
            .send_event(Event::RequestRedraw);
    });
    let mut painter = pollster::block_on(Painter::new(
        ctx.clone(),
        egui_wgpu::WgpuConfiguration::default(),
        false,
        RendererOptions::default(),
    ));
    let mut window: Option<Window> = None;
    let mut app_state = AppState::new();

    #[allow(deprecated)]
    event_loop
        .run(move |event, event_loop| {
            event_loop.set_control_flow(ControlFlow::Wait);
            match (&mut window, event) {
                (None, Resumed) => {
                    let attrs = winit::window::Window::default_attributes()
                        .with_title("ZapFaster")
                        .with_decorations(false);
                    let w = event_loop.create_window(attrs).unwrap();
                    let state =
                        State::new(ctx.clone(), egui::ViewportId::ROOT, &w, None, None, None);
                    pollster::block_on(painter.set_window(egui::ViewportId::ROOT, Some(w.clone())))
                        .ok();
                    window = Some(Window {
                        window: std::sync::Arc::new(w),
                        state,
                    });
                }
                (Some(ref w), Resumed) => {
                    pollster::block_on(
                        painter.set_window(egui::ViewportId::ROOT, Some(w.window.clone())),
                    )
                    .ok();
                }
                (_, Suspended) => {
                    window = None;
                    pollster::block_on(painter.set_window(egui::ViewportId::ROOT, None)).ok();
                }
                (_, UserEvent(Event::RequestRedraw)) => {
                    if let Some(ref w) = window {
                        w.window.request_redraw();
                    }
                }
                (
                    Some(ref mut w),
                    WindowEvent {
                        window_id, event, ..
                    },
                ) if w.window.id() == window_id => {
                    let response = w.state.on_window_event(&w.window, &event);
                    if !matches!(event, winit::event::WindowEvent::RedrawRequested)
                        && response.repaint
                    {
                        w.window.request_redraw();
                    }
                    if !response.consumed {
                        match event {
                            winit::event::WindowEvent::RedrawRequested => {
                                app_state.refresh();
                                let raw_input = w.state.take_egui_input(&w.window);
                                let full_output = ctx.run(raw_input, |ctx| {
                                    egui::CentralPanel::default()
                                        .frame(egui::Frame::none().fill(BLACK))
                                        .show(ctx, |ui| match app_state.screen.clone() {
                                            Screen::Pairing => draw_pairing(ui, &mut app_state),
                                            Screen::Chats => draw_chats(ui, &mut app_state),
                                            Screen::Conversation(id) => {
                                                draw_conversation(ui, &mut app_state, &id)
                                            }
                                        });
                                });
                                w.state
                                    .handle_platform_output(&w.window, full_output.platform_output);
                                painter.paint_and_update_textures(
                                    egui::ViewportId::ROOT,
                                    full_output.pixels_per_point,
                                    [0.0, 0.0, 0.0, 1.0],
                                    &ctx.tessellate(
                                        full_output.shapes,
                                        full_output.pixels_per_point,
                                    ),
                                    &full_output.textures_delta,
                                    vec![],
                                );
                                ctx.request_repaint_after(Duration::from_secs(2));
                            }
                            winit::event::WindowEvent::Resized(size) => {
                                let width = std::num::NonZeroU32::new(size.width)
                                    .unwrap_or(std::num::NonZeroU32::MIN);
                                let height = std::num::NonZeroU32::new(size.height)
                                    .unwrap_or(std::num::NonZeroU32::MIN);
                                painter.on_window_resized(egui::ViewportId::ROOT, width, height);
                            }
                            winit::event::WindowEvent::CloseRequested => event_loop.exit(),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        })
        .unwrap();
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: AndroidApp) {
    std::env::set_var("WGPU_BACKEND", "vulkan");
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let event_loop = EventLoop::with_user_event()
        .with_android_app(app)
        .build()
        .unwrap();
    run(event_loop);
}
