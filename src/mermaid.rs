//! Mermaid diagrams as SVG, laid out in Rust (merman) without a browser.

use merman::svg::SvgRenderOptions;
use merman::{
    MermaidEngine, OperationControl, RenderOutput, RenderRequest, Renderer,
    SourcePresentationConfig, SvgRequest,
};

/// The diagram in Mermaid's dark or default theme, or `None` if it has errors.
/// `id` must differ between the diagrams on one page: their styles and arrowheads use it.
pub fn svg(source: &str, dark: bool, id: &str) -> Option<String> {
    let config = SourcePresentationConfig::from_value(serde_json::json!({
        "theme": if dark { "dark" } else { "default" },
        // Labels as SVG text: the preview's SVG renderer can't draw HTML in `foreignObject`.
        "htmlLabels": false,
        "flowchart": { "htmlLabels": false },
    }));
    let renderer =
        Renderer::new().with_presentation_engine(MermaidEngine::new().with_site_config(config));
    let request = SvgRequest {
        options: SvgRenderOptions {
            diagram_id: Some(id.to_owned()),
            ..Default::default()
        },
        ..Default::default()
    };
    match renderer.render(RenderRequest::svg(source, OperationControl::new(), request)) {
        Ok(RenderOutput::Svg(Some(svg))) => Some(svg.svg().to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_labels_as_svg_text() {
        let svg = svg("flowchart TD\n  A[Start] -->|Yes| B[Ship it]\n", true, "d1").unwrap();
        assert!(svg.starts_with("<svg id=\"d1\""));
        assert!(svg.contains(">Ship</tspan>"));
        assert!(!svg.contains("foreignObject"));
    }

    #[test]
    fn rejects_broken_diagrams() {
        assert!(svg("flowchart TD\n  A --> [", true, "d").is_none());
        assert!(svg("not a diagram", false, "d").is_none());
    }
}
