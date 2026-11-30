//! 글꼴 설정과 기준선(baseline) 자동 보정.
//!
//! egui 는 한 줄 안에 서로 다른 글꼴(본문 글꼴, 고정폭 코드 글꼴, 코드 속 한글 대체 글꼴)이 섞이면
//! 글꼴마다 ascent(윗부분 높이)가 달라 기준선이 어긋난다. 그래서 실행 직후 각 글꼴의 기준선을
//! 실제로 측정하고, FontTweak 으로 본문 글꼴의 기준선에 맞춘다. 어떤 PC 의 어떤 글꼴이든 자동으로 맞는다.

use crate::render::bold_family;
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak, text::LayoutJob};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// 내장 글꼴: 마비노기 클래식 (넥슨 무료 글꼴, README 의 라이선스 메모 참고)
static MABINOGI: &[u8] = include_bytes!("../assets/Mabinogi_Classic_TTF.ttf");

pub const CHOICES: [&str; 2] = ["마비노기 클래식", "맑은 고딕"];

/// 기준선 보정값 (글꼴 크기 대비 비율)
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Tweaks {
    pub bold: f32,
    pub mono: f32,
    pub mono_kr: f32,
}

fn font_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(w) = std::env::var_os("WINDIR") {
        v.push(PathBuf::from(w).join("Fonts"));
    }
    v.push(PathBuf::from(r"C:\Windows\Fonts"));
    v.push(PathBuf::from("/usr/share/fonts/truetype/nanum"));
    v.push(PathBuf::from("/usr/share/fonts/truetype/dejavu"));
    v
}

/// 시스템 글꼴은 한 번만 읽고 프로그램이 끝날 때까지 공유 (여러 글꼴 목록에 써도 메모리 중복 없음)
fn system_font(names: &'static [&'static str]) -> Option<&'static [u8]> {
    static CACHE: OnceLock<std::sync::Mutex<Vec<(&'static str, Option<&'static [u8]>)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut c = cache.lock().unwrap();
    let key = names[0];
    if let Some((_, v)) = c.iter().find(|(k, _)| *k == key) {
        return *v;
    }
    let mut found = None;
    'outer: for d in font_dirs() {
        for n in names {
            if let Ok(b) = std::fs::read(d.join(n)) {
                found = Some(&*Box::leak(b.into_boxed_slice()));
                break 'outer;
            }
        }
    }
    c.push((key, found));
    found
}

fn data(bytes: &'static [u8], y_offset_factor: f32) -> Arc<FontData> {
    Arc::new(FontData::from_static(bytes).tweak(FontTweak { y_offset_factor, ..Default::default() }))
}

/// 글꼴 설치. 반환값: 한글 글꼴을 찾았는지
pub fn install(ctx: &egui::Context, choice: u8, t: Tweaks) -> bool {
    let mut fonts = FontDefinitions::default();
    let base_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let base_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let (regular, bold): (Option<&'static [u8]>, Option<&'static [u8]>) = if choice == 0 {
        // 마비노기 클래식은 굵은 글꼴이 따로 없어 같은 글꼴을 씀 (굵게는 색으로 구분)
        (Some(MABINOGI), Some(MABINOGI))
    } else {
        (system_font(&["malgun.ttf", "NanumGothic.ttf"]), system_font(&["malgunbd.ttf", "NanumGothicBold.ttf"]))
    };
    let ok = regular.is_some();

    let mut prop = base_prop.clone();
    let mut boldf = base_prop.clone();
    let mut mono = base_mono.clone();
    if let Some(r) = regular {
        fonts.font_data.insert("kr".into(), data(r, 0.0));
        prop.insert(0, "kr".into());
        // 코드 속 한글: 본문과 같은 글꼴을 쓰되 코드 글꼴 기준선에 맞춤
        fonts.font_data.insert("kr_mono".into(), data(r, t.mono_kr));
        mono.insert(0, "kr_mono".into());
    }
    if let Some(b) = bold.or(regular) {
        fonts.font_data.insert("kr_bold".into(), data(b, t.bold));
        boldf.insert(0, "kr_bold".into());
    }
    // 고정폭 영문 글꼴: Consolas(Windows) 가 있으면 사용, 없으면 egui 기본 Hack
    if let Some(c) = system_font(&["consola.ttf", "DejaVuSansMono.ttf"]) {
        fonts.font_data.insert("code".into(), data(c, t.mono));
        mono.insert(0, "code".into());
    } else if let Some(h) = fonts.font_data.get("Hack").cloned() {
        let mut h = (*h).clone();
        h.tweak.y_offset_factor = t.mono;
        fonts.font_data.insert("Hack".into(), Arc::new(h));
    }
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts.families.insert(bold_family(), boldf);
    ctx.set_fonts(fonts);
    ok
}

/// 한 글자를 그렸을 때 줄 위쪽에서 기준선까지의 거리(포인트)
fn baseline(ctx: &egui::Context, family: FontFamily, ch: &str) -> f32 {
    let job = LayoutJob::simple_singleline(ch.into(), FontId::new(100.0, family), Color32::WHITE);
    let g = ctx.fonts_mut(|f| f.layout_job(job));
    g.rows.first().and_then(|r| r.row.glyphs.first()).map(|gl| gl.pos.y).unwrap_or(0.0)
}

/// 보정 없이 설치된 상태에서 측정해 보정값을 계산
pub fn measure(ctx: &egui::Context) -> Tweaks {
    let body = baseline(ctx, FontFamily::Proportional, "a");
    let bold = baseline(ctx, bold_family(), "a");
    let mono = baseline(ctx, FontFamily::Monospace, "a");
    let mono_kr = baseline(ctx, FontFamily::Monospace, "가");
    // FontTweak 은 아래로 내리는 양 = (본문 기준선 - 해당 글꼴 기준선) / 글꼴 크기
    let t = Tweaks { bold: (body - bold) / 100.0, mono: (body - mono) / 100.0, mono_kr: (body - mono_kr) / 100.0 };
    if std::env::var_os("MDV_DEBUG").is_some() {
        eprintln!("baseline body={body} bold={bold} mono={mono} mono_kr={mono_kr} -> {t:?}");
    }
    t
}
