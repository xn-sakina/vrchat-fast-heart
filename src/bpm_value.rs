use gpui::{
    div, px, relative, AnyElement, App, FontWeight, Hsla, IntoElement as _, ParentElement as _,
    Pixels, Styled as _, Window,
};

const FONT_SIZE: Pixels = px(44.);

pub(crate) fn bpm_value(
    text: String,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    #[cfg(target_os = "macos")]
    if let Some(value) = macos::native_value(&text, color, window, cx) {
        return value;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, cx);

    div()
        .text_size(FONT_SIZE)
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(relative(1.0))
        .text_color(color)
        .child(text)
        .into_any_element()
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::{Arc, OnceLock};

    use core_graphics::{color_space::CGColorSpace, context::CGContext, geometry::CGPoint};
    use font_kit::{
        family_name::FamilyName,
        font::Font,
        properties::{Properties, Weight},
        source::SystemSource,
    };
    use gpui::{
        canvas, point, px, size, AnyElement, App, Bounds, Hsla, IntoElement as _, Pixels,
        RenderImage, Rgba, Size, Styled as _, Window,
    };
    use image::{Frame, RgbaImage};

    use super::FONT_SIZE;

    const CG_IMAGE_ALPHA_ONLY: u32 = 7;
    const BITMAP_PADDING: f32 = 2.;

    struct CachedValue {
        text: String,
        color: Hsla,
        scale: f32,
        raster: Option<Raster>,
    }

    #[derive(Clone)]
    struct Raster {
        image: Arc<RenderImage>,
        width: Pixels,
        padding: Pixels,
        bitmap_size: Size<Pixels>,
    }

    pub(super) fn native_value(
        text: &str,
        color: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let scale = window.scale_factor();
        let state = window.use_keyed_state("bpm-raster", cx, |_, _| None::<CachedValue>);
        let raster = state.update(cx, |cache, _| {
            if let Some(cached) = cache {
                if cached.text == text && cached.color == color && cached.scale == scale {
                    return cached.raster.clone();
                }
            }
            if let Some(previous) = cache.take().and_then(|cached| cached.raster) {
                let _ = window.drop_image(previous.image);
            }
            let raster = rasterize(text, color, scale);
            *cache = Some(CachedValue {
                text: text.to_owned(),
                color,
                scale,
                raster: raster.clone(),
            });
            raster
        })?;

        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let bitmap = Bounds::new(
                        bounds.origin - point(raster.padding, raster.padding),
                        raster.bitmap_size,
                    );
                    let _ = window.paint_image(bitmap, px(0.).into(), raster.image, 0, false);
                },
            )
            .w(raster.width)
            .h(FONT_SIZE)
            .into_any_element(),
        )
    }

    fn rasterize(text: &str, color: Hsla, scale: f32) -> Option<Raster> {
        static FONT: OnceLock<Option<Font>> = OnceLock::new();
        let font = FONT
            .get_or_init(|| {
                let font = SystemSource::new()
                    .select_best_match(
                        &[FamilyName::Title(".AppleSystemUIFont".to_owned())],
                        Properties::new().weight(Weight::SEMIBOLD),
                    )
                    .ok()?
                    .load()
                    .ok()?;
                let font = font
                    .native_font()
                    .clone_with_font_size(f32::from(FONT_SIZE).into());
                // Core Text created this valid font handle at the requested optical size.
                Some(unsafe { Font::from_native_font(&font) })
            })
            .as_ref()?;
        let metrics = font.metrics();
        let font_scale = f32::from(FONT_SIZE) / metrics.units_per_em as f32;
        let baseline =
            (f32::from(FONT_SIZE) + (metrics.ascent + metrics.descent) * font_scale) / 2.;
        let mut glyphs = Vec::with_capacity(text.len());
        let mut positions = Vec::with_capacity(text.len());
        let mut advance = 0.;
        for character in text.chars() {
            let glyph = font.glyph_for_char(character)?;
            glyphs.push(glyph as u16);
            positions.push(CGPoint::new(advance.into(), 0.));
            advance += font.advance(glyph).ok()?.x() * font_scale;
        }

        // Rasterize the full line with space for antialiasing beyond the measured glyph bounds.
        let width = advance.ceil();
        let padding = (BITMAP_PADDING * scale).ceil() as u32;
        let bitmap_width = (width * scale).ceil() as u32 + 2 * padding;
        let bitmap_height = (f32::from(FONT_SIZE) * scale).ceil() as u32 + 2 * padding;
        let mut context = CGContext::create_bitmap_context(
            None,
            bitmap_width as usize,
            bitmap_height as usize,
            8,
            bitmap_width as usize,
            &CGColorSpace::create_device_gray(),
            CG_IMAGE_ALPHA_ONLY,
        );
        context.data().fill(0);
        context.translate(
            padding.into(),
            f64::from(bitmap_height - padding) - f64::from(baseline * scale),
        );
        context.scale(scale.into(), scale.into());
        context.set_allows_antialiasing(true);
        context.set_should_antialias(true);
        context.set_allows_font_smoothing(false);
        context.set_allows_font_subpixel_positioning(true);
        context.set_should_subpixel_position_fonts(true);
        context.set_gray_fill_color(0., 1.);
        font.native_font()
            .draw_glyphs(&glyphs, &positions, context.clone());

        // GPUI's image atlas takes straight BGRA, so give transparent pixels the same RGB.
        let Rgba { r, g, b, a } = color.into();
        let [b, g, r] = [b, g, r].map(|channel| (channel * 255.).round() as u8);
        let bgra = context
            .data()
            .iter()
            .flat_map(|&coverage| [b, g, r, (f32::from(coverage) * a).round() as u8])
            .collect();
        let frame = Frame::new(RgbaImage::from_raw(bitmap_width, bitmap_height, bgra)?);

        Some(Raster {
            image: Arc::new(RenderImage::new([frame])),
            width: px(width),
            padding: px(padding as f32 / scale),
            bitmap_size: size(
                px(bitmap_width as f32 / scale),
                px(bitmap_height as f32 / scale),
            ),
        })
    }
}
