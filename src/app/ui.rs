//! Giao diện cấu hình (egui). Chạy như một tiến trình riêng, đóng cửa sổ là giải phóng RAM.
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Color32, Margin, RichText, Rounding, Stroke};
use kanali_rs::{
    autostart,
    config::{self, Config, State},
    update,
};

#[path = "panorama.rs"]
mod panorama;

const BG: Color32 = Color32::from_rgb(14, 17, 23);
const SIDEBAR: Color32 = Color32::from_rgb(19, 23, 30);
const CARD: Color32 = Color32::from_rgb(24, 29, 37);
const CARD_HOVER: Color32 = Color32::from_rgb(30, 36, 45);
const BORDER: Color32 = Color32::from_rgb(46, 54, 65);
const ACCENT: Color32 = Color32::from_rgb(221, 245, 76);
const DIM: Color32 = Color32::from_rgb(154, 164, 178);
const GOOD: Color32 = Color32::from_rgb(52, 211, 153);
const WARN: Color32 = Color32::from_rgb(251, 191, 36);
const BAD: Color32 = Color32::from_rgb(248, 113, 113);

pub fn run() {
    let Some(_lock) = config::acquire_lock("ui.lock", Duration::from_millis(100)) else {
        return; // giao diện đã mở rồi
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kanali Lite")
            .with_icon(app_icon())
            .with_inner_size([1150.0, 760.0])
            .with_min_inner_size([700.0, 420.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Kanali Lite",
        options,
        Box::new(|cc| {
            setup(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    );
}

fn app_icon() -> std::sync::Arc<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../../assets/kanali-logo.png"))
        .expect("logo")
        .into_rgba8();
    std::sync::Arc::new(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

pub(super) fn setup(ctx: &egui::Context) {
    // Segoe UI keeps native Windows rendering and full Vietnamese coverage.
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("segoe".to_owned(), egui::FontData::from_owned(bytes));
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "segoe".to_owned());
        }
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
            fonts.font_data.insert(
                "segoe-semibold".to_owned(),
                egui::FontData::from_owned(bytes),
            );
            fonts.families.insert(
                egui::FontFamily::Name("segoe-semibold".into()),
                vec!["segoe-semibold".to_owned(), "segoe".to_owned()],
            );
        }
        ctx.set_fonts(fonts);
    }

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(10, 12, 17);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.bg_fill = Color32::from_rgb(32, 38, 47);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(32, 38, 47);
    v.widgets.hovered.bg_fill = CARD_HOVER;
    v.widgets.hovered.weak_bg_fill = CARD_HOVER;
    v.widgets.active.bg_fill = Color32::from_rgb(39, 46, 56);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        w.rounding = Rounding::same(10.0);
    }
    v.selection.bg_fill = ACCENT.gamma_multiply(0.30);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        let semibold = egui::FontFamily::Name("segoe-semibold".into());
        s.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(14.5, semibold.clone()),
        );
        s.text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::new(24.0, semibold));
        s.spacing.interact_size.y = 36.0;
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(15.0, 8.0);
        s.animation_time = 0.16;
    });
}

// ---------- thành phần nhỏ ----------

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(14.0)
        .inner_margin(Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(6.0);
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(3.0, 15.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 1.5, ACCENT);
        ui.label(
            RichText::new(text)
                .strong()
                .size(16.0)
                .color(Color32::WHITE),
        );
    });
    ui.add_space(2.0);
}

fn pill(ui: &mut egui::Ui, color: Color32, text: &str) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.15))
        .rounding(20.0)
        .inner_margin(Margin::symmetric(10.0, 5.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(9.0, 9.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, color);
                ui.label(RichText::new(text).color(color));
            });
        });
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(Color32::BLACK))
            .fill(ACCENT)
            .rounding(8.0),
    )
}

const RGB_PRESETS: [(&str, Color32); 5] = [
    ("FF0000", Color32::from_rgb(255, 0, 0)),
    ("FFFF00", Color32::from_rgb(255, 255, 0)),
    ("00FF00", Color32::from_rgb(0, 255, 0)),
    ("00FFFF", Color32::from_rgb(0, 255, 255)),
    ("0000FF", Color32::from_rgb(0, 0, 255)),
];

fn effect_code(label: &str) -> &'static str {
    match label {
        "Tắt" => "off",
        "Nhịp thở" => "breathing",
        "Cầu vồng" => "rainbow",
        "Chuyển màu" => "cycle",
        "Sóng màu" => "wave",
        "Sao băng" => "comet",
        "Chớp" => "strobe",
        "Cầu vồng thở" => "breathing_rainbow",
        "Sao băng cầu vồng" => "comet_rainbow",
        "Nhấp nháy" => "gpu_wink",
        "Chớp vùng" => "gpu_flash",
        "Màu ngẫu nhiên" => "gpu_random",
        "Trượt sáng" => "gpu_slide",
        "Dải cầu vồng" => "gpu_rainbow",
        "Đèn chạy" => "gpu_marquee",
        "Giọt sáng" => "gpu_drip",
        "Đường quang phổ" => "gpu_path",
        _ => "static",
    }
}

fn lian_lighting_controls(
    ui: &mut egui::Ui,
    effect: &mut String,
    color: &mut usize,
    speed: &mut u8,
    brightness: &mut u8,
) {
    egui::ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(effect.as_str())
        .width(150.0)
        .show_ui(ui, |ui| {
            for name in [
                "Tắt",
                "Tĩnh",
                "Nhịp thở",
                "Cầu vồng",
                "Chuyển màu",
                "Sóng màu",
                "Sao băng",
                "Chớp",
            ] {
                ui.selectable_value(effect, name.into(), name);
            }
        });
    ui.horizontal(|ui| {
        for (i, (_, shade)) in RGB_PRESETS.iter().enumerate() {
            let button = egui::Button::new("")
                .fill(*shade)
                .stroke(Stroke::new(
                    if *color == i { 3.0_f32 } else { 1.0_f32 },
                    if *color == i { Color32::WHITE } else { BORDER },
                ))
                .min_size(vec2(30.0, 28.0));
            if ui.add(button).clicked() {
                *color = i;
            }
        }
    });
    ui.add(egui::Slider::new(brightness, 0..=100).text("Độ sáng"));
    ui.add(egui::Slider::new(speed, 1..=100).text("Tốc độ"));
}

fn lighting_controls(ui: &mut egui::Ui, effect: &mut String, color: &mut usize) {
    egui::ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(effect.as_str())
        .width(150.0)
        .show_ui(ui, |ui| {
            for name in ["Tắt", "Tĩnh", "Nhịp thở", "Cầu vồng"] {
                ui.selectable_value(effect, name.into(), name);
            }
        });
    ui.horizontal(|ui| {
        for (i, (_, shade)) in RGB_PRESETS.iter().enumerate() {
            let button = egui::Button::new("")
                .fill(*shade)
                .stroke(Stroke::new(
                    if *color == i { 3.0_f32 } else { 1.0_f32 },
                    if *color == i { Color32::WHITE } else { BORDER },
                ))
                .min_size(vec2(30.0, 28.0));
            if ui.add(button).clicked() {
                *color = i;
            }
        }
    });
}

fn gpu_lighting_controls(
    ui: &mut egui::Ui,
    effect: &mut String,
    color: &mut usize,
    speed: &mut u8,
    brightness: &mut u8,
) {
    egui::ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(effect.as_str())
        .width(180.0)
        .show_ui(ui, |ui| {
            for name in [
                "Tắt",
                "Tĩnh",
                "Nhịp thở",
                "Cầu vồng",
                "Nhấp nháy",
                "Chớp vùng",
                "Màu ngẫu nhiên",
                "Trượt sáng",
                "Dải cầu vồng",
                "Đèn chạy",
                "Giọt sáng",
                "Đường quang phổ",
            ] {
                ui.selectable_value(effect, name.into(), name);
            }
        });
    ui.horizontal(|ui| {
        for (i, (_, shade)) in RGB_PRESETS.iter().enumerate() {
            let button = egui::Button::new("")
                .fill(*shade)
                .stroke(Stroke::new(
                    if *color == i { 3.0_f32 } else { 1.0_f32 },
                    if *color == i { Color32::WHITE } else { BORDER },
                ))
                .min_size(vec2(30.0, 28.0));
            if ui.add(button).clicked() {
                *color = i;
            }
        }
    });
    ui.add(egui::Slider::new(brightness, 0..=100).text("Độ sáng GPU"));
    ui.add(egui::Slider::new(speed, 1..=100).text("Tốc độ GPU"));
}

fn synchronized_controls(
    ui: &mut egui::Ui,
    effect: &mut String,
    color: &mut usize,
    speed: &mut u8,
    brightness: &mut u8,
) {
    egui::ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(effect.as_str())
        .width(150.0)
        .show_ui(ui, |ui| {
            for name in [
                "Tắt",
                "Tĩnh",
                "Nhịp thở",
                "Cầu vồng",
                "Chuyển màu",
                "Chớp",
                "Sao băng",
                "Cầu vồng thở",
                "Sao băng cầu vồng",
            ] {
                ui.selectable_value(effect, name.into(), name);
            }
        });
    ui.horizontal(|ui| {
        for (i, (_, shade)) in RGB_PRESETS.iter().enumerate() {
            let button = egui::Button::new("")
                .fill(*shade)
                .stroke(Stroke::new(
                    if *color == i { 3.0_f32 } else { 1.0_f32 },
                    if *color == i { Color32::WHITE } else { BORDER },
                ))
                .min_size(vec2(30.0, 28.0));
            if ui.add(button).clicked() {
                *color = i;
            }
        }
    });
    ui.add(egui::Slider::new(brightness, 0..=100).text("Độ sáng chung"));
    ui.add(egui::Slider::new(speed, 1..=100).text("Tốc độ chung"));
}

fn lighting_command(target: &str, effect: &str, color: usize) {
    let hex = RGB_PRESETS[color.min(RGB_PRESETS.len() - 1)].0;
    config::send_command(&format!("lighting|{target}|{}|{hex}", effect_code(effect)));
}

fn advanced_lighting_command(target: &str, effect: &str, color: usize, speed: u8, brightness: u8) {
    let hex = RGB_PRESETS[color.min(RGB_PRESETS.len() - 1)].0;
    config::send_command(&format!(
        "lighting|{target}|{}|{hex}|{speed}|{brightness}",
        effect_code(effect)
    ));
}

fn info_row(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).color(DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(if value.is_empty() { "—" } else { value });
        });
    });
}

fn metric_card(ui: &mut egui::Ui, label: &str, value: &str, detail: &str, color: Color32) {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(13.0)
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_min_height(76.0);
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, color);
                ui.label(RichText::new(label).small().color(DIM));
            });
            ui.label(
                RichText::new(value)
                    .size(22.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.label(RichText::new(detail).small().color(DIM));
        });
}

fn ring_gauge(ui: &mut egui::Ui, label: &str, value: f32, color: Color32, detail: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.0), egui::Sense::hover());
    let center = egui::pos2(rect.center().x, rect.top() + 58.0);
    let radius = 39.0;
    let start = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    let arc = |fraction: f32| -> Vec<egui::Pos2> {
        let steps = (42.0 * fraction.max(0.05)).ceil() as usize;
        (0..=steps)
            .map(|i| {
                let angle = start + sweep * fraction * i as f32 / steps as f32;
                center + vec2(angle.cos(), angle.sin()) * radius
            })
            .collect()
    };
    ui.painter().add(egui::Shape::line(
        arc(1.0),
        Stroke::new(7.0_f32, Color32::from_rgb(39, 47, 59)),
    ));
    ui.painter().add(egui::Shape::line(
        arc(value.clamp(0.0, 1.0)),
        Stroke::new(7.0_f32, color),
    ));
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        format!("{:.0}%", value * 100.0),
        egui::FontId::proportional(22.0),
        Color32::WHITE,
    );
    ui.painter().text(
        egui::pos2(center.x, rect.top() + 8.0),
        egui::Align2::CENTER_TOP,
        label,
        egui::FontId::proportional(12.0),
        color,
    );
    ui.painter().text(
        egui::pos2(center.x, rect.bottom() - 5.0),
        egui::Align2::CENTER_BOTTOM,
        detail,
        egui::FontId::proportional(11.0),
        DIM,
    );
}

fn file_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// "2026-11-20_00-38-41-483.mp4.h264_2240x1080" -> "2026-11-20  00:38:41"
fn label_of(file: &str) -> String {
    let base = file.split(".mp4").next().unwrap_or(file);
    if base.is_ascii()
        && base.len() >= 19
        && base.as_bytes()[4] == b'-'
        && base.as_bytes()[10] == b'_'
    {
        format!("{}  {}", &base[..10], base[11..19].replace('-', ":"))
    } else {
        base.to_string()
    }
}

fn short(s: &str, max: usize) -> String {
    let t: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        format!("{t}…")
    } else {
        t
    }
}

fn uptime_text(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    if days > 0 {
        format!("{days} ngày {hours} giờ")
    } else {
        format!("{hours} giờ {} phút", (seconds % 3_600) / 60)
    }
}

fn combo(ui: &mut egui::Ui, label: &str, cur: &mut String, files: &[String], extra: &str) -> bool {
    let mut changed = false;
    egui::ComboBox::from_label(label)
        .selected_text(label_of(cur))
        .width(240.0)
        .show_ui(ui, |ui| {
            let mut seen = std::collections::HashSet::new();
            for o in std::iter::once(extra).chain(files.iter().map(|p| file_of(p))) {
                if !seen.insert(o) {
                    continue;
                }
                if ui.selectable_label(*cur == o, label_of(o)).clicked() {
                    *cur = o.to_owned();
                    changed = true;
                }
            }
        });
    changed
}

// ---------- ứng dụng ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Lighting,
    Home,
    Panorama,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LightingSection {
    Computer,
    Fans,
    Lcd,
    Strimer,
    Sync,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Lighting => "Đèn RGB",
            Self::Home => "Trang chủ",
            Self::Panorama => "PANORAMA",
            Self::Settings => "Cài đặt",
        }
    }
}

struct Clip {
    dimensions: [usize; 2],
    frames: Vec<u8>,
    texture: egui::TextureHandle,
    start: Instant,
    current: usize,
    fps: f32,
    stream: Option<std::sync::mpsc::Receiver<Vec<u8>>>,
    stream_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Drop for Clip {
    fn drop(&mut self) {
        if let Some(stop) = &self.stream_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

struct App {
    page: Page,
    lighting_section: LightingSection,
    display_tab: bool,
    media_job: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    media_note: String,
    clips: std::collections::HashMap<String, Option<Clip>>,
    carousel: String,
    draft: config::Layout,
    full: String,
    right_slot: bool,
    wallpaper: Option<crate::media::ActiveWallpaper>,
    wallpaper_query:
        Option<std::sync::mpsc::Receiver<Result<crate::media::ActiveWallpaper, String>>>,
    wallpaper_monitor: u32,
    wallpaper_note: String,
    gif_id: Option<String>,
    assets_ready: std::sync::mpsc::Receiver<()>,
    cfg: Config,
    state: State,
    last_read: Instant,
    autostart: bool,
    notice: String,
    ram_effect: String,
    ram_color: usize,
    gpu_effect: String,
    gpu_color: usize,
    gpu_speed: u8,
    gpu_brightness: u8,
    fan_effect: String,
    fan_color: usize,
    fan_speed: u8,
    fan_brightness: u8,
    lcd_selected: usize,
    lcd_detected: usize,
    lcd_brightness: u8,
    lcd_rotation: u8,
    lcd_effect: String,
    lcd_speed: u8,
    lcd_content_tab: usize,
    lcd_grouped: bool,
    lcd_job: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    lcd_note: String,
    strimer_effect: String,
    strimer_color: usize,
    strimer_speed: u8,
    strimer_brightness: u8,
    lian_effect: String,
    lian_color: usize,
    lian_speed: u8,
    lian_brightness: u8,
    sync_effect: String,
    sync_color: usize,
    sync_speed: u8,
    sync_brightness: u8,
    logo: Option<egui::TextureHandle>,
    scroll_top: bool,
}

impl App {
    fn new() -> Self {
        let cfg: Config = config::load_opt(&config::config_path()).unwrap_or_default();
        let state: State = config::load_opt(&config::state_path()).unwrap_or_default();
        // A UI-only launch (tray action, updater hand-off, or a pinned
        // shortcut ending in --ui) used to leave RGB buttons writing commands
        // with nobody consuming them. Starting the daemon is idempotent: its
        // process lock rejects duplicates when one is already healthy.
        if config::now_ms().saturating_sub(state.updated_ms) >= 8000 {
            crate::spawn_self("--background");
        }
        let (tx, assets_ready) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::presets::cache();
            let _ = tx.send(());
        });
        Self {
            draft: cfg.layout.clone(),
            full: cfg.playing.clone(),
            carousel: cfg.playing.clone(),
            clips: Default::default(),
            right_slot: false,
            wallpaper: None,
            wallpaper_query: None,
            wallpaper_monitor: 0,
            wallpaper_note: String::new(),
            gif_id: None,
            assets_ready,
            media_job: None,
            media_note: String::new(),
            page: Page::Lighting,
            lighting_section: LightingSection::Fans,
            display_tab: false,
            cfg,
            state,
            last_read: Instant::now(),
            autostart: autostart::is_enabled(),
            notice: String::new(),
            ram_effect: "Tĩnh".into(),
            ram_color: 0,
            gpu_effect: "Tĩnh".into(),
            gpu_color: 0,
            gpu_speed: 50,
            gpu_brightness: 100,
            fan_effect: "Tĩnh".into(),
            fan_color: 0,
            fan_speed: 50,
            fan_brightness: 100,
            lcd_selected: 0,
            lcd_detected: crate::lian_lcd::detected_serials().len(),
            lcd_brightness: 100,
            lcd_rotation: 0,
            lcd_effect: "Neon Orbit".into(),
            lcd_speed: 55,
            lcd_content_tab: 1,
            lcd_grouped: false,
            lcd_job: None,
            lcd_note: String::new(),
            strimer_effect: "Tĩnh".into(),
            strimer_color: 0,
            strimer_speed: 50,
            strimer_brightness: 100,
            lian_effect: "Tĩnh".into(),
            lian_color: 0,
            lian_speed: 50,
            lian_brightness: 100,
            sync_effect: "Tĩnh".into(),
            sync_color: 0,
            sync_speed: 50,
            sync_brightness: 100,
            logo: None,
            scroll_top: true,
        }
    }

    fn save(&self) {
        let _ = config::save(&config::config_path(), &self.cfg);
    }

    fn alive(&self) -> bool {
        config::now_ms().saturating_sub(self.state.updated_ms) < 8000
    }

    fn header(&self, ui: &mut egui::Ui) {
        let alive = self.alive();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(self.page.title())
                        .size(26.0)
                        .strong()
                        .color(Color32::WHITE),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (color, text) = if !alive {
                    (BAD, "Dịch vụ nền đang tắt")
                } else if self.state.connected {
                    (GOOD, "Đã kết nối")
                } else {
                    (WARN, "Đang chờ màn hình")
                };
                pill(ui, color, text);
                if self.media_job.is_some() || self.wallpaper_query.is_some() {
                    ui.spinner();
                    ui.label(RichText::new("Đang xử lý").small().color(DIM));
                }
            });
        });
        ui.add_space(6.0);
    }

    fn home_hero(&mut self, ui: &mut egui::Ui) {
        let playing = self.cfg.playing.clone();
        let hero = egui::Frame::none()
            .fill(CARD)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(16.0)
            .inner_margin(Margin::same(22.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("TRYX PANORAMA")
                                .color(ACCENT)
                                .strong()
                                .size(13.0),
                        );
                        ui.label(
                            RichText::new("Không gian hiển thị của bạn")
                                .size(30.0)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(
                                "Nội dung đang chạy trên PANORAMA, cập nhật mượt mà ngay tại đây.",
                            )
                            .color(DIM),
                        );
                        ui.add_space(10.0);
                        if primary_button(ui, "Mở điều khiển  →").clicked() {
                            self.page = Page::Panorama;
                            self.scroll_top = true;
                        }
                    });
                });
                ui.add_space(16.0);
                let width = ui.available_width();
                let height = (width * 1080.0 / 2240.0).clamp(180.0, 330.0);
                let (rect, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
                self.stage(ui, rect, &playing, true);
            });
        let phase = ((ui.ctx().input(|i| i.time) * 0.16) % 1.0) as f32;
        let time = ui.ctx().input(|i| i.time) as f32;
        let bounds = hero.response.rect;
        let painter = ui.painter().with_clip_rect(bounds);
        // Lightweight ambient telemetry field: deterministic particles and a
        // slow scan line, drawn only while Home is visible.
        for (i, color) in [
            Color32::from_rgb(221, 245, 76),
            Color32::from_rgb(56, 189, 248),
            Color32::from_rgb(167, 139, 250),
        ]
        .into_iter()
        .enumerate()
        {
            let angle = time * (0.11 + i as f32 * 0.025) + i as f32 * 2.1;
            let center = bounds.center()
                + vec2(
                    angle.cos() * bounds.width() * 0.34,
                    angle.sin() * bounds.height() * 0.28,
                );
            painter.circle_filled(center, 75.0 + i as f32 * 24.0, color.gamma_multiply(0.018));
        }
        for i in 0..14 {
            let seed = i as f32 * 0.618_034;
            let x = bounds.left()
                + ((seed + time * (0.008 + i as f32 * 0.0004)).fract()) * bounds.width();
            let y = bounds.top() + ((seed * 1.73 + time * 0.012).fract()) * bounds.height();
            painter.circle_filled(
                egui::pos2(x, y),
                1.3 + (i % 3) as f32 * 0.5,
                ACCENT.gamma_multiply(0.08),
            );
        }
        let scan_y = bounds.top() + ((time * 0.055).fract()) * bounds.height();
        painter.line_segment(
            [
                egui::pos2(bounds.left(), scan_y),
                egui::pos2(bounds.right(), scan_y),
            ],
            Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.055)),
        );
        let x = egui::lerp(
            hero.response.rect.left()..=hero.response.rect.right(),
            phase,
        );
        ui.painter().circle_filled(
            egui::pos2(x, hero.response.rect.top() + 1.0),
            24.0,
            ACCENT.gamma_multiply(0.07),
        );
        ui.painter().line_segment(
            [
                egui::pos2(hero.response.rect.left() + 16.0, hero.response.rect.top()),
                egui::pos2(x, hero.response.rect.top()),
            ],
            Stroke::new(1.5_f32, ACCENT.gamma_multiply(0.65)),
        );
        ui.add_space(6.0);
    }

    fn home_dashboard(&self, ui: &mut egui::Ui) {
        let info = self.state.info.as_ref();
        let status = if !self.alive() {
            ("Offline", "Dịch vụ nền chưa chạy", BAD)
        } else if self.state.connected {
            ("Online", "USB đang phản hồi", GOOD)
        } else {
            ("Đang chờ", "Kiểm tra cáp USB", WARN)
        };
        let resolution = info
            .map(|i| i.resolution.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("—");
        let personal = self
            .state
            .files
            .iter()
            .filter(|p| p.contains("/media/") || p.contains("/user/"))
            .count();
        let metrics = [
            (
                "PANORAMA",
                status.0.to_owned(),
                status.1.to_owned(),
                status.2,
            ),
            (
                "ĐỘ PHÂN GIẢI",
                resolution.to_owned(),
                "PANORAMA canvas".to_owned(),
                ACCENT,
            ),
            (
                "THƯ VIỆN",
                personal.to_string(),
                "Media cá nhân".to_owned(),
                Color32::from_rgb(96, 165, 250),
            ),
            (
                "ĐỘ SÁNG",
                format!("{}%", self.cfg.level),
                "Mức trên màn hình".to_owned(),
                WARN,
            ),
        ];
        let columns = if ui.available_width() >= 760.0 { 4 } else { 2 };
        for row in metrics.chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, (label, value, detail, color)) in cols.iter_mut().zip(row.iter()) {
                    metric_card(col, label, value, detail, *color);
                }
            });
            ui.add_space(4.0);
        }
    }

    fn telemetry_detail(&self, ui: &mut egui::Ui) {
        let t = &self.state.telemetry;
        card(ui, |ui| {
            title(ui, "Hiệu năng thời gian thực");
            let vram_ratio = match t.gpu_memory_used_gb.zip(t.gpu_memory_total_gb) {
                Some((u, n)) if n > 0.0 => u / n,
                _ => 0.0,
            };
            ui.columns(4, |cols| {
                ring_gauge(
                    &mut cols[0],
                    "CPU",
                    t.cpu as f32 / 100.0,
                    Color32::from_rgb(56, 189, 248),
                    "Tải bộ xử lý",
                );
                ring_gauge(
                    &mut cols[1],
                    "GPU",
                    t.gpu as f32 / 100.0,
                    Color32::from_rgb(167, 139, 250),
                    &t.gpu_temp
                        .map(|v| format!("{v}°C"))
                        .unwrap_or_else(|| "Đang đọc cảm biến".into()),
                );
                ring_gauge(
                    &mut cols[2],
                    "RAM",
                    t.memory as f32 / 100.0,
                    GOOD,
                    &format!("{:.1} / {:.1} GB", t.memory_used_gb, t.memory_total_gb),
                );
                ring_gauge(
                    &mut cols[3],
                    "VRAM",
                    vram_ratio,
                    Color32::from_rgb(244, 114, 182),
                    &match (t.gpu_memory_used_gb, t.gpu_memory_total_gb) {
                        (Some(u), Some(n)) => format!("{u:.1} / {n:.1} GB"),
                        _ => "Chưa có dữ liệu".into(),
                    },
                );
            });
            ui.add_space(8.0);
            ui.separator();
            ui.columns(4, |c| {
                let values = [
                    (
                        "NHIỆT ĐỘ GPU",
                        t.gpu_temp
                            .map(|v| format!("{v}°C"))
                            .unwrap_or_else(|| "—".into()),
                    ),
                    (
                        "XUNG GPU",
                        t.gpu_clock_mhz
                            .map(|v| format!("{v} MHz"))
                            .unwrap_or_else(|| "—".into()),
                    ),
                    (
                        "CÔNG SUẤT",
                        t.gpu_power_w
                            .map(|v| format!("{v:.0} W"))
                            .unwrap_or_else(|| "—".into()),
                    ),
                    (
                        "QUẠT GPU",
                        t.gpu_fan
                            .map(|v| format!("{v}%"))
                            .unwrap_or_else(|| "0% / passive".into()),
                    ),
                ];
                for (col, (label, value)) in c.iter_mut().zip(values) {
                    col.label(RichText::new(label).small().color(DIM));
                    col.label(RichText::new(value).size(18.0).strong());
                }
            });
            ui.add_space(8.0);
            ui.columns(4, |c| {
                let values = [
                    ("LUỒNG CPU", format!("{} threads", t.cpu_threads)),
                    ("RAM KHẢ DỤNG", format!("{:.1} GB", t.memory_available_gb)),
                    (
                        "XUNG VRAM",
                        t.gpu_memory_clock_mhz
                            .map(|v| format!("{v} MHz"))
                            .unwrap_or_else(|| "—".into()),
                    ),
                    ("THỜI GIAN HOẠT ĐỘNG", uptime_text(t.uptime_seconds)),
                ];
                for (col, (label, value)) in c.iter_mut().zip(values) {
                    col.label(RichText::new(label).small().color(DIM));
                    col.label(RichText::new(value).size(16.0).strong());
                }
            });
            ui.label(
                RichText::new("Cảm biến lấy mẫu mỗi 2 giây; hiệu ứng chỉ chạy khi mở Trang chủ.")
                    .small()
                    .color(DIM),
            );
        });
    }

    fn lighting_page(&mut self, ui: &mut egui::Ui) {
        let l = self.state.lighting.clone();
        egui::Frame::none()
            .fill(Color32::from_rgb(20, 27, 35))
            .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.45)))
            .rounding(18.0)
            .inner_margin(Margin::same(22.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("KANALI LIGHTING")
                        .small()
                        .strong()
                        .color(ACCENT),
                );
                ui.label(
                    RichText::new("Ánh sáng theo cách của bạn")
                        .size(28.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(
                        "Mỗi loại thiết bị có không gian điều khiển riêng; chỉ tác động ánh sáng.",
                    )
                    .color(DIM),
                );
                ui.add_space(12.0);
                pill(
                    ui,
                    if !l.lconnect_running { GOOD } else { WARN },
                    if !l.lconnect_running {
                        "Kanali đang giữ quyền độc lập"
                    } else {
                        "Cần tắt L-Connect để tránh xung đột"
                    },
                );
            });
        ui.add_space(10.0);
        egui::Frame::none()
            .fill(Color32::from_rgb(18, 22, 29))
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(12.0)
            .inner_margin(Margin::same(6.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (section, label) in [
                        (LightingSection::Computer, "RAM & GPU"),
                        (LightingSection::Fans, "Quạt L-Wireless"),
                        (LightingSection::Lcd, "Màn hình quạt"),
                        (LightingSection::Strimer, "Strimer"),
                        (LightingSection::Sync, "Đồng bộ & trạng thái"),
                    ] {
                        let selected = self.lighting_section == section;
                        let button =
                            egui::Button::new(RichText::new(label).strong().color(if selected {
                                Color32::BLACK
                            } else {
                                DIM
                            }))
                            .fill(if selected {
                                ACCENT
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if selected {
                                    ACCENT
                                } else {
                                    Color32::TRANSPARENT
                                },
                            ))
                            .rounding(8.0);
                        if ui.add(button).clicked() {
                            self.lighting_section = section;
                        }
                    }
                });
            });
        ui.add_space(8.0);

        match self.lighting_section {
            LightingSection::Computer => {
                ui.columns(2, |cols| {
                    card(&mut cols[0], |ui| {
                        title(ui, "RAM Lexar RGB");
                        ui.label(
                            RichText::new(if l.ram.is_empty() {
                                "Chưa nhận diện"
                            } else {
                                &l.ram
                            })
                            .size(17.0)
                            .strong(),
                        );
                        ui.label(RichText::new("2 DIMM · ENE controller").small().color(DIM));
                        ui.add_space(8.0);
                        lighting_controls(ui, &mut self.ram_effect, &mut self.ram_color);
                        if primary_button(ui, "Áp dụng RAM").clicked() {
                            lighting_command("ram", &self.ram_effect, self.ram_color);
                        }
                    });
                    card(&mut cols[1], |ui| {
                        title(ui, "Zotac GPU RGB");
                        ui.label(
                            RichText::new(if l.gpu.is_empty() {
                                "Chưa nhận diện"
                            } else {
                                &l.gpu
                            })
                            .size(17.0)
                            .strong(),
                        );
                        ui.label(
                            RichText::new("Controller ZOTAC · không chạm quạt")
                                .small()
                                .color(DIM),
                        );
                        ui.add_space(8.0);
                        gpu_lighting_controls(
                            ui,
                            &mut self.gpu_effect,
                            &mut self.gpu_color,
                            &mut self.gpu_speed,
                            &mut self.gpu_brightness,
                        );
                        if primary_button(ui, "Áp dụng GPU").clicked() {
                            advanced_lighting_command(
                                "gpu",
                                &self.gpu_effect,
                                self.gpu_color,
                                self.gpu_speed,
                                self.gpu_brightness,
                            );
                        }
                    });
                });
            }
            LightingSection::Fans => {
                card(ui, |ui| {
                    title(ui, "Lian Li UNI FAN TL Wireless");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("3 cụm · 8 quạt").size(20.0).strong());
                        pill(
                            ui,
                            if l.lian_wireless { GOOD } else { BAD },
                            if l.lian_wireless {
                                "Đã nhận bộ phát"
                            } else {
                                "Chưa nhận bộ phát"
                            },
                        );
                    });
                    ui.label(RichText::new("Điều khiển LED độc lập; Kanali không gửi PWM hoặc thay đổi tốc độ quay.").color(DIM));
                });
                card(ui, |ui| {
                    title(ui, "Thiết bị đã ghép nối");
                    for (name, count, mac) in [
                        ("TL W_LCDG3", "2 quạt · LCD", "DE:6B:7F:72:AB:3C"),
                        ("TL W_LCDG4", "3 quạt · LCD", "B3:7D:21:72:AB:3C"),
                        ("TL W_G5", "3 quạt", "03:23:34:72:AB:3C"),
                    ] {
                        ui.horizontal(|ui| {
                            let (dot, _) =
                                ui.allocate_exact_size(vec2(9.0, 9.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                dot.center(),
                                4.5,
                                if l.lian_wireless { GOOD } else { DIM },
                            );
                            ui.label(RichText::new(name).strong());
                            ui.label(RichText::new(count).color(DIM));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(RichText::new(mac).small().color(DIM));
                                },
                            );
                        });
                        ui.separator();
                    }
                });
                card(ui, |ui| {
                    title(ui, "Hiệu ứng cho toàn bộ quạt");
                    lian_lighting_controls(
                        ui,
                        &mut self.fan_effect,
                        &mut self.fan_color,
                        &mut self.fan_speed,
                        &mut self.fan_brightness,
                    );
                    if primary_button(ui, "Áp dụng cho 3 cụm quạt").clicked() {
                        advanced_lighting_command(
                            "fans",
                            &self.fan_effect,
                            self.fan_color,
                            self.fan_speed,
                            self.fan_brightness,
                        );
                    }
                });
            }
            LightingSection::Lcd => self.lcd_page(ui),
            LightingSection::Strimer => {
                card(ui, |ui| {
                    title(ui, "Lian Li Strimer Wireless");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("2 dây nguồn RGB").size(20.0).strong());
                        pill(
                            ui,
                            if l.lian_wireless { GOOD } else { BAD },
                            if l.lian_wireless {
                                "Đã ghép nối"
                            } else {
                                "Ngoại tuyến"
                            },
                        );
                    });
                    ui.label(
                        RichText::new(
                            "Strimer GPU và Strimer mainboard được hiển thị riêng với quạt.",
                        )
                        .color(DIM),
                    );
                });
                ui.columns(2, |cols| {
                    for (col, (name, leds, mac)) in cols.iter_mut().zip([
                        ("StrimerW_1", "132 LED", "20:5C:22:72:AB:3C"),
                        ("StrimerW_2", "116 LED", "12:70:C2:88:19:70"),
                    ]) {
                        card(col, |ui| {
                            title(ui, name);
                            ui.label(RichText::new(leds).size(18.0).strong());
                            ui.label(RichText::new(mac).small().color(DIM));
                        });
                    }
                });
                card(ui, |ui| {
                    title(ui, "Hiệu ứng cho hai Strimer");
                    lian_lighting_controls(
                        ui,
                        &mut self.strimer_effect,
                        &mut self.strimer_color,
                        &mut self.strimer_speed,
                        &mut self.strimer_brightness,
                    );
                    if primary_button(ui, "Áp dụng cho 2 Strimer").clicked() {
                        advanced_lighting_command(
                            "strimer",
                            &self.strimer_effect,
                            self.strimer_color,
                            self.strimer_speed,
                            self.strimer_brightness,
                        );
                    }
                });
            }
            LightingSection::Sync => {
                ui.columns(2, |cols| {
                    card(&mut cols[0], |ui| {
                        title(ui, "Đồng bộ Lian Li");
                        ui.label(RichText::new("Quạt TL + hai Strimer").color(DIM));
                        lian_lighting_controls(
                            ui,
                            &mut self.lian_effect,
                            &mut self.lian_color,
                            &mut self.lian_speed,
                            &mut self.lian_brightness,
                        );
                        if primary_button(ui, "Đồng bộ Lian Li").clicked() {
                            advanced_lighting_command(
                                "lian",
                                &self.lian_effect,
                                self.lian_color,
                                self.lian_speed,
                                self.lian_brightness,
                            );
                        }
                    });
                    card(&mut cols[1], |ui| {
                        title(ui, "Đồng bộ máy tính");
                        ui.label(RichText::new("RAM Lexar + Zotac GPU").color(DIM));
                        synchronized_controls(
                            ui,
                            &mut self.sync_effect,
                            &mut self.sync_color,
                            &mut self.sync_speed,
                            &mut self.sync_brightness,
                        );
                        if primary_button(ui, "Đồng bộ RAM + GPU").clicked() {
                            advanced_lighting_command(
                                "all",
                                &self.sync_effect,
                                self.sync_color,
                                self.sync_speed,
                                self.sync_brightness,
                            );
                        }
                    });
                });
                card(ui, |ui| {
                    title(ui, "Đồng bộ toàn bộ hệ thống");
                    ui.label(RichText::new("RAM + GPU + 3 cụm quạt + 2 Strimer").color(DIM));
                    synchronized_controls(
                        ui,
                        &mut self.sync_effect,
                        &mut self.sync_color,
                        &mut self.sync_speed,
                        &mut self.sync_brightness,
                    );
                    if primary_button(ui, "Áp dụng cho tất cả thiết bị").clicked() {
                        advanced_lighting_command(
                            "everything",
                            &self.sync_effect,
                            self.sync_color,
                            self.sync_speed,
                            self.sync_brightness,
                        );
                    }
                    ui.label(RichText::new("Một lần nhấn phát lệnh song song; tốc độ được quy đổi về thang gần nhất của từng firmware.").small().color(DIM));
                });
                card(ui, |ui| {
                    title(ui, "Trạng thái điều khiển");
                    info_row(
                        ui,
                        "Bộ phát L-Wireless",
                        if l.lian_wireless {
                            "Đã nhận diện"
                        } else {
                            "Không tìm thấy"
                        },
                    );
                    info_row(
                        ui,
                        "L-Connect 3",
                        if l.lconnect_running {
                            "Đang chạy · có thể xung đột"
                        } else {
                            "Đã tắt"
                        },
                    );
                    info_row(
                        ui,
                        "Zotac trực tiếp",
                        if l.openrgb_available {
                            "NVAPI sẵn sàng"
                        } else {
                            "Không tìm thấy"
                        },
                    );
                    ui.label(RichText::new(&l.message).color(if !l.lconnect_running {
                        GOOD
                    } else {
                        WARN
                    }));
                    ui.add_space(8.0);
                    if ui.button("Quét lại thiết bị").clicked() {
                        config::send_command("lighting-scan");
                    }
                });
            }
        }
    }

    fn status_card(&mut self, ui: &mut egui::Ui) {
        let alive = self.alive();
        if alive && self.state.connected && self.notice.is_empty() {
            return;
        }
        card(ui, |ui| {
            if !alive {
                ui.label(
                    RichText::new("Dịch vụ nền chưa chạy nên màn hình sẽ không được giữ sáng.")
                        .color(BAD),
                );
                if primary_button(ui, "Khởi động dịch vụ nền").clicked() {
                    crate::spawn_self("--background");
                }
            } else if !self.state.connected {
                ui.label(RichText::new(&self.state.message).color(WARN));
            }
            if !self.notice.is_empty() {
                ui.label(RichText::new(&self.notice).color(WARN));
            }
        });
    }

    fn pick_media(&mut self, poster_for: Option<String>) {
        let picker = rfd::FileDialog::new();
        let source = picker
            .add_filter(
                "Video / GIF",
                &["mp4", "mkv", "mov", "webm", "avi", "gif", "m4v", "h264"],
            )
            .pick_file();
        let Some(source) = source else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.media_job = Some(rx);
        self.media_note = "Đang chuẩn bị media…".into();
        std::thread::spawn(move || {
            let result = match poster_for {
                Some(name) => {
                    crate::media::make_poster(&source, &name).map(|_| "Đã lưu ảnh xem trước".into())
                }
                None => crate::media::import(source, false),
            };
            let _ = tx.send(result);
        });
    }

    fn start_lcd_job<F>(&mut self, message: &str, task: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.lcd_job.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.lcd_job = Some(rx);
        self.lcd_note = message.to_owned();
        std::thread::spawn(move || {
            let _ = tx.send(task());
        });
    }

    fn lcd_page(&mut self, ui: &mut egui::Ui) {
        let navy = Color32::from_rgb(9, 27, 60);
        let panel = Color32::from_rgb(16, 48, 91);
        let cyan = Color32::from_rgb(25, 197, 255);
        let selected_name = crate::lian_lcd::LCDS
            .get(self.lcd_selected)
            .map(|v| v.1)
            .unwrap_or("Tất cả TL LCD");
        let mut start_effect = None;
        let mut pick_media = false;
        let mut apply_display = false;

        egui::Frame::none()
            .fill(navy)
            .stroke(Stroke::new(1.0_f32, cyan.gamma_multiply(0.55)))
            .rounding(14.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new("◉  L-WIRELESS SYNC").size(17.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(16.0);
                        pill(
                            ui,
                            if self.lcd_detected == 5 { GOOD } else { WARN },
                            &format!("{} / 5 đã kết nối", self.lcd_detected),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.separator();

                ui.horizontal_top(|ui| {
                    egui::Frame::none()
                        .fill(Color32::from_rgb(8, 24, 53))
                        .inner_margin(Margin::same(9.0))
                        .show(ui, |ui| {
                            ui.set_min_width(190.0);
                            ui.set_max_width(190.0);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.label(RichText::new("THIẾT BỊ ĐÃ GHÉP NỐI").small().color(cyan));
                                ui.add_space(5.0);
                                for (index, (_, name, group, position)) in
                                    crate::lian_lcd::LCDS.iter().enumerate()
                                {
                                    let selected = self.lcd_selected == index;
                                    let response = egui::Frame::none()
                                        .fill(if selected {
                                            panel
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if selected { cyan } else { Color32::TRANSPARENT },
                                        ))
                                        .rounding(4.0)
                                        .inner_margin(Margin::symmetric(8.0, 7.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!("#{group}"))
                                                        .color(if selected { cyan } else { DIM }),
                                                );
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        RichText::new(*name)
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "LCD · vị trí {}",
                                                            position + 1
                                                        ))
                                                        .small()
                                                        .color(DIM),
                                                    );
                                                });
                                            });
                                        })
                                        .response;
                                    if response.interact(egui::Sense::click()).clicked() {
                                        self.lcd_selected = index;
                                    }
                                    ui.add_space(3.0);
                                }
                                ui.separator();
                                let all = self.lcd_selected == crate::lian_lcd::LCDS.len();
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 36.0],
                                        egui::Button::new(
                                            RichText::new("Đồng bộ cả 5 LCD").strong(),
                                        )
                                        .fill(if all {
                                            cyan
                                        } else {
                                            panel
                                        }),
                                    )
                                    .clicked()
                                {
                                    self.lcd_selected = crate::lian_lcd::LCDS.len();
                                }
                            });
                        });

                    let main_width = ui.available_width().max(610.0);
                    ui.vertical(|ui| {
                        ui.set_min_width(main_width);
                        ui.set_max_width(main_width);
                        egui::Frame::none()
                            .fill(panel)
                            .inner_margin(Margin::same(18.0))
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(385.0);
                                        ui.label(
                                            RichText::new(
                                                "Nhấn vào màn hình để chọn nội dung hiển thị.",
                                            )
                                            .small()
                                            .color(Color32::WHITE),
                                        );
                                        ui.add_space(18.0);
                                        ui.horizontal(|ui| {
                                            for fan in 0..3 {
                                                let (rect, response) = ui.allocate_exact_size(
                                                    vec2(118.0, 182.0),
                                                    egui::Sense::click(),
                                                );
                                                let active = self.lcd_selected == fan
                                                    || self.lcd_selected
                                                        == crate::lian_lcd::LCDS.len();
                                                ui.painter().rect_filled(
                                                    rect,
                                                    5.0,
                                                    Color32::from_rgb(8, 24, 52),
                                                );
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    5.0,
                                                    Stroke::new(
                                                        if active { 2.0_f32 } else { 1.0_f32 },
                                                        if active { cyan } else { BORDER },
                                                    ),
                                                );
                                                let center = rect.center() - vec2(0.0, 8.0);
                                                ui.painter().circle_stroke(
                                                    center,
                                                    46.0,
                                                    Stroke::new(3.0_f32, cyan.gamma_multiply(0.7)),
                                                );
                                                for blade in 0..7 {
                                                    let a =
                                                        blade as f32 * std::f32::consts::TAU / 7.0;
                                                    let p = center + vec2(a.cos(), a.sin()) * 28.0;
                                                    ui.painter().circle_filled(
                                                        p,
                                                        13.0,
                                                        Color32::from_rgb(42, 63, 89),
                                                    );
                                                }
                                                ui.painter().circle_filled(
                                                    center,
                                                    27.0,
                                                    Color32::from_rgb(12, 19, 30),
                                                );
                                                ui.painter().text(
                                                    center,
                                                    egui::Align2::CENTER_CENTER,
                                                    "KANALI",
                                                    egui::FontId::proportional(11.0),
                                                    Color32::WHITE,
                                                );
                                                ui.painter().text(
                                                    rect.center_bottom() - vec2(0.0, 12.0),
                                                    egui::Align2::CENTER_BOTTOM,
                                                    format!("LCD {}", fan + 1),
                                                    egui::FontId::proportional(12.0),
                                                    if active { cyan } else { DIM },
                                                );
                                                if response.clicked()
                                                    && fan < crate::lian_lcd::LCDS.len()
                                                {
                                                    self.lcd_selected = fan;
                                                }
                                            }
                                        });
                                    });

                                    ui.vertical(|ui| {
                                        ui.set_width(190.0);
                                        for (icon, value) in [
                                            ("▣", "12cm · TL LCD"),
                                            ("◉", selected_name),
                                            ("◫", "400 × 400 px"),
                                            (
                                                "↻",
                                                &format!("Xoay {}°", self.lcd_rotation as u16 * 90),
                                            ),
                                        ] {
                                            egui::Frame::none()
                                                .fill(Color32::from_rgb(11, 34, 69))
                                                .inner_margin(Margin::same(9.0))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new(icon).color(cyan));
                                                        ui.label(
                                                            RichText::new(value)
                                                                .small()
                                                                .color(Color32::WHITE),
                                                        );
                                                    });
                                                });
                                            ui.add_space(2.0);
                                        }
                                        ui.add_space(6.0);
                                        ui.checkbox(
                                            &mut self.lcd_grouped,
                                            "Ghép nội dung nhiều LCD",
                                        );
                                        ui.label(
                                            RichText::new(if self.lcd_grouped {
                                                "Cùng nội dung trên cả cụm"
                                            } else {
                                                "Mỗi LCD hiển thị độc lập"
                                            })
                                            .small()
                                            .color(DIM),
                                        );
                                    });
                                });
                            });

                        egui::Frame::none()
                            .fill(Color32::from_rgb(8, 25, 54))
                            .inner_margin(Margin::same(14.0))
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(245.0);
                                        ui.label(
                                            RichText::new("NỘI DUNG MÀN HÌNH")
                                                .small()
                                                .strong()
                                                .color(cyan),
                                        );
                                        ui.horizontal(|ui| {
                                            for (tab, label) in [
                                                (0, "Cảm biến"),
                                                (1, "Ảnh / GIF"),
                                                (2, "Animation"),
                                            ] {
                                                if ui
                                                    .selectable_label(
                                                        self.lcd_content_tab == tab,
                                                        RichText::new(label).small(),
                                                    )
                                                    .clicked()
                                                {
                                                    self.lcd_content_tab = tab;
                                                }
                                            }
                                        });
                                        ui.add_space(5.0);
                                        match self.lcd_content_tab {
                                            0 => {
                                                ui.label(
                                                    RichText::new("Bố cục giám sát")
                                                        .small()
                                                        .color(DIM),
                                                );
                                                ui.horizontal_wrapped(|ui| {
                                                    for sensor in ["CPU", "GPU", "RAM"] {
                                                        let value = match sensor {
                                                            "CPU" => self.state.telemetry.cpu,
                                                            "GPU" => self.state.telemetry.gpu,
                                                            _ => self.state.telemetry.memory,
                                                        };
                                                        ui.add_sized(
                                                            [66.0, 38.0],
                                                            egui::Button::new(format!(
                                                                "{sensor}\n{value}%"
                                                            ))
                                                            .fill(panel),
                                                        );
                                                    }
                                                });
                                            }
                                            1 => {
                                                ui.label(
                                                    RichText::new(
                                                        "JPG · PNG · GIF động · thư viện riêng",
                                                    )
                                                    .small()
                                                    .color(DIM),
                                                );
                                                if primary_button(ui, "Chọn từ thư viện media")
                                                    .clicked()
                                                {
                                                    pick_media = true;
                                                }
                                            }
                                            _ => {
                                                egui::ComboBox::from_id_salt("lcd-effect-lconnect")
                                                    .selected_text(&self.lcd_effect)
                                                    .width(210.0)
                                                    .show_ui(ui, |ui| {
                                                        for name in [
                                                            "Neon Orbit",
                                                            "Pulse Rings",
                                                            "Aurora",
                                                            "Cyber Grid",
                                                        ] {
                                                            ui.selectable_value(
                                                                &mut self.lcd_effect,
                                                                name.into(),
                                                                name,
                                                            );
                                                        }
                                                    });
                                                if primary_button(ui, "Phát animation").clicked() {
                                                    start_effect = Some(self.lcd_effect.clone());
                                                }
                                            }
                                        }
                                        if ui.button("■ Dừng nội dung động").clicked() {
                                            crate::lian_lcd::stop_animation();
                                            self.lcd_note = "Đã dừng nội dung động".into();
                                        }
                                    });
                                    ui.separator();
                                    ui.vertical(|ui| {
                                        ui.set_width(290.0);
                                        ui.label(
                                            RichText::new("ĐIỀU CHỈNH")
                                                .small()
                                                .strong()
                                                .color(cyan),
                                        );
                                        ui.add(
                                            egui::Slider::new(&mut self.lcd_speed, 1..=100)
                                                .text("Tốc độ"),
                                        );
                                        ui.add(
                                            egui::Slider::new(&mut self.lcd_brightness, 0..=100)
                                                .text("Độ sáng"),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.label("Xoay");
                                            for (value, label) in
                                                [(0, "0°"), (1, "90°"), (2, "180°"), (3, "270°")]
                                            {
                                                ui.selectable_value(
                                                    &mut self.lcd_rotation,
                                                    value,
                                                    label,
                                                );
                                            }
                                        });
                                        if ui.button("Áp dụng thiết lập màn hình").clicked()
                                        {
                                            apply_display = true;
                                        }
                                    });
                                });
                                if self.lcd_job.is_some() {
                                    ui.spinner();
                                }
                                if !self.lcd_note.is_empty() {
                                    ui.label(RichText::new(&self.lcd_note).small().color(
                                        if self.lcd_note.starts_with("Lỗi") {
                                            BAD
                                        } else {
                                            GOOD
                                        },
                                    ));
                                }
                            });
                    });
                });
            });

        let target = if self.lcd_grouped {
            None
        } else {
            crate::lian_lcd::LCDS
                .get(self.lcd_selected)
                .map(|v| v.0.to_owned())
        };
        if let Some(effect) = start_effect {
            let speed = self.lcd_speed;
            self.start_lcd_job("Đang dựng hiệu ứng LCD…", move || {
                crate::lian_lcd::play_effect(target, effect, speed)
            });
        } else if pick_media {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Ảnh / GIF", &["jpg", "jpeg", "png", "webp", "bmp", "gif"])
                .pick_file()
            {
                let speed = self.lcd_speed;
                let is_gif = path
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|v| v.eq_ignore_ascii_case("gif"));
                if is_gif {
                    self.start_lcd_job("Đang tối ưu GIF…", move || {
                        crate::lian_lcd::play_gif(target, path, speed)
                    });
                } else {
                    self.start_lcd_job("Đang gửi ảnh…", move || {
                        crate::lian_lcd::apply_image(target.as_deref(), &path)
                    });
                }
            }
        } else if apply_display {
            let brightness = self.lcd_brightness;
            let rotation = self.lcd_rotation;
            self.start_lcd_job("Đang áp dụng thiết lập…", move || {
                crate::lian_lcd::configure(target.as_deref(), brightness, rotation)
            });
        }
    }

    #[allow(dead_code)]
    fn lcd_page_legacy(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("L-WIRELESS LCD")
                            .small()
                            .strong()
                            .color(ACCENT),
                    );
                    ui.label(
                        RichText::new("Điều khiển màn hình quạt TL")
                            .size(25.0)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(
                            "Kết nối WinUSB trực tiếp · không cần L-Connect · không tác động PWM",
                        )
                        .color(DIM),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pill(
                        ui,
                        if self.lcd_detected == 5 { GOOD } else { WARN },
                        &format!("{} / 5 LCD trực tuyến", self.lcd_detected),
                    );
                });
            });
        });
        ui.add_space(6.0);

        ui.columns(3, |cols| {
            card(&mut cols[0], |ui| {
                title(ui, "Thiết bị");
                for (index, (_, name, _, _)) in crate::lian_lcd::LCDS.iter().enumerate() {
                    let selected = self.lcd_selected == index;
                    let button =
                        egui::Button::new(RichText::new(*name).strong().color(if selected {
                            Color32::BLACK
                        } else {
                            Color32::WHITE
                        }))
                        .fill(if selected {
                            ACCENT
                        } else {
                            Color32::from_rgb(28, 35, 45)
                        })
                        .rounding(7.0);
                    if ui.add_sized([ui.available_width(), 31.0], button).clicked() {
                        self.lcd_selected = index;
                    }
                }
                ui.separator();
                let selected = self.lcd_selected == crate::lian_lcd::LCDS.len();
                if ui
                    .add_sized(
                        [ui.available_width(), 34.0],
                        egui::Button::new(
                            RichText::new("Tất cả 5 LCD").strong().color(if selected {
                                Color32::BLACK
                            } else {
                                ACCENT
                            }),
                        )
                        .fill(if selected {
                            ACCENT
                        } else {
                            Color32::from_rgb(28, 35, 45)
                        }),
                    )
                    .clicked()
                {
                    self.lcd_selected = crate::lian_lcd::LCDS.len();
                }
            });

            cols[1].horizontal(|ui| {
                for n in 0..3 {
                    let (rect, _) = ui.allocate_exact_size(vec2(96.0, 170.0), egui::Sense::hover());
                    let center = rect.center();
                    ui.painter()
                        .rect_filled(rect, 14.0, Color32::from_rgb(12, 17, 24));
                    ui.painter()
                        .rect_stroke(rect, 14.0, Stroke::new(1.0_f32, BORDER));
                    ui.painter().circle_stroke(
                        center,
                        37.0,
                        Stroke::new(3.0_f32, ACCENT.gamma_multiply(0.75)),
                    );
                    ui.painter()
                        .circle_filled(center, 27.0, Color32::from_rgb(31, 39, 50));
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        format!("LCD\n{}", n + 1),
                        egui::FontId::proportional(13.0),
                        Color32::WHITE,
                    );
                }
            });

            card(&mut cols[2], |ui| {
                title(ui, "Màn hình");
                let selected_name = crate::lian_lcd::LCDS
                    .get(self.lcd_selected)
                    .map(|v| v.1)
                    .unwrap_or("Tất cả TL LCD");
                ui.label(RichText::new(selected_name).size(18.0).strong());
                ui.label(
                    RichText::new("400 × 400 · ảnh và GIF động")
                        .small()
                        .color(DIM),
                );
                ui.add_space(8.0);
                ui.add(egui::Slider::new(&mut self.lcd_brightness, 0..=100).text("Độ sáng"));
                egui::ComboBox::from_label("Xoay màn hình")
                    .selected_text(format!("{}°", self.lcd_rotation as u16 * 90))
                    .show_ui(ui, |ui| {
                        for (value, label) in [(0, "0°"), (1, "90°"), (2, "180°"), (3, "270°")]
                        {
                            ui.selectable_value(&mut self.lcd_rotation, value, label);
                        }
                    });
                ui.add_space(7.0);
                let busy = self.lcd_job.is_some();
                ui.add_enabled_ui(!busy, |ui| {
                    if primary_button(ui, "Chọn ảnh cho LCD").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Ảnh", &["jpg", "jpeg", "png", "webp", "bmp", "gif"])
                            .pick_file()
                        {
                            let target = crate::lian_lcd::LCDS
                                .get(self.lcd_selected)
                                .map(|v| v.0.to_owned());
                            let is_gif = path
                                .extension()
                                .and_then(|v| v.to_str())
                                .is_some_and(|v| v.eq_ignore_ascii_case("gif"));
                            let speed = self.lcd_speed;
                            if is_gif {
                                self.start_lcd_job("Đang chuẩn bị GIF…", move || {
                                    crate::lian_lcd::play_gif(target, path, speed)
                                });
                            } else {
                                self.start_lcd_job(
                                    "Đang gửi ảnh tới TL LCD…",
                                    move || crate::lian_lcd::apply_image(target.as_deref(), &path),
                                );
                            }
                        }
                    }
                    if ui.button("Áp dụng độ sáng & xoay").clicked() {
                        let target = crate::lian_lcd::LCDS
                            .get(self.lcd_selected)
                            .map(|v| v.0.to_owned());
                        let brightness = self.lcd_brightness;
                        let rotation = self.lcd_rotation;
                        self.start_lcd_job("Đang cấu hình màn hình…", move || {
                            crate::lian_lcd::configure(target.as_deref(), brightness, rotation)
                        });
                    }
                });
                if busy {
                    ui.spinner();
                }
                if !self.lcd_note.is_empty() {
                    ui.label(RichText::new(&self.lcd_note).small().color(
                        if self.lcd_note.starts_with("Lỗi") {
                            BAD
                        } else {
                            GOOD
                        },
                    ));
                }
            });
        });

        ui.add_space(6.0);
        let mut start_effect = None;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    title(ui, "Thư viện hiệu ứng LCD");
                    ui.label(
                        RichText::new("Hiệu ứng dựng sẵn, phát cục bộ và không cần tải mạng")
                            .color(DIM),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("■ Dừng nội dung động").clicked() {
                        crate::lian_lcd::stop_animation();
                        self.lcd_note = "Đã dừng nội dung động".into();
                    }
                });
            });
            ui.add_space(8.0);
            ui.columns(4, |cols| {
                for (column, (name, subtitle, colors)) in cols.iter_mut().zip([
                    (
                        "Neon Orbit",
                        "Quỹ đạo neon",
                        (
                            Color32::from_rgb(34, 211, 238),
                            Color32::from_rgb(168, 85, 247),
                        ),
                    ),
                    (
                        "Pulse Rings",
                        "Vòng sáng lan tỏa",
                        (ACCENT, Color32::from_rgb(249, 115, 22)),
                    ),
                    (
                        "Aurora",
                        "Cực quang mềm",
                        (
                            Color32::from_rgb(52, 211, 153),
                            Color32::from_rgb(59, 130, 246),
                        ),
                    ),
                    (
                        "Cyber Grid",
                        "Lưới cyber",
                        (
                            Color32::from_rgb(236, 72, 153),
                            Color32::from_rgb(99, 102, 241),
                        ),
                    ),
                ]) {
                    let selected = self.lcd_effect == name;
                    let frame = egui::Frame::none()
                        .fill(if selected {
                            Color32::from_rgb(31, 40, 49)
                        } else {
                            Color32::from_rgb(16, 21, 28)
                        })
                        .stroke(Stroke::new(
                            if selected { 1.5_f32 } else { 1.0_f32 },
                            if selected { ACCENT } else { BORDER },
                        ))
                        .rounding(12.0)
                        .inner_margin(Margin::same(10.0));
                    let response = frame
                        .show(column, |ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 72.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .rect_filled(rect, 9.0, colors.0.gamma_multiply(0.18));
                            for ring in 0..4 {
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    10.0 + ring as f32 * 8.0,
                                    Stroke::new(
                                        2.0_f32,
                                        if ring % 2 == 0 { colors.0 } else { colors.1 }
                                            .gamma_multiply(0.8),
                                    ),
                                );
                            }
                            ui.label(RichText::new(name).strong().color(Color32::WHITE));
                            ui.label(RichText::new(subtitle).small().color(DIM));
                        })
                        .response;
                    if response.interact(egui::Sense::click()).clicked() {
                        self.lcd_effect = name.into();
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut self.lcd_speed, 1..=100).text("Tốc độ"));
                if primary_button(ui, "Phát hiệu ứng đã chọn").clicked() {
                    start_effect = Some(self.lcd_effect.clone());
                }
                if ui.button("Chọn GIF riêng…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("GIF động", &["gif"])
                        .pick_file()
                    {
                        let target = crate::lian_lcd::LCDS
                            .get(self.lcd_selected)
                            .map(|v| v.0.to_owned());
                        let speed = self.lcd_speed;
                        self.start_lcd_job("Đang tối ưu GIF cho LCD…", move || {
                            crate::lian_lcd::play_gif(target, path, speed)
                        });
                    }
                }
            });
        });
        if let Some(effect) = start_effect {
            let target = crate::lian_lcd::LCDS
                .get(self.lcd_selected)
                .map(|v| v.0.to_owned());
            let speed = self.lcd_speed;
            self.start_lcd_job("Đang dựng hiệu ứng LCD…", move || {
                crate::lian_lcd::play_effect(target, effect, speed)
            });
        }

        card(ui, |ui| {
            title(ui, "Tối ưu tài nguyên");
            ui.label(RichText::new("Khung hình được mã hóa một lần, giữ kết nối WinUSB khi phát và giới hạn 180 khung/GIF. Dừng hiệu ứng sẽ giải phóng luồng và thiết bị ngay; LED và PWM vẫn hoàn toàn tách biệt.").color(DIM));
        });
    }

    fn display_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            title(ui, "Hiển thị");
            let r = ui
                .add(egui::Slider::new(&mut self.cfg.level, 0..=100).text("Độ sáng (thử nghiệm)"));
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                self.save();
            }

            ui.collapsing("Nâng cao: video khi bật nguồn và khi chờ", |ui| {
                let mut changed = false;
                changed |= combo(
                    ui,
                    "Khi bật nguồn",
                    &mut self.cfg.poweron,
                    &self.state.files,
                    config::DEFAULT_POWERON,
                );
                changed |= combo(
                    ui,
                    "Khi chờ",
                    &mut self.cfg.standby,
                    &self.state.files,
                    config::DEFAULT_STANDBY,
                );
                if changed {
                    self.save();
                }
            });
        });
    }

    fn device_card(&self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            title(ui, "Thiết bị");
            match &self.state.info {
                Some(i) => {
                    info_row(ui, "Model", &i.model);
                    info_row(ui, "Phiên bản firmware", &i.firmware);
                    info_row(ui, "Độ phân giải", &i.resolution);
                    info_row(ui, "Số serial", &i.serial);
                    info_row(ui, "Hệ điều hành", &format!("{} {}", i.os, i.kernel));
                }
                None => {
                    ui.label(RichText::new("Chưa có thông tin.").color(DIM));
                }
            }
        });
    }

    fn settings_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            title(ui, "Cài đặt");
            let mut auto = self.autostart;
            if ui
                .checkbox(&mut auto, "Tự khởi động cùng Windows")
                .changed()
            {
                match autostart::set(auto) {
                    Ok(()) => {
                        self.autostart = auto;
                        self.cfg.autostart = auto;
                        self.notice.clear();
                        self.save();
                    }
                    Err(e) => self.notice = format!("Không đổi được tự khởi động: {e}"),
                }
            }
            if ui
                .checkbox(&mut self.cfg.check_updates, "Tự kiểm tra cập nhật")
                .changed()
            {
                self.save();
            }
        });
    }

    fn update_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            let up = &self.state.update;
            title(ui, "Cập nhật");
            ui.label(format!(
                "Phiên bản hiện tại: v{}",
                env!("CARGO_PKG_VERSION")
            ));
            if !up.status.is_empty() {
                ui.label(RichText::new(&up.status).color(DIM));
            }
            if up.busy {
                ui.add(egui::ProgressBar::new(up.progress).show_percentage());
            } else if up.available {
                ui.label(
                    RichText::new(format!("Có bản mới: {}", up.latest))
                        .color(GOOD)
                        .strong(),
                );
                if !up.notes.is_empty() {
                    ui.label(RichText::new(short(&up.notes, 300)).small().color(DIM));
                }
                if primary_button(ui, "Cập nhật ngay").clicked() {
                    config::send_command("update");
                }
            }
            if !up.busy && ui.button("Kiểm tra cập nhật").clicked() {
                config::send_command("check");
            }
            if update::DEFAULT_REPO.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Kho GitHub (tên-người-dùng/tên-repo):")
                        .small()
                        .color(DIM),
                );
                let r = ui.text_edit_singleline(&mut self.cfg.repo);
                if r.lost_focus() {
                    self.save();
                }
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(job) = &self.lcd_job {
            match job.try_recv() {
                Ok(result) => {
                    self.lcd_note = result.unwrap_or_else(|error| format!("Lỗi: {error}"));
                    self.lcd_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.lcd_note = "Lỗi: tác vụ LCD bị gián đoạn".into();
                    self.lcd_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
            }
        }
        if let Some(rx) = &self.wallpaper_query {
            match rx.try_recv() {
                Ok(Ok(active)) => {
                    self.wallpaper = Some(active);
                    self.wallpaper_note.clear();
                    self.wallpaper_query = None;
                }
                Ok(Err(e)) => {
                    self.wallpaper = None;
                    self.wallpaper_note = e;
                    self.wallpaper_query = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.wallpaper_note = "Kết nối bị gián đoạn".into();
                    self.wallpaper_query = None;
                }
                _ => (),
            }
        }
        if let Some(job) = &self.media_job {
            match job.try_recv() {
                Ok(result) => {
                    self.media_note = result.unwrap_or_else(|e| format!("Lỗi: {e}"));
                    self.clips.clear();
                    self.media_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.media_note = "Tác vụ media bị gián đoạn".into();
                    self.media_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.assets_ready.try_recv().is_ok() {
            self.clips.clear();
        }
        if self.last_read.elapsed() >= Duration::from_millis(1000) {
            if let Some(s) = config::load_opt::<State>(&config::state_path()) {
                if s.update.restart
                    && s.version == env!("CARGO_PKG_VERSION")
                    && config::now_ms().saturating_sub(s.updated_ms) < 7000
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if s.files != self.state.files && !s.files.is_empty() {
                    if let Some(cfg) = config::load_opt::<Config>(&config::config_path()) {
                        let missing = |name: &str| {
                            !s.files.iter().any(|p| p.rsplit('/').next() == Some(name))
                        };
                        if missing(&self.full) {
                            self.full = cfg.playing.clone();
                        }
                        if missing(&self.carousel) {
                            self.carousel = cfg.playing.clone();
                        }
                        if self.draft.split
                            && (missing(&self.draft.left) || missing(&self.draft.right))
                        {
                            self.draft = cfg.layout.clone();
                        }
                        self.cfg = cfg;
                    }
                }
                self.state = s;
            }
            if let Some(id) =
                config::load_opt::<String>(&config::data_dir().join("giphy-item.json"))
            {
                let _ = std::fs::remove_file(config::data_dir().join("giphy-item.json"));
                self.gif_id = Some(id.clone());
                if self.media_job.is_none() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.media_job = Some(rx);
                    self.media_note = "Đang tải, chuyển đổi và gửi GIF tới PANORAMA…".into();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::giphy::import_gif(&id));
                    });
                }
            }
            self.last_read = Instant::now();
        }

        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(if ctx.screen_rect().width() >= 1050.0 {
                202.0
            } else {
                138.0
            })
            .frame(egui::Frame::none().fill(SIDEBAR).inner_margin(14.0))
            .show(ctx, |ui| {
                ui.add_space(10.0);
                let tex = self
                    .logo
                    .get_or_insert_with(|| {
                        let logo =
                            image::load_from_memory(include_bytes!("../../assets/kanali-logo.png"))
                                .expect("logo")
                                .into_rgba8();
                        ui.ctx().load_texture(
                            "kanali-logo",
                            egui::ColorImage::from_rgba_unmultiplied(
                                [logo.width() as usize, logo.height() as usize],
                                logo.as_raw(),
                            ),
                            egui::TextureOptions::LINEAR,
                        )
                    })
                    .clone();
                ui.horizontal(|ui| {
                    ui.image((tex.id(), vec2(38., 38.)));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("KANALI")
                                .size(22.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new("CONTROL STUDIO")
                                .small()
                                .strong()
                                .color(ACCENT),
                        );
                    });
                });
                ui.add_space(28.0);
                for page in [Page::Lighting, Page::Home, Page::Panorama, Page::Settings] {
                    let active = self.page == page;
                    let label = RichText::new(page.title()).strong().color(if active {
                        Color32::BLACK
                    } else {
                        DIM
                    });
                    if ui
                        .add_sized(
                            [ui.available_width(), 42.0],
                            egui::Button::new(label)
                                .fill(if active { ACCENT } else { Color32::TRANSPARENT })
                                .stroke(if active {
                                    Stroke::NONE
                                } else {
                                    Stroke::new(1.0_f32, Color32::TRANSPARENT)
                                })
                                .rounding(10.0),
                        )
                        .clicked()
                    {
                        self.page = page;
                        self.scroll_top = true;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(DIM),
                    );
                    let online = self.alive() && self.state.connected;
                    ui.label(
                        RichText::new(if online {
                            "PANORAMA online"
                        } else {
                            "PANORAMA offline"
                        })
                        .small()
                        .color(if online { GOOD } else { DIM }),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                if self.page == Page::Panorama {self.panorama_header(ui);} else {self.header(ui); }
                let mut scroll=egui::ScrollArea::vertical().id_salt((self.page,self.display_tab));
                if self.scroll_top { scroll=scroll.vertical_scroll_offset(0.0); self.scroll_top=false; }
                scroll.show(ui, |ui| {
                    if matches!(self.page, Page::Home | Page::Panorama) {
                        self.status_card(ui);
                    }
                    match self.page {
                        Page::Lighting => self.lighting_page(ui),
                        Page::Home => {
                            self.home_hero(ui);
                            self.home_dashboard(ui);
                            self.telemetry_detail(ui);
                            self.device_card(ui);
                        }
                        Page::Panorama => {
                            self.panorama(ui);
                        }
                        Page::Settings => {
                            self.settings_card(ui);
                            self.update_card(ui);
                            ui.label(RichText::new("Đóng cửa sổ vẫn giữ màn hình hoạt động. Để thoát hẳn, dùng biểu tượng ở khay hệ thống.").small().color(DIM));
                        }
                    }
                });
            });

        ctx.request_repaint_after(if self.page == Page::Home {
            Duration::from_millis(100)
        } else {
            Duration::from_millis(1000)
        });
    }
}
