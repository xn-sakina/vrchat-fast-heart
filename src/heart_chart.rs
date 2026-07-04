use std::panic;
use std::time::{Duration, Instant};

use gpui::{
    linear_color_stop, linear_gradient, point, px, size, App, Bounds, Element, ElementId,
    FontWeight, GlobalElementId, Hsla, InspectorElementId, IntoElement, PathBuilder, Pixels, Point,
    SharedString, TextAlign, TextRun, Window,
};
use gpui_component::PixelsExt as _;

use crate::i18n::{self, Language};

pub(crate) const HEART_RATE_HISTORY_LIMIT: usize = 48;

const ANIMATION_DURATION: Duration = Duration::from_millis(450);
const SMOOTH_STEPS: usize = 10;

#[derive(Debug, Clone)]
pub(crate) struct HeartRateHistoryPoint {
    pub bpm: u16,
    pub received_at: Instant,
}

#[derive(Clone, Copy)]
pub(crate) struct HeartRateChartColors {
    pub line: Hsla,
    pub muted: Hsla,
}

pub(crate) struct HeartRateChart {
    history: Vec<HeartRateHistoryPoint>,
    colors: HeartRateChartColors,
    language: Language,
}

impl HeartRateChart {
    pub(crate) fn new(
        history: Vec<HeartRateHistoryPoint>,
        colors: HeartRateChartColors,
        language: Language,
    ) -> Self {
        Self {
            history,
            colors,
            language,
        }
    }

    fn paint_chart(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let pad_left = px(28.);
        let pad_right = px(10.);
        let pad_top = px(18.);
        let pad_bottom = px(18.);

        let plot_left = bounds.origin.x + pad_left;
        let plot_right = bounds.origin.x + bounds.size.width - pad_right;
        let plot_top = bounds.origin.y + pad_top;
        let plot_bottom = bounds.origin.y + bounds.size.height - pad_bottom;
        let plot_w = (plot_right - plot_left).max(px(0.));
        let plot_h = (plot_bottom - plot_top).max(px(0.));

        let (y_min, y_max) = y_range(&self.history);
        let muted = self.colors.muted;

        // Horizontal guide lines (3 dashed, faint).
        for ratio in [0.25, 0.5, 0.75] {
            let y = plot_top + plot_h * ratio;
            if let Some(path) =
                paint_dashed_line(point(plot_left, y), point(plot_right, y), &[px(3.), px(3.)])
            {
                window.paint_path(path, muted.opacity(0.4));
            }
        }

        // Y-axis labels at the left edge (top/mid/bottom).
        for (ratio, value) in [(0., y_max), (0.5, (y_min + y_max) / 2.), (1., y_min)] {
            let y = plot_top + plot_h * ratio;
            let text = SharedString::from(format!("{value:.0}"));
            paint_text(
                window,
                cx,
                text,
                point(plot_left - px(4.), y - px(6.)),
                muted.opacity(0.8),
                TextAlign::Right,
                px(10.),
            );
        }

        let progress = newest_progress(&self.history);
        let points = clip_points_to_plot_left(
            animated_points(
                &self.history,
                plot_w,
                plot_h,
                y_min,
                y_max,
                plot_right,
                plot_top,
            ),
            plot_left,
        );

        if points.is_empty() {
            paint_text(
                window,
                cx,
                SharedString::from(i18n::t(
                    self.language,
                    i18n::keys::UI_WAITING_HEART_RATE_DATA,
                )),
                point(
                    bounds.origin.x + bounds.size.width / 2.,
                    bounds.origin.y + bounds.size.height / 2. - px(6.),
                ),
                muted,
                TextAlign::Center,
                px(13.),
            );
            return;
        }

        if points.len() == 1 {
            let (px_, py_) = points[0];
            paint_round_dot(window, px_, py_, px(5.), self.colors.line);
            return;
        }

        // Build the smoothed (Catmull-Rom) line path and the closed area path.
        let smooth = smooth_path(&points);
        if let Some(line_path) = build_smooth_line_path(&smooth) {
            // Area fill: linear gradient from line color (top) to transparent (bottom).
            let area = build_area_path(&smooth, plot_bottom);
            if let Some(area_path) = area {
                let gradient = linear_gradient(
                    180., // top -> bottom
                    linear_color_stop(self.colors.line.opacity(0.32), 0.),
                    linear_color_stop(self.colors.line.opacity(0.), 1.),
                );
                window.paint_path(area_path, gradient);
            }

            window.paint_path(line_path, self.colors.line);
        }

        // Round pulse dot at the latest point, with an expanding halo while the
        // latest value is still animating in.
        if let Some(&(last_x, last_y)) = points.last() {
            let radius = (3. + (1. - progress) * 2.5).max(3.);
            paint_round_dot(window, last_x, last_y, px(radius), self.colors.line);

            let ring_radius = radius + 2.5;
            let ring_size = px(ring_radius * 2.);
            let ring = gpui::quad(
                gpui::bounds(
                    point(last_x - px(ring_radius), last_y - px(ring_radius)),
                    size(ring_size, ring_size),
                ),
                px(ring_radius),
                gpui::transparent_black(),
                px(2.),
                self.colors.line.opacity((1. - progress) * 0.55),
                gpui::BorderStyle::default(),
            );
            window.paint_quad(ring);
        }
    }
}

/// Paint a perfectly round filled dot by using a square quad with corner radii
/// equal to half its side length.
fn paint_round_dot(window: &mut Window, cx: Pixels, cy: Pixels, radius: Pixels, color: Hsla) {
    let size_ = px(radius.as_f32() * 2.);
    let dot = gpui::quad(
        gpui::bounds(point(cx - radius, cy - radius), size(size_, size_)),
        radius,
        color,
        px(0.),
        gpui::transparent_black(),
        gpui::BorderStyle::default(),
    );
    window.paint_quad(dot);
}

impl IntoElement for HeartRateChart {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for HeartRateChart {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        let style = gpui::Style {
            size: gpui::Size::full(),
            ..Default::default()
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_chart(bounds, window, cx);
    }
}

fn paint_dashed_line(
    from: Point<Pixels>,
    to: Point<Pixels>,
    dash_array: &[Pixels],
) -> Option<gpui::Path<Pixels>> {
    let mut builder = PathBuilder::stroke(px(1.));
    builder = builder.dash_array(dash_array);
    builder.move_to(from);
    builder.line_to(to);
    builder.build().ok()
}

fn paint_text(
    window: &mut Window,
    cx: &mut App,
    text: SharedString,
    origin: Point<Pixels>,
    color: Hsla,
    align: TextAlign,
    font_size: Pixels,
) {
    let font = window
        .text_style()
        .highlight(FontWeight::NORMAL)
        .font()
        .clone();
    let runs = [TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }];

    let Ok(lines) = window
        .text_system()
        .shape_text(text, font_size, &runs, None, None)
    else {
        return;
    };

    for line in lines {
        let line_width = line.size(font_size).width;
        let origin = match align {
            TextAlign::Left => origin,
            TextAlign::Right => origin - point(line_width, px(0.)),
            _ => origin - point(line_width / 2., px(0.)),
        };
        let _ = line.paint(origin, font_size, align, None, window, cx);
    }
}

fn animated_points(
    history: &[HeartRateHistoryPoint],
    plot_w: Pixels,
    plot_h: Pixels,
    y_min: f32,
    y_max: f32,
    plot_right: Pixels,
    plot_top: Pixels,
) -> Vec<(Pixels, Pixels)> {
    if history.is_empty() {
        return Vec::new();
    }

    let len = history.len();
    let x_step = (plot_w / (HEART_RATE_HISTORY_LIMIT.saturating_sub(1)) as f32).max(px(0.));
    let progress = newest_progress(history);
    let y_diff = (y_max - y_min).max(1.);
    let interval = sample_interval_secs(history);
    let latest_received_at = history[len - 1].received_at;

    let mut points = Vec::with_capacity(len);
    for (i, sample) in history.iter().enumerate() {
        let sample_age = latest_received_at
            .saturating_duration_since(sample.received_at)
            .as_secs_f32()
            + latest_received_at.elapsed().as_secs_f32();
        let x = plot_right - x_step * (sample_age / interval);
        let bpm = if i + 1 == len && len >= 2 && progress < 1.0 {
            lerp(
                history[len - 2].bpm as f32,
                sample.bpm as f32,
                ease_out_cubic(progress),
            )
        } else {
            sample.bpm as f32
        };
        let y = plot_top + plot_h * (1. - (bpm - y_min) / y_diff);
        points.push((x, y));
    }
    points
}

fn clip_points_to_plot_left(
    points: Vec<(Pixels, Pixels)>,
    plot_left: Pixels,
) -> Vec<(Pixels, Pixels)> {
    let mut clipped = Vec::with_capacity(points.len());
    let mut previous: Option<(Pixels, Pixels)> = None;

    for point in points {
        if point.0 >= plot_left {
            if let Some(prev) = previous {
                if prev.0 < plot_left {
                    clipped.push(interpolate_at_x(prev, point, plot_left));
                }
            }
            clipped.push(point);
        }

        previous = Some(point);
    }

    clipped
}

fn interpolate_at_x(from: (Pixels, Pixels), to: (Pixels, Pixels), x: Pixels) -> (Pixels, Pixels) {
    let span = (to.0 - from.0).as_f32();
    if span.abs() < f32::EPSILON {
        return (x, to.1);
    }

    let t = ((x - from.0).as_f32() / span).clamp(0., 1.);
    (x, from.1 + (to.1 - from.1) * t)
}

fn sample_interval_secs(history: &[HeartRateHistoryPoint]) -> f32 {
    let mut intervals = history
        .windows(2)
        .filter_map(|pair| {
            let interval = pair[1]
                .received_at
                .saturating_duration_since(pair[0].received_at)
                .as_secs_f32();
            (interval >= 0.2).then_some(interval)
        })
        .collect::<Vec<_>>();

    if intervals.is_empty() {
        return 1.0;
    }

    intervals.sort_by(|a, b| a.total_cmp(b));
    intervals[intervals.len() / 2].clamp(0.35, 3.0)
}

fn smooth_path(points: &[(Pixels, Pixels)]) -> Vec<(Pixels, Pixels)> {
    if points.len() < 3 {
        return points.to_vec();
    }

    let mut smoothed = Vec::with_capacity((points.len() - 1) * SMOOTH_STEPS + 1);
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points.get(i + 2).copied().unwrap_or(points[i + 1]);

        for step in 0..SMOOTH_STEPS {
            let t = step as f32 / SMOOTH_STEPS as f32;
            let x = catmull_rom(p0.0, p1.0, p2.0, p3.0, t);
            let y = catmull_rom(p0.1, p1.1, p2.1, p3.1, t);
            smoothed.push((x, y));
        }
    }
    smoothed.push(*points.last().expect("points is not empty"));
    smoothed
}

fn build_smooth_line_path(points: &[(Pixels, Pixels)]) -> Option<gpui::Path<Pixels>> {
    let mut builder = PathBuilder::stroke(px(2.));
    if points.is_empty() {
        return None;
    }
    builder.move_to(point(points[0].0, points[0].1));
    for p in &points[1..] {
        builder.line_to(point(p.0, p.1));
    }
    builder.build().ok()
}

fn build_area_path(points: &[(Pixels, Pixels)], baseline: Pixels) -> Option<gpui::Path<Pixels>> {
    if points.len() < 2 {
        return None;
    }
    let mut builder = PathBuilder::fill();
    builder.move_to(point(points[0].0, points[0].1));
    for p in &points[1..] {
        builder.line_to(point(p.0, p.1));
    }
    let last = points[points.len() - 1];
    builder.line_to(point(last.0, baseline));
    builder.line_to(point(points[0].0, baseline));
    builder.close();
    builder.build().ok()
}

fn catmull_rom(p0: Pixels, p1: Pixels, p2: Pixels, p3: Pixels, t: f32) -> Pixels {
    let p0 = p0.as_f32();
    let p1 = p1.as_f32();
    let p2 = p2.as_f32();
    let p3 = p3.as_f32();
    let t2 = t * t;
    let t3 = t2 * t;
    let v = 0.5
        * ((2. * p1)
            + (-p0 + p2) * t
            + (2. * p0 - 5. * p1 + 4. * p2 - p3) * t2
            + (-p0 + 3. * p1 - 3. * p2 + p3) * t3);
    px(v)
}

fn newest_progress(history: &[HeartRateHistoryPoint]) -> f32 {
    history
        .last()
        .map(|s| {
            (s.received_at.elapsed().as_secs_f32() / ANIMATION_DURATION.as_secs_f32()).clamp(0., 1.)
        })
        .unwrap_or(1.)
}

fn y_range(history: &[HeartRateHistoryPoint]) -> (f32, f32) {
    let Some(first) = history.first() else {
        return (40., 180.);
    };

    let (min_bpm, max_bpm) = history
        .iter()
        .fold((first.bpm, first.bpm), |(min, max), s| {
            (min.min(s.bpm), max.max(s.bpm))
        });

    let min = min_bpm as f32;
    let max = max_bpm as f32;
    let spread = (max - min).max(8.);
    let padding = (spread * 0.28).max(6.);
    let y_min = ((min - padding).max(0.) / 5.).floor() * 5.;
    let y_max = ((max + padding) / 5.).ceil() * 5.;
    if (y_max - y_min).abs() < f32::EPSILON {
        (y_min, y_min + 10.)
    } else {
        (y_min, y_max)
    }
}

fn ease_out_cubic(value: f32) -> f32 {
    1. - (1. - value).powi(3)
}

fn lerp(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}
