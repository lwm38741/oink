//! Rasterize the sharing state at the Windows tray size.
use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Appearance {
    pub dark: bool,
    pub accent: [u8; 3],
}

#[cfg(any(windows, test))]
pub(crate) fn render_tray(
    look: oink_agent::tray::TrayLook,
    appearance: Appearance,
    size: u32,
) -> Result<tiny_skia::Pixmap, String> {
    let svg = oink_agent::tray::svg(
        look,
        oink_agent::tray::TrayPaint::Windows {
            dark: appearance.dark,
            accent: appearance.accent,
        },
    );
    render_svg(&svg, size)
}

fn render_svg(svg: &str, size: u32) -> Result<tiny_skia::Pixmap, String> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixels = tiny_skia::Pixmap::new(size, size).ok_or("invalid icon dimensions")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_tray_render_uses_shared_designer_artwork() {
        use oink_agent::tray::{TrayLook, TrayState};
        let solid = render_tray(
            TrayLook {
                state: TrayState::Cursor,
                solid: true,
            },
            Appearance {
                dark: false,
                accent: [255, 107, 142],
            },
            32,
        )
        .unwrap();
        let hollow = render_tray(
            TrayLook::default(),
            Appearance {
                dark: false,
                accent: [255, 107, 142],
            },
            32,
        )
        .unwrap();
        assert_ne!(solid.data(), hollow.data());
        let paused = render_tray(
            TrayLook {
                state: TrayState::Paused,
                solid: false,
            },
            Appearance {
                dark: false,
                accent: [255, 107, 142],
            },
            32,
        )
        .unwrap();
        assert_ne!(paused.data(), hollow.data());
    }
}
