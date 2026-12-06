//! Mermaid diagrams as SVG, laid out in Rust (merman) without a browser.

use merman::svg::SvgRenderOptions;
use merman::{
    MermaidEngine, OperationControl, RenderOutput, RenderRequest, Renderer,
    SourcePresentationConfig, SvgRequest,
};

use egui::Color32;

use crate::theme::dysto;

/// The diagram in Mermaid's dark or default theme, or `None` if it has errors.
/// `id` must differ between the diagrams on one page: their styles and arrowheads use it.
pub fn svg(source: &str, dark: bool, id: &str) -> Option<String> {
    let theme = if dark { "dark" } else { "default" };
    render(source, serde_json::json!({ "theme": theme }), id)
}

/// The diagram in the Dysto preview's colors: Mermaid's base theme with dark red nodes and edges.
pub fn svg_dysto(source: &str, id: &str) -> Option<String> {
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    let (node, line, edge) = (
        hex(dysto::MERMAID_NODE),
        hex(dysto::MERMAID_NODE_LINE),
        hex(dysto::MERMAID_EDGE),
    );
    let (text, bg, muted) = (hex(dysto::TEXT), hex(dysto::EDITOR_BG), hex(dysto::MUTED));
    render(
        source,
        serde_json::json!({
            "theme": "base",
            "themeVariables": {
                "darkMode": true,
                "background": bg,
                "mainBkg": node,
                "primaryColor": node,
                "secondaryColor": node,
                "tertiaryColor": bg,
                "primaryBorderColor": line,
                "secondaryBorderColor": line,
                "tertiaryBorderColor": line,
                "nodeBorder": line,
                "clusterBkg": bg,
                "clusterBorder": line,
                "lineColor": edge,
                "arrowheadColor": edge,
                "primaryTextColor": text,
                "secondaryTextColor": text,
                "tertiaryTextColor": text,
                "textColor": text,
                "nodeTextColor": text,
                "titleColor": text,
                "edgeLabelBackground": bg,
            },
        }),
        id,
    )
    // Edge labels in muted text. Mermaid colors them as node labels, and refuses `themeCSS` here.
    .map(|svg| {
        let rule = format!("#{id} .edgeLabel .label text{{fill:{muted};}}</style>");
        svg.replacen("</style>", &rule, 1)
    })
}

fn render(source: &str, mut theme: serde_json::Value, id: &str) -> Option<String> {
    // Labels as SVG text: the preview's SVG renderer can't draw HTML in `foreignObject`.
    theme["htmlLabels"] = false.into();
    theme["flowchart"] = serde_json::json!({ "htmlLabels": false });
    let config = SourcePresentationConfig::from_value(theme);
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
    fn dysto_diagrams_use_the_dysto_colors() {
        let source = "flowchart LR
  A[Commit] -- yes --> B[Tag]
";
        let dysto = svg_dysto(source, "d1").unwrap();
        for color in [
            "#1c1313", "#7a3434", "#a84848", "#d8d1d1", "#0c0a0a", "#8a8080",
        ] {
            assert!(dysto.contains(color), "{color} missing");
        }
        assert!(dysto.contains(">yes</tspan>"));
        assert_ne!(dysto, svg(source, true, "d1").unwrap());
        assert!(
            svg_dysto(
                "flowchart TD
  A --> [",
                "d"
            )
            .is_none()
        );
    }

    #[test]
    fn rejects_broken_diagrams() {
        assert!(svg("flowchart TD\n  A --> [", true, "d").is_none());
        assert!(svg("not a diagram", false, "d").is_none());
    }
}
