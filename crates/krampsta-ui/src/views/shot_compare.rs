//! The comparison's dialog (`shot_compare.rs`): an image's last commit and folder versions,
//! either one over the other cut by a slider, or side by side with what differs lit by a WGSL
//! shader that reads both from the element's own texture.

use std::sync::LazyLock;

use rune::{Color, Cx, El, ElementShader, ShaderSpec, col, row, text};
use rune_kit::{Dialog, Kit, SegmentedControl, Slider};

use crate::keys;
use crate::shot_compare::{CompareMode, Shown, THRESHOLD, Versions};
use crate::state::KrampstaApp;

/// Room left around the dialog, on each side.
const MARGIN: f32 = 24.0;
/// The images' room before its first layout is measured.
const FIRST_AREA: [f32; 2] = [900.0, 520.0];

/// Lights what differs between the element's two halves, the old version on the left and the
/// new on the right: each half shows its own image dimmed to grey, with the pixels that differ
/// from the other half's in red on the old side and green on the new. `rune_param(0)` is the
/// threshold, from 0 to 1 in any channel.
static DIFFERENCES: LazyLock<ShaderSpec> = LazyLock::new(|| {
    ShaderSpec::new(
        r"
        @fragment
        fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
            let left = in.uv.x < 0.5;
            let other = select(in.uv - vec2<f32>(0.5, 0.0), in.uv + vec2<f32>(0.5, 0.0), left);
            let own = rune_sample_srgb(in.uv);
            let them = rune_sample_srgb(other);
            let d = abs(own - them);
            let changed = max(max(d.r, d.g), max(d.b, d.a)) > rune_param(0u);
            let grey = vec3<f32>(dot(own.rgb, vec3<f32>(0.299, 0.587, 0.114)) * 0.4);
            let mark = select(vec3<f32>(0.25, 0.9, 0.45), vec3<f32>(1.0, 0.3, 0.35), left);
            let lit = mix(own.rgb, mark, 0.6);
            return rune_from_srgb(vec4<f32>(select(grey, lit, changed), 1.0));
        }
        ",
    )
});

pub fn dialog(s: &KrampstaApp, cx: &mut Cx<KrampstaApp>, k: &Kit, layer: &mut Vec<El>) {
    let Some(c) = &s.compare else { return };
    let width = s.window_width.unwrap_or(crate::app::SIZE.0) - 2.0 * MARGIN;
    let area = cx.layout_size(keys::COMPARE_AREA).unwrap_or(FIRST_AREA);
    let (top, body) = match &c.shown {
        Shown::Loading => (None, note("Reading both versions…", k)),
        Shown::Failed(why) => (None, note(&format!("They can't be compared: {why}"), k)),
        Shown::Ready(v) => (Some(controls(v, c.mode, k)), images(v, c.mode, c.split, area, k)),
    };
    let area_el =
        col().key(keys::COMPARE_AREA).w_full().grow(1.0).min_h(0.0).items_center().justify_center().child(body);
    let content = col().w_full().h_full().min_h(0.0).gap(10.0).px(12.0).pb(12.0).children(top).child(area_el);
    Dialog::new(keys::COMPARE, format!("Compare {}", c.path))
        .open(true)
        .width(width)
        .height(10_000.0)
        .layer_margin(MARGIN)
        .click_outside(true)
        .child(content)
        .on_close(|s: &mut KrampstaApp| s.close_compare())
        .build(k, layer);
}

fn note(what: &str, k: &Kit) -> El {
    text(what).font(k.ty.small).color(k.c.text_muted).wrap()
}

/// What differs, in a line, and the choice of view when there are two versions.
fn controls(v: &Versions, mode: CompareMode, k: &Kit) -> El {
    let said = match (&v.before, &v.after, v.differ) {
        (Some(_), Some(_), Some(0.0)) => "Both versions are the same, pixel for pixel.".to_owned(),
        (Some(_), Some(_), Some(share)) => format!("{} of the pixels differ.", percent(share)),
        (None, Some(_), _) => "A new image: the last commit doesn't have it.".to_owned(),
        (Some(_), None, _) => "Deleted: only the last commit has it.".to_owned(),
        _ => String::new(),
    };
    let line = text(said).font(k.ty.small).color(k.c.text_muted).key(keys::COMPARE_SUMMARY).shrink().truncate();
    let mut top = row().w_full().gap(12.0).items_center().child(line).child(rune::el().grow(1.0));
    if v.before.is_some() && v.after.is_some() {
        let picked = usize::from(mode == CompareMode::Differences);
        top = top.child(
            SegmentedControl::new(&["Slider", "Differences"], Some(picked))
                .label("Compare with")
                .fit()
                .on_pick(|s: &mut KrampstaApp, i: usize, _: &mut rune::Tx| {
                    s.set_compare_mode(if i == 1 { CompareMode::Differences } else { CompareMode::Slider });
                })
                .build(k)
                .key(keys::COMPARE_MODE),
        );
    }
    top
}

/// `share` as a percent, with a decimal below ten.
fn percent(share: f32) -> String {
    let p = share * 100.0;
    if p < 10.0 { format!("{p:.1} %") } else { format!("{p:.0} %") }
}

/// The images, fitted to `area` and never enlarged.
fn images(v: &Versions, mode: CompareMode, split: f32, area: [f32; 2], k: &Kit) -> El {
    let Some(first) = v.before.as_ref().or(v.after.as_ref()) else { return note("Nothing to show.", k) };
    let (w, h) = first.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let label = |what: &'static str| text(what).font(k.ty.text_xsmall).color(k.c.text_muted);
    match (&v.before, &v.after, mode) {
        (Some(before), Some(after), CompareMode::Differences) => {
            // Both halves in one element, so the shader reads them from one texture.
            let scale = ((area[0] - 2.0) / (2.0 * w)).min((area[1] - 24.0) / h).clamp(0.05, 1.0);
            let (dw, dh) = (w * scale, h * scale);
            let pair = row()
                .key(keys::COMPARE_DIFFERENCES)
                .size(2.0 * dw, dh)
                .child(rune::el().size(dw, dh).pixels(before))
                .child(rune::el().size(dw, dh).pixels(after))
                .shader(ElementShader::new(&*DIFFERENCES).uniform_f32(THRESHOLD));
            let labels = row().w(2.0 * dw).child(label("Last commit").w(dw)).child(label("Folder").w(dw));
            // Over the pair, not in it: the shader would read the line as part of an image.
            let divider = rune::el().absolute(dw - 1.0, 0.0).w(2.0).h(dh).fill(k.c.border_strong);
            let shown = rune::el()
                .size(2.0 * dw, dh)
                .radius(k.radius.sm)
                .clip_rounded(k.radius.sm)
                .child(pair.absolute(0.0, 0.0))
                .child(divider);
            col().gap(6.0).child(labels).child(shown)
        }
        (Some(before), Some(after), CompareMode::Slider) => {
            let scale = (area[0] / w).min((area[1] - 64.0) / h).clamp(0.05, 1.0);
            let (dw, dh) = (w * scale, h * scale);
            let cut = dw * split;
            let stack = rune::el()
                .key(keys::COMPARE_SLIDER_VIEW)
                .size(dw, dh)
                .radius(k.radius.sm)
                .clip_rounded(k.radius.sm)
                .child(rune::el().absolute(0.0, 0.0).size(dw, dh).pixels(after))
                // The old version from the left edge to the cut, the new one past it.
                .child(
                    rune::el()
                        .absolute(0.0, 0.0)
                        .w(cut)
                        .h(dh)
                        .clip_rounded(0.0)
                        .child(rune::el().size(dw, dh).pixels(before)),
                )
                .child(rune::el().absolute((cut - 1.0).max(0.0), 0.0).w(2.0).h(dh).fill(Color::WHITE));
            let labels = row().w(dw).child(label("◀ Last commit")).child(rune::el().grow(1.0)).child(label("Folder ▶"));
            let slider = rune::el().w(dw).pt(4.0).child(split_slider(split, k));
            col().gap(6.0).child(labels).child(stack).child(slider)
        }
        _ => {
            let scale = (area[0] / w).min((area[1] - 24.0) / h).clamp(0.05, 1.0);
            rune::el().size(w * scale, h * scale).radius(k.radius.sm).clip_rounded(k.radius.sm).pixels(first)
        }
    }
}

fn split_slider(split: f32, k: &Kit) -> El {
    Slider::new(keys::COMPARE_SPLIT, split)
        .range(0.0..=1.0)
        .step(0.01)
        .label("Where the versions meet")
        .hide_label()
        .value_text(format!("{} of the folder's version shown", percent(1.0 - split)))
        .fill()
        .on_change(|s: &mut KrampstaApp, value: f32, _done: bool| s.set_compare_split(value))
        .build(k)
}
