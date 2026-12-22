//! Snapping laid-out boxes to device pixels.
//!
//! Replaces `taffy::round_layout`, which rounds to whole CSS px. Stylo makes a `1px` border one
//! whole *device* pixel (0.56 CSS px at a scale of 1.77), so on the CSS px grid a child could be
//! rounded onto its parent's border and paint over it, depending on the scale and the position.

use crate::Node;
use blitz_traits::shell::Viewport;
use taffy::{Layout, Point, Rect, Size};
#[cfg(not(feature = "writing-mode"))]
use taffy::{NodeId, RoundTree as _, TraversePartialTree as _};

#[cfg(not(feature = "writing-mode"))]
use super::LayoutPassState;

/// Absorbs float error, so equal positions and widths all round the same way.
const HALF_BIAS: f32 = 1.0 / 256.0;

fn round(value: f32) -> f32 {
    (value + 0.5 + HALF_BIAS).floor()
}

/// The scale boxes are snapped at.
#[derive(Clone, Copy)]
pub(crate) struct SnapScale {
    /// Device pixels per CSS px.
    pub(crate) paint: f32,
    /// The page has a paint zoom (see `Viewport::set_paint_zoom`), so border widths are exact, not
    /// whole device pixels.
    magnified: bool,
}

impl SnapScale {
    pub(crate) fn new(viewport: &Viewport) -> Self {
        Self {
            paint: viewport.paint_scale(),
            magnified: viewport.is_magnified(),
        }
    }

    /// A border width (in device pixels) as whole device pixels.
    fn border(self, width: f32) -> f32 {
        if self.magnified {
            snap_line_width(width)
        } else {
            round(width)
        }
    }
}

/// The width a line (a border, an outline, a rule) is painted with, from its exact width in device
/// pixels: rounded down, but never thinner than one pixel, as browsers draw it.
pub fn snap_line_width(width: f32) -> f32 {
    if width <= 0.0 {
        0.0
    } else {
        (width + HALF_BIAS).floor().max(1.0)
    }
}

/// A box's edges along one axis, in device pixels: where layout put them and where they snapped.
#[derive(Clone, Copy)]
struct Edges {
    exact: (f32, f32),
    snapped: (f32, f32),
}

impl Edges {
    const NONE: Self = Self {
        exact: (f32::NEG_INFINITY, f32::INFINITY),
        snapped: (0.0, 0.0),
    };

    /// Snap a child's edge. One that sits on an inner edge of its parent lands exactly where that
    /// edge snapped: Stylo stores lengths in 1/60 px, so a one-device-pixel border is slightly off
    /// one pixel in layout, and rounding the two apart would leave a gap or an overlap.
    fn snap(&self, edge: f32, scale: f32) -> f32 {
        let tolerance = scale / 60.0 + HALF_BIAS;
        if (edge - self.exact.0).abs() <= tolerance {
            self.snapped.0
        } else if (edge - self.exact.1).abs() <= tolerance {
            self.snapped.1
        } else {
            round(edge)
        }
    }
}

/// The box whose children are being snapped.
#[derive(Clone, Copy)]
pub(crate) struct SnapParent {
    /// Origin of the border box, in device pixels, before and after snapping.
    exact: Point<f32>,
    snapped: Point<f32>,
    /// The padding box's edges.
    x: Edges,
    y: Edges,
    /// The box or one around it is rotated or scaled, on a magnified page. Device pixels mean
    /// nothing in its coordinates, so it and its children keep their exact places and sizes.
    exact_only: bool,
}

impl SnapParent {
    /// The parent of the root element's box.
    pub(crate) const ROOT: Self = Self {
        exact_only: false,
        exact: Point::ZERO,
        snapped: Point::ZERO,
        x: Edges::NONE,
        y: Edges::NONE,
    };
}

/// One axis of a box after snapping. `start` and `end` are absolute device pixels, the rest are
/// lengths in device pixels.
struct SnappedAxis {
    start: f32,
    end: f32,
    border: (f32, f32),
    padding: (f32, f32),
    inner: Edges,
}

fn snap_axis(
    parent: &Edges,
    start: f32,
    len: f32,
    border: (f32, f32),
    padding: (f32, f32),
    snap: SnapScale,
) -> SnappedAxis {
    let scale = snap.paint;
    let far = start + len;
    let mut snapped_start = parent.snap(start, scale);
    let mut snapped_end = parent.snap(far, scale);
    // A magnified 1px box is a drawn line: as thick wherever it falls, like a border. It keeps the
    // edge it shares with its parent.
    if snap.magnified && len > 0.0 && len <= scale + HALF_BIAS && len >= 0.5 * scale {
        let thickness = snap_line_width(len);
        if snapped_end == parent.snapped.1 && snapped_start != parent.snapped.0 {
            snapped_start = snapped_end - thickness;
        } else {
            snapped_end = snapped_start + thickness;
        }
    }
    // A hairline (a 1px rule) stays visible when zoomed out.
    if snapped_end <= snapped_start {
        snapped_end = if len >= 0.5 * scale {
            snapped_start + 1.0
        } else {
            snapped_start
        };
    }
    let border_px = (snap.border(border.0), snap.border(border.1));
    let padding_px = if snap.magnified {
        // The painted border can be up to a pixel thinner than the exact one. Padding takes up the
        // difference, so the content does not move towards the border.
        let content = (
            round(start + border.0 + padding.0),
            round(far - border.1 - padding.1),
        );
        let gap = |padding: f32, gap: f32| if padding > 0.0 { gap.max(0.0) } else { 0.0 };
        (
            gap(padding.0, content.0 - snapped_start - border_px.0),
            gap(padding.1, snapped_end - border_px.1 - content.1),
        )
    } else {
        (
            round(start + padding.0) - round(start),
            round(far) - round(far - padding.1),
        )
    };
    SnappedAxis {
        start: snapped_start,
        end: snapped_end,
        border: border_px,
        padding: padding_px,
        inner: Edges {
            exact: (start + border.0, far - border.1),
            snapped: (snapped_start + border_px.0, snapped_end - border_px.1),
        },
    }
}

/// Snap `unrounded` (physical CSS px, relative to `parent`) to device pixels. Edges are snapped
/// from their absolute positions, so adjacent boxes never gain gaps or overlaps. Returns the
/// layout, still in CSS px, and the frame to snap the box's children in.
pub(crate) fn snap_layout(
    unrounded: &Layout,
    parent: &SnapParent,
    snap: SnapScale,
    distorted: bool,
) -> (Layout, SnapParent) {
    let scale = snap.paint;
    let pos = Point {
        x: parent.exact.x + unrounded.location.x * scale,
        y: parent.exact.y + unrounded.location.y * scale,
    };
    if parent.exact_only || (snap.magnified && distorted) {
        let mut layout = *unrounded;
        layout.location = Point {
            x: (pos.x - parent.snapped.x) / scale,
            y: (pos.y - parent.snapped.y) / scale,
        };
        let frame = SnapParent {
            exact: pos,
            snapped: pos,
            x: Edges::NONE,
            y: Edges::NONE,
            exact_only: true,
        };
        return (layout, frame);
    }
    let border = unrounded.border.map(|v| v * scale);
    let padding = unrounded.padding.map(|v| v * scale);
    let x = snap_axis(
        &parent.x,
        pos.x,
        unrounded.size.width * scale,
        (border.left, border.right),
        (padding.left, padding.right),
        snap,
    );
    let y = snap_axis(
        &parent.y,
        pos.y,
        unrounded.size.height * scale,
        (border.top, border.bottom),
        (padding.top, padding.bottom),
        snap,
    );

    let mut layout = *unrounded;
    layout.location = Point {
        x: (x.start - parent.snapped.x) / scale,
        y: (y.start - parent.snapped.y) / scale,
    };
    layout.size = Size {
        width: (x.end - x.start) / scale,
        height: (y.end - y.start) / scale,
    };
    layout.scrollbar_size = unrounded.scrollbar_size.map(|v| round(v * scale) / scale);
    layout.border = Rect {
        left: x.border.0 / scale,
        right: x.border.1 / scale,
        top: y.border.0 / scale,
        bottom: y.border.1 / scale,
    };
    layout.padding = Rect {
        left: x.padding.0 / scale,
        right: x.padding.1 / scale,
        top: y.padding.0 / scale,
        bottom: y.padding.1 / scale,
    };

    let overflow = unrounded.scrollable_overflow_rect;
    let overflow_edge = |origin: f32, edge: f32| {
        let snapped = (round(origin + edge * scale) - round(origin)) / scale;
        // `ScrollableOverflow` keeps a flag in the sign of zero.
        if snapped == 0.0 {
            snapped.copysign(edge)
        } else {
            snapped
        }
    };
    let rect = overflow.rect();
    layout.scrollable_overflow_rect = taffy::ScrollableOverflow::new(
        Rect {
            left: overflow_edge(pos.x, rect.left),
            right: overflow_edge(pos.x, rect.right),
            top: overflow_edge(pos.y, rect.top),
            bottom: overflow_edge(pos.y, rect.bottom),
        },
        overflow.is_reversed(),
    );

    let frame = SnapParent {
        exact: pos,
        snapped: Point {
            x: x.start,
            y: y.start,
        },
        x: x.inner,
        y: y.inner,
        exact_only: false,
    };
    (layout, frame)
}

/// Whether the box's own transform does more than move it.
pub(crate) fn is_distorted(node: &Node) -> bool {
    let Some(styles) = node.primary_styles() else {
        return false;
    };
    let box_styles = styles.get_box();
    let reference_box = crate::stylo_to_kurbo::css_transform_reference_box(
        node.unrounded_layout(),
        box_styles.transform_box,
    );
    crate::resolve_2d_transform(box_styles, reference_box).is_some_and(|transform| {
        let [a, b, c, d, _, _] = transform.as_coeffs();
        [a - 1.0, b, c, d - 1.0].iter().any(|v| v.abs() > 1e-9)
    })
}

impl SnapParent {
    /// How far (CSS px) the exact content box origin of the box snapped to `layout` lies from its
    /// snapped one.
    #[cfg(feature = "writing-mode")]
    pub(crate) fn content_box_subpixel_offset(
        &self,
        unrounded: &Layout,
        layout: &Layout,
        scale: f32,
    ) -> Point<f32> {
        Point {
            x: (self.exact.x - self.snapped.x) / scale
                + unrounded.border.left
                + unrounded.padding.left
                - layout.border.left
                - layout.padding.left,
            y: (self.exact.y - self.snapped.y) / scale
                + unrounded.border.top
                + unrounded.padding.top
                - layout.border.top
                - layout.padding.top,
        }
    }
}

#[cfg(not(feature = "writing-mode"))]
impl LayoutPassState<'_> {
    /// Snap every `unrounded_layout` to device pixels into `final_layout`.
    pub(crate) fn snap_layout_tree(&mut self, root: NodeId) {
        let scale = SnapScale::new(&self.viewport);
        self.snap_layout_inner(root, &SnapParent::ROOT, scale);
    }

    fn snap_layout_inner(&mut self, node_id: NodeId, parent: &SnapParent, scale: SnapScale) {
        let distorted = is_distorted(&self.doc.nodes[crate::dom_node_id(node_id)]);
        let unrounded = self.get_unrounded_layout(node_id);
        let (layout, frame) = snap_layout(&unrounded, parent, scale, distorted);
        self.set_final_layout(node_id, &layout);
        // Out-of-flow children are visited through their containing block, which their
        // `location` is relative to.
        for index in 0..self.child_count(node_id) {
            let child = self.get_child_id(node_id, index);
            if !self.is_out_of_flow(child) {
                self.snap_layout_inner(child, &frame, scale);
            }
        }
        for index in 0..self.hoisted_child_count(node_id) {
            let child = self.get_hoisted_child_id(node_id, index);
            self.snap_layout_inner(child, &frame, scale);
        }
    }
}
