//! A paint zoom magnifies the painted page: styles, text and layout stay as they are, and only the
//! device pixels that boxes are snapped to change.

use blitz_dom::DocumentConfig;
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn viewport(paint_zoom: f32) -> Viewport {
    let mut viewport = Viewport::new(800, 600, 1.0, ColorScheme::Light);
    viewport.set_paint_zoom(paint_zoom);
    viewport
}

fn doc() -> HtmlDocument {
    HtmlDocument::from_html(
        r#"<html><body style="margin:0">
        <div id="outer" style="border:1.6px solid; padding:3px; width:200px">
          <div id="inner" style="height:20.3px; border:1px solid">Some text</div>
        </div></body></html>"#,
        DocumentConfig {
            viewport: Some(viewport(1.0)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    )
}

#[test]
fn layout_does_not_depend_on_the_paint_zoom() {
    let mut doc = doc();
    let mut first = None;
    for zoom in [1.0, 0.3, 1.15, 1.77, 3.0] {
        doc.set_viewport(viewport(zoom));
        doc.resolve_at_time_origin();
        let layouts = ["#outer", "#inner"].map(|selector| {
            let id = doc.query_selector(selector).unwrap().unwrap();
            let node = doc.get_node(id).unwrap();
            let layout = node.unrounded_layout();
            (layout.location, layout.size, layout.border)
        });
        // The style keeps the exact border width, whatever the screen's pixels are.
        assert!((layouts[0].2.left - 1.6).abs() < 0.01);
        assert_eq!(*first.get_or_insert(layouts), layouts, "at {zoom}");
    }
}

#[test]
fn boxes_and_borders_snap_to_the_magnified_pixels() {
    let mut doc = doc();
    for (zoom, outer, inner) in [
        (0.3, 1.0, 1.0),
        (1.15, 1.0, 1.0),
        (1.77, 2.0, 1.0),
        (3.0, 4.0, 3.0),
    ] {
        doc.set_viewport(viewport(zoom));
        doc.resolve_at_time_origin();
        for (selector, border) in [("#outer", outer), ("#inner", inner)] {
            let id = doc.query_selector(selector).unwrap().unwrap();
            let node = doc.get_node(id).unwrap();
            let layout = node.final_layout();
            assert!(
                (layout.border.left * zoom - border).abs() < 0.01,
                "{selector} at {zoom}"
            );
            let height = layout.size.height * zoom;
            assert!(
                (height - height.round()).abs() < 0.01,
                "{selector} at {zoom}: {height}"
            );
            assert!(node.scrollable_overflow().height() >= height.round() as f64 - 0.01);
        }
        let inner = doc.query_selector("#inner").unwrap().unwrap();
        assert_eq!(doc.hit(150.0, 15.0).unwrap().node_id, inner, "at {zoom}");
    }
}

/// Rounding a turned box to whole pixels would only change its thickness.
#[test]
fn rotated_boxes_keep_their_exact_size() {
    let mut doc = HtmlDocument::from_html(
        r#"<html><body style="margin:0">
        <div id="turned" style="margin:5.3px; width:10px; height:1px; transform:rotate(45deg)"></div>
        <div id="moved" style="width:10.4px; height:1px; transform:translate(3px, 0)"></div>
        </body></html>"#,
        DocumentConfig {
            viewport: Some(viewport(1.77)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let size = |selector| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        let size = doc.get_node(id).unwrap().final_layout().size;
        (size.width * 1.77, size.height * 1.77)
    };
    let (width, height) = size("#turned");
    assert!((width - 17.7).abs() < 0.01 && (height - 1.77).abs() < 0.01);
    let (width, height) = size("#moved");
    assert!((width - 18.0).abs() < 0.01 && (height - 1.0).abs() < 0.01);
}
