//! 窗口内吉祥物：clawd / deepy 的逐帧动画、状态联动与点击反应。
//!
//! 素材是按状态切好的横向 PNG 条（每条高 112px，每帧 112×112），用 `include_bytes!`
//! 打进 exe，启动时解码成一张张贴图。动画器 [`MascotAnim`] 是纯逻辑，不依赖 egui，
//! 所以状态联动、点击轮换、一次性动画都能在单测里验证。

use std::collections::BTreeMap;

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Rect, Sense, TextureHandle, TextureOptions, pos2,
};

use crate::engine::TypingState;

/// 逻辑帧尺寸（像素）。
/// 单张贴图的最大边（保守取 2048，低于主流 GPU 的 4096/8192 上限）。
const MAX_TEXTURE_SIDE: usize = 2048;
/// 逻辑帧尺寸（像素）。
pub const FRAME_PX: usize = 112;
/// clawd 每帧停留时长（毫秒）。
pub const CLAWD_FRAME_MS: u64 = 80;
/// deepy 每帧停留时长（毫秒）。
pub const DEEPY_FRAME_MS: u64 = 50;
/// 待机时轮换姿态的间隔（毫秒）。
pub const IDLE_ROTATE_MS: u64 = 2200;
/// 工作姿态之间轮换的间隔（毫秒）。
pub const VARIANT_MS: u64 = 3200;

/// 两套吉祥物。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MascotKind {
    Clawd,
    Deepy,
}

impl MascotKind {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Clawd => "clawd",
            Self::Deepy => "deepy",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        if s == "deepy" {
            Self::Deepy
        } else {
            Self::Clawd
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Clawd => "Clawd",
            Self::Deepy => "Deepy",
        }
    }

    pub fn frame_ms(self) -> u64 {
        match self {
            Self::Clawd => CLAWD_FRAME_MS,
            Self::Deepy => DEEPY_FRAME_MS,
        }
    }

    /// 待机时轮换的状态名。
    pub fn idle_states(self) -> &'static [&'static str] {
        match self {
            Self::Clawd => &["idle", "idle-wave", "idle-look"],
            Self::Deepy => &["idle", "idle-spout", "idle-look"],
        }
    }

    /// 点击时依次轮换的一次性反应。
    pub fn click_states(self) -> &'static [&'static str] {
        match self {
            Self::Clawd => &["tickle", "happy", "notification", "music"],
            Self::Deepy => &["tickle", "poke-left", "poke-right", "happy"],
        }
    }

    /// 某状态的帧数（素材清单）。
    pub fn frame_count(self, name: &str) -> Option<usize> {
        let n = match (self, name) {
            (Self::Clawd, "idle") => 24,
            (Self::Clawd, "idle-wave") => 12,
            (Self::Clawd, "idle-look") => 31,
            (Self::Clawd, "idle-laptop") => 43,
            (Self::Clawd, "thinking") => 48,
            (Self::Clawd, "happy") => 32,
            (Self::Clawd, "error") => 24,
            (Self::Clawd, "sleeping") => 32,
            (Self::Clawd, "conducting") => 24,
            (Self::Clawd, "tickle") => 16,
            (Self::Clawd, "music") => 16,
            (Self::Clawd, "notification") => 16,
            (Self::Clawd, "waking") => 12,
            (Self::Clawd, "compacting") => 20,
            (Self::Deepy, "idle") => 48,
            (Self::Deepy, "idle-spout") => 64,
            (Self::Deepy, "idle-look") => 68,
            (Self::Deepy, "sleeping") => 64,
            (Self::Deepy, "thinking") => 48,
            (Self::Deepy, "happy") => 52,
            (Self::Deepy, "conducting") => 48,
            (Self::Deepy, "error") => 48,
            (Self::Deepy, "building") => 48,
            (Self::Deepy, "tickle") => 48,
            (Self::Deepy, "poke-left") => 40,
            (Self::Deepy, "poke-right") => 40,
            (Self::Deepy, "music") => 32,
            (Self::Deepy, "notification") => 32,
            (Self::Deepy, "waking") => 30,
            (Self::Deepy, "compacting") => 56,
            _ => return None,
        };
        Some(n)
    }
}

/// 把引擎状态归成吉祥物的情绪档。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Idle,
    Countdown,
    Typing,
    Paused,
    Finished,
    Failed,
}

impl Mood {
    pub fn from_state(state: TypingState) -> Self {
        match state {
            TypingState::Countdown => Self::Countdown,
            TypingState::Typing => Self::Typing,
            TypingState::Paused => Self::Paused,
            TypingState::Finished => Self::Finished,
            TypingState::Failed => Self::Failed,
            TypingState::Idle | TypingState::Stopped => Self::Idle,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Oneshot {
    name: &'static str,
    start_ms: u64,
    dur_ms: u64,
    from_click: bool,
}

/// 吉祥物动画器：给定时间戳，算出此刻该画哪一帧。
#[derive(Clone, Debug)]
pub struct MascotAnim {
    kind: MascotKind,
    mood: Mood,
    oneshot: Option<Oneshot>,
    idle_step: usize,
    idle_next_ms: Option<u64>,
    variant_step: usize,
    variant_next_ms: Option<u64>,
    clicks: usize,
}

impl MascotAnim {
    pub fn new(kind: MascotKind) -> Self {
        Self {
            kind,
            mood: Mood::Idle,
            oneshot: None,
            idle_step: 0,
            idle_next_ms: None,
            variant_step: 0,
            variant_next_ms: None,
            clicks: 0,
        }
    }

    pub fn kind(&self) -> MascotKind {
        self.kind
    }

    pub fn mood(&self) -> Mood {
        self.mood
    }

    /// 切换素材集：保留情绪，清掉正在播的一次性动画。
    pub fn set_kind(&mut self, kind: MascotKind, now_ms: u64) {
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        self.oneshot = None;
        self.variant_step = 0;
        self.variant_next_ms = Some(now_ms.saturating_add(VARIANT_MS));
        self.idle_step = 0;
        self.idle_next_ms = Some(now_ms.saturating_add(IDLE_ROTATE_MS));
    }

    /// 同步引擎状态。进入 Finished 时播一次 happy；其它状态清掉状态型一次性动画。
    pub fn set_mood(&mut self, mood: Mood, now_ms: u64) {
        if self.mood == mood {
            return;
        }
        self.mood = mood;
        self.variant_step = 0;
        self.variant_next_ms = Some(now_ms.saturating_add(VARIANT_MS));
        if let Some(o) = self.oneshot
            && !o.from_click
        {
            self.oneshot = None;
        }
        if mood == Mood::Finished {
            self.start_oneshot("happy", now_ms, false);
        }
    }

    /// 点击吉祥物：按下一次点击反应，播完回到当前情绪。
    pub fn click(&mut self, now_ms: u64) -> &'static str {
        let cycle = self.kind.click_states();
        let name = cycle[self.clicks % cycle.len()];
        self.clicks = self.clicks.wrapping_add(1);
        self.start_oneshot(name, now_ms, true);
        name
    }

    fn start_oneshot(&mut self, name: &'static str, now_ms: u64, from_click: bool) {
        let frames = self.kind.frame_count(name).unwrap_or(1) as u64;
        self.oneshot = Some(Oneshot {
            name,
            start_ms: now_ms,
            dur_ms: frames * self.kind.frame_ms(),
            from_click,
        });
    }

    /// 当前是否在播一次性动画（点中了就返回它）。
    pub fn active_oneshot(&self, now_ms: u64) -> Option<&'static str> {
        self.oneshot
            .filter(|o| now_ms < o.start_ms.saturating_add(o.dur_ms))
            .map(|o| o.name)
    }

    /// 算出此刻的状态名与帧号。未知状态回退到 idle。
    pub fn resolve(&mut self, now_ms: u64) -> (&'static str, usize) {
        let fm = self.kind.frame_ms();
        if let Some(o) = self.oneshot {
            if now_ms < o.start_ms.saturating_add(o.dur_ms) {
                let frames = self.kind.frame_count(o.name).unwrap_or(1);
                let idx = ((now_ms.saturating_sub(o.start_ms)) / fm) as usize % frames;
                return (o.name, idx);
            }
            self.oneshot = None;
        }
        let name: &'static str = match self.mood {
            Mood::Idle | Mood::Finished => {
                // Finished 的「happy」是一次性动画（set_mood 时启动）；播完后回到待机轮播。
                let list = self.kind.idle_states();
                self.step_rotation(Rotation::Idle, now_ms, list.len());
                list[self.idle_step % list.len()]
            }
            Mood::Countdown => "thinking",
            Mood::Typing => match self.kind {
                MascotKind::Clawd => {
                    let list = ["idle-laptop", "conducting"];
                    self.step_rotation(Rotation::Variant, now_ms, list.len());
                    list[self.variant_step % list.len()]
                }
                MascotKind::Deepy => "conducting",
            },
            Mood::Paused => {
                let list = ["sleeping", "idle-look"];
                self.step_rotation(Rotation::Variant, now_ms, list.len());
                list[self.variant_step % list.len()]
            }
            Mood::Failed => "error",
        };
        let name = if self.kind.frame_count(name).is_some() {
            name
        } else {
            "idle"
        };
        let frames = self.kind.frame_count(name).unwrap_or(1);
        let idx = ((now_ms / fm) as usize) % frames;
        (name, idx)
    }

    fn step_rotation(&mut self, which: Rotation, now_ms: u64, len: usize) {
        if len <= 1 {
            return;
        }
        let (step, next) = match which {
            Rotation::Idle => (&mut self.idle_step, &mut self.idle_next_ms),
            Rotation::Variant => (&mut self.variant_step, &mut self.variant_next_ms),
        };
        let interval = match which {
            Rotation::Idle => IDLE_ROTATE_MS,
            Rotation::Variant => VARIANT_MS,
        };
        match *next {
            None => *next = Some(now_ms.saturating_add(interval)),
            Some(t) if now_ms >= t => {
                *step = step.wrapping_add(1);
                // 跳帧太多也只前进一步，避免节拍器追赶造成闪动
                *next = Some(now_ms.saturating_add(interval));
            }
            Some(_) => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Rotation {
    Idle,
    Variant,
}

// ------------------------------------------------------------------ 贴图加载

struct Strip {
    /// 贴图分页：GPU 单边上限通常是 2048，超过就按帧切成多张。
    pages: Vec<TextureHandle>,
    frames: usize,
    /// 每帧在该页里的 UV 范围（u0, u1），v 总是 0..1。
    spans: Vec<(f32, f32)>,
}

/// 已解码的素材库：每个状态一张横条贴图。
pub struct MascotLib {
    clawd: BTreeMap<&'static str, Strip>,
    deepy: BTreeMap<&'static str, Strip>,
}

macro_rules! clawd_assets {
    ($($name:literal => $path:literal),* $(,)?) => {
        &[ $( (MascotKind::Clawd, $name, include_bytes!(concat!("../../assets/mascot/clawd/", $path)) as &'static [u8]) ),* ]
    };
}
macro_rules! deepy_assets {
    ($($name:literal => $path:literal),* $(,)?) => {
        &[ $( (MascotKind::Deepy, $name, include_bytes!(concat!("../../assets/mascot/deepy/", $path)) as &'static [u8]) ),* ]
    };
}

static CLAWD_ASSETS: &[(MascotKind, &str, &[u8])] = clawd_assets! {
    "compacting" => "compacting.png", "conducting" => "conducting.png", "error" => "error.png",
    "happy" => "happy.png", "idle-laptop" => "idle-laptop.png", "idle-look" => "idle-look.png",
    "idle-wave" => "idle-wave.png", "idle" => "idle.png", "music" => "music.png",
    "notification" => "notification.png", "sleeping" => "sleeping.png", "thinking" => "thinking.png",
    "tickle" => "tickle.png", "waking" => "waking.png",
};
static DEEPY_ASSETS: &[(MascotKind, &str, &[u8])] = deepy_assets! {
    "building" => "building.png", "compacting" => "compacting.png", "conducting" => "conducting.png",
    "error" => "error.png", "happy" => "happy.png", "idle-look" => "idle-look.png",
    "idle-spout" => "idle-spout.png", "idle" => "idle.png", "music" => "music.png",
    "notification" => "notification.png", "poke-left" => "poke-left.png", "poke-right" => "poke-right.png",
    "sleeping" => "sleeping.png", "thinking" => "thinking.png", "tickle" => "tickle.png",
    "waking" => "waking.png",
};

impl MascotLib {
    /// 解码全部素材并上传贴图。单张失败只跳过那一张，其它照常可用。
    pub fn load(ctx: &egui::Context) -> Self {
        let mut lib = Self {
            clawd: BTreeMap::new(),
            deepy: BTreeMap::new(),
        };
        for &(kind, name, bytes) in CLAWD_ASSETS.iter().chain(DEEPY_ASSETS.iter()) {
            let Some((w, h, rgba)) = decode_rgba(bytes) else {
                continue;
            };
            if h != FRAME_PX || w < FRAME_PX || w % FRAME_PX != 0 {
                continue;
            }
            let frames = w / FRAME_PX;
            let per_page = (MAX_TEXTURE_SIDE / FRAME_PX).max(1);
            let mut pages = Vec::new();
            let mut spans = Vec::new();
            let mut first = 0;
            while first < frames {
                let count = per_page.min(frames - first);
                let pw = count * FRAME_PX;
                let mut page = vec![0u8; pw * FRAME_PX * 4];
                for row in 0..FRAME_PX {
                    let src = ((row * w) + first * FRAME_PX) * 4;
                    let dst = row * pw * 4;
                    page[dst..dst + pw * 4].copy_from_slice(&rgba[src..src + pw * 4]);
                }
                let image = ColorImage::from_rgba_unmultiplied([pw, FRAME_PX], &page);
                let tex = ctx.load_texture(
                    format!("mascot/{}/{}/{first}", kind.slug(), name),
                    image,
                    TextureOptions::LINEAR,
                );
                let eps = 0.5 / pw as f32;
                for k in 0..count {
                    let u0 = k as f32 / count as f32 + eps;
                    let u1 = (k + 1) as f32 / count as f32 - eps;
                    spans.push((u0, u1));
                }
                pages.push(tex);
                first += count;
            }
            let strip = Strip {
                pages,
                frames,
                spans,
            };
            match kind {
                MascotKind::Clawd => {
                    lib.clawd.insert(name, strip);
                }
                MascotKind::Deepy => {
                    lib.deepy.insert(name, strip);
                }
            }
        }
        lib
    }

    pub fn loaded_states(&self, kind: MascotKind) -> usize {
        match kind {
            MascotKind::Clawd => self.clawd.len(),
            MascotKind::Deepy => self.deepy.len(),
        }
    }

    pub fn frames(&self, kind: MascotKind, name: &str) -> Option<usize> {
        self.strip(kind, name).map(|s| s.frames)
    }

    pub fn has(&self, kind: MascotKind, name: &str) -> bool {
        self.strip(kind, name).is_some()
    }

    fn strip(&self, kind: MascotKind, name: &str) -> Option<&Strip> {
        match kind {
            MascotKind::Clawd => self.clawd.get(name),
            MascotKind::Deepy => self.deepy.get(name),
        }
    }

    /// 在 `rect` 里画出 `name` 的第 `index` 帧。缺素材返回 false。
    pub fn paint(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        kind: MascotKind,
        name: &str,
        index: usize,
        tint: Color32,
    ) -> bool {
        let Some(strip) = self.strip(kind, name) else {
            return false;
        };
        if strip.frames == 0 || strip.pages.is_empty() {
            return false;
        }
        let idx = index % strip.frames;
        let per_page = MAX_TEXTURE_SIDE / FRAME_PX;
        let page = idx / per_page;
        let Some(tex) = strip.pages.get(page) else {
            return false;
        };
        let Some(&(u0, u1)) = strip.spans.get(idx) else {
            return false;
        };
        let uv = Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0));
        painter.image(tex.id(), rect, uv, tint);
        true
    }
}

/// 解码 PNG 为 RGBA8（8bit）。失败返回 None。
fn decode_rgba(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let w = info.width as usize;
    let h = info.height as usize;
    let n = w.checked_mul(h)?;
    let mut rgba = Vec::with_capacity(n * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(&buf[..n * 4]),
        png::ColorType::Rgb => {
            for px in buf[..n * 3].as_chunks::<3>().0 {
                rgba.extend_from_slice(px);
                rgba.push(255);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in buf[..n * 2].as_chunks::<2>().0 {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in &buf[..n] {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => return None,
    }
    Some((w, h, rgba))
}

/// 画吉祥物：返回 (响应, 实际绘制的状态名)。响应带点击，用于触发一次性反应。
///
/// 命中沿用 egui 自带裁剪（只认吉祥物自身矩形），并尊重窗口中真正可见的裁剪区：
/// 被滚出视野或窗口最小化时不绘制、不响应点击。
pub fn draw(
    ui: &mut egui::Ui,
    lib: &MascotLib,
    anim: &mut MascotAnim,
    now_ms: u64,
    size: f32,
    bg: Option<Color32>,
) -> (egui::Response, &'static str) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), Sense::click());
    let visible = ui.is_rect_visible(rect) && ui.clip_rect().intersects(rect);
    if !visible {
        return (response, "idle");
    }
    let (name, index) = anim.resolve(now_ms);
    let painter = ui.painter_at(rect);
    if let Some(bg) = bg {
        let r = CornerRadius::same((size * 0.21).round().clamp(0.0, 255.0) as u8);
        painter.rect_filled(rect.shrink(size * 0.02), r, bg);
    }
    let kind = anim.kind();
    if !lib.paint(&painter, rect, kind, name, index, Color32::WHITE) {
        // 素材缺失时画一个淡淡的占位圆点，保证布局稳定
        painter.circle_filled(rect.center(), rect.width() * 0.3, crate::ui::theme::muted());
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (response, name)
}

/// 供界面读取「这个矩形里此刻画的是哪一帧」——悬停提示等用途。
pub fn describe_state(kind: MascotKind, name: &str) -> String {
    let label = match name {
        "idle" => "待机",
        "idle-wave" => "挥手打招呼",
        "idle-look" => "东张西望",
        "idle-spout" => "喷水花",
        "idle-laptop" => "敲键盘",
        "thinking" => "思考中",
        "conducting" => "指挥节奏",
        "sleeping" => "打盹",
        "happy" => "开心",
        "error" => "出错垂头",
        "tickle" => "被挠痒",
        "poke-left" | "poke-right" => "被戳",
        "music" => "哼歌",
        "notification" => "竖起耳朵",
        "waking" => "醒来",
        "compacting" => "整理中",
        "building" => "搭建中",
        _ => "待机",
    };
    format!("{} · {}", kind.display_name(), label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mood_maps_engine_states() {
        assert_eq!(Mood::from_state(TypingState::Idle), Mood::Idle);
        assert_eq!(Mood::from_state(TypingState::Stopped), Mood::Idle);
        assert_eq!(Mood::from_state(TypingState::Countdown), Mood::Countdown);
        assert_eq!(Mood::from_state(TypingState::Typing), Mood::Typing);
        assert_eq!(Mood::from_state(TypingState::Paused), Mood::Paused);
        assert_eq!(Mood::from_state(TypingState::Finished), Mood::Finished);
        assert_eq!(Mood::from_state(TypingState::Failed), Mood::Failed);
    }

    #[test]
    fn idle_rotates_between_poses() {
        let mut a = MascotAnim::new(MascotKind::Clawd);
        assert_eq!(a.resolve(0).0, "idle");
        // 2.2 秒后切到 idle-wave
        assert_eq!(a.resolve(IDLE_ROTATE_MS).0, "idle-wave");
        assert_eq!(a.resolve(IDLE_ROTATE_MS * 2).0, "idle-look");
        assert_eq!(a.resolve(IDLE_ROTATE_MS * 3).0, "idle");
    }

    #[test]
    fn state_mood_picks_expected_states() {
        let mut a = MascotAnim::new(MascotKind::Clawd);
        a.set_mood(Mood::Countdown, 0);
        assert_eq!(a.resolve(0).0, "thinking");
        a.set_mood(Mood::Typing, 0);
        assert_eq!(a.resolve(0).0, "idle-laptop");
        assert_eq!(a.resolve(VARIANT_MS).0, "conducting");
        a.set_mood(Mood::Paused, 5000);
        assert_eq!(a.resolve(5000).0, "sleeping");
        assert_eq!(a.resolve(5000 + VARIANT_MS).0, "idle-look");
        a.set_mood(Mood::Failed, 9000);
        assert_eq!(a.resolve(9000).0, "error");
    }

    #[test]
    fn deepy_uses_own_state_names() {
        let mut a = MascotAnim::new(MascotKind::Deepy);
        assert_eq!(a.resolve(0).0, "idle");
        a.set_mood(Mood::Countdown, 0);
        assert_eq!(a.resolve(0).0, "thinking");
        a.set_mood(Mood::Typing, 0);
        assert_eq!(a.resolve(100).0, "conducting");
        a.set_mood(Mood::Idle, 200);
        assert_eq!(a.resolve(IDLE_ROTATE_MS + 200).0, "idle-spout");
        // 缺 idle-laptop / idle-wave：绝不返回 clawd 专属状态
        for t in (0..20000).step_by(250) {
            let (name, _) = a.resolve(t);
            assert!(
                MascotKind::Deepy.frame_count(name).is_some(),
                "unknown deepy state {name}"
            );
        }
    }

    #[test]
    fn finished_plays_happy_once_then_returns_idle() {
        let mut a = MascotAnim::new(MascotKind::Clawd);
        a.set_mood(Mood::Finished, 1000);
        assert_eq!(a.resolve(1000), ("happy", 0));
        // 32 帧 × 80ms = 2560ms
        assert_eq!(a.resolve(1000 + 80 * 10), ("happy", 10));
        assert_eq!(a.active_oneshot(1000 + 1000), Some("happy"));
        // 播完后回到待机
        assert_eq!(a.resolve(1000 + 2560).0, "idle");
        assert_eq!(a.active_oneshot(1000 + 2560), None);
    }

    #[test]
    fn click_reaction_cycles_and_expires() {
        let mut a = MascotAnim::new(MascotKind::Clawd);
        a.set_mood(Mood::Typing, 0);
        let first = a.click(100);
        assert_eq!(first, "tickle");
        assert_eq!(a.resolve(100), ("tickle", 0));
        assert_eq!(a.resolve(100 + 80), ("tickle", 1));
        // tickle 16 帧 × 80ms = 1280ms，之后回到 idle-laptop
        assert_eq!(a.resolve(100 + 1280).0, "idle-laptop");
        assert_eq!(a.click(3000), "happy");
        assert_eq!(a.click(9000), "notification");
        assert_eq!(a.click(20000), "music");
        assert_eq!(a.click(40000), "tickle");
    }

    #[test]
    fn deepy_click_uses_poke_states() {
        let mut a = MascotAnim::new(MascotKind::Deepy);
        assert_eq!(a.click(0), "tickle");
        assert_eq!(a.click(5000), "poke-left");
        assert_eq!(a.click(10000), "poke-right");
        assert_eq!(a.click(15000), "happy");
    }

    #[test]
    fn switching_mascot_keeps_mood_and_clears_oneshot() {
        let mut a = MascotAnim::new(MascotKind::Clawd);
        a.set_mood(Mood::Paused, 0);
        a.click(10);
        a.set_kind(MascotKind::Deepy, 20);
        assert_eq!(a.mood(), Mood::Paused);
        assert_eq!(a.resolve(20).0, "sleeping");
    }

    #[test]
    fn frame_numbers_stay_in_range() {
        let mut a = MascotAnim::new(MascotKind::Clawd);
        for t in (0..500000u64).step_by(997) {
            let (name, idx) = a.resolve(t);
            let frames = MascotKind::Clawd.frame_count(name).expect("known state");
            assert!(idx < frames);
        }
    }

    #[test]
    fn frame_count_tables_are_complete() {
        assert_eq!(MascotKind::Clawd.frame_count("idle"), Some(24));
        assert_eq!(MascotKind::Clawd.frame_count("idle-laptop"), Some(43));
        assert_eq!(MascotKind::Deepy.frame_count("idle"), Some(48));
        assert_eq!(MascotKind::Deepy.frame_count("poke-left"), Some(40));
        assert_eq!(MascotKind::Clawd.frame_count("poke-left"), None);
        assert_eq!(MascotKind::Deepy.frame_count("idle-wave"), None);
    }
}
