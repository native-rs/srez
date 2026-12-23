//! Shared Design roles for the Settings window only. Capture annotations and tools have
//! their own document colours; changing a desktop preference cannot recolour a screenshot.
use native_ui::{Profile, Rgb, Theme};
use srez_ui::Palette;
use std::cell::Cell;

#[derive(Clone, Copy)]
pub(super) struct Look {
    pub(super) theme: Theme,
    pub(super) canvas: Palette,
    pub(super) selection_text: Rgb,
}

thread_local! { static CACHED: Cell<Option<Look>> = const { Cell::new(None) }; }

fn resolve(base: Palette, profile: Profile) -> Look {
    let dark = base.paper == srez_ui::DARK.paper;
    let theme = Profile { accent: profile.accent, ..Profile::DEFAULT }.theme(dark);
    let mut canvas = base;
    canvas.accent = theme.colors.action.components();
    canvas.accent_hover = theme.colors.action_hover.components();
    canvas.tint = theme.colors.selected.components();
    Look { theme, canvas, selection_text: theme.colors.ink }
}

#[cfg(windows)]
pub(crate) fn refresh() {
    let profile = Profile::from_stored_for(&native_ui::look(), "srez");
    let mut look = resolve(srez_ui::current_palette(), profile);
    // Closed/high-contrast Windows preference wins over every saved accent. Only
    // colours change, and the HWND keeps its real system focus indicator in this mode.
    if native_window_chrome::system_contrast() != native_window_chrome::Contrast::Standard {
        use windows_sys::Win32::Graphics::Gdi::*;
        let system = |id| {
            let b = unsafe { GetSysColor(id) }.to_le_bytes();
            Rgb(b[0], b[1], b[2])
        };
        let bg=system(COLOR_WINDOW);let ink=system(COLOR_WINDOWTEXT);
        let sel=system(COLOR_HIGHLIGHT);let target=system(COLOR_HIGHLIGHTTEXT);
        let c=&mut look.theme.colors;
        c.paper=bg;c.ink=ink;c.rule=ink;c.edge=ink;c.muted=ink;c.focus=ink;c.selected=sel;
        c.action=sel;c.action_hover=sel;c.action_pressed=sel;c.action_text=target;
        let p=&mut look.canvas;
        p.paper=bg.components();p.field=p.paper;p.wash=p.paper;p.channel=p.paper;
        p.ink=ink.components();p.graphite=p.ink;p.muted=p.ink;p.rule=p.ink;
        p.accent=ink.components();p.accent_hover=p.accent;p.tint=sel.components();p.white=target.components();
        look.selection_text=target;
    }
    CACHED.with(|c| c.set(Some(look)));
}

pub(super) fn current() -> Look {
    CACHED.with(|c| c.get()).unwrap_or_else(||resolve(srez_ui::current_palette(), Profile::of_app("srez")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_own_accent_changes_settings_colours_not_geometry_or_document() {
        let a=resolve(srez_ui::LIGHT,Profile::from_stored_for("accent.clip=rose\naccent.srez=teal","srez"));
        let b=resolve(srez_ui::LIGHT,Profile::from_stored_for("accent.srez=rose\ndensity=compact","srez"));
        assert_ne!(a.theme.colors.selected,b.theme.colors.selected);
        assert_eq!(a.theme.metrics,b.theme.metrics);
        assert_eq!(a.canvas.tint,a.theme.colors.selected.components());
        assert_eq!(srez_ui::ACCENT,srez_ui::LIGHT.accent);
    }
}
