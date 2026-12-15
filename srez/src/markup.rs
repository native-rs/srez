#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Tool {
    Pen,
    Highlight,
    Line,
    Arrow,
    Box,
    Ellipse,
    Badge,
    Text,
    Blur,
    BlurBrush,
    Mask,
}
impl Tool {
    const ALL: [Self; 11] = [
        Self::Pen,
        Self::Highlight,
        Self::Line,
        Self::Arrow,
        Self::Box,
        Self::Ellipse,
        Self::Badge,
        Self::Text,
        Self::Blur,
        Self::BlurBrush,
        Self::Mask,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pen => "Перо",
            Self::Highlight => "Маркер",
            Self::Line => "Линия",
            Self::Arrow => "Стрелка",
            Self::Box => "Прямоугольник",
            Self::Ellipse => "Эллипс",
            Self::Badge => "Нумерация шагов",
            Self::Text => "Текст",
            Self::Blur => "Размыть область",
            Self::BlurBrush => "Блюр кистью",
            Self::Mask => "Закрыть заливкой",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Линия · Shift — 45°",
            Self::Arrow => "Стрелка · Shift — 45°",
            Self::Box => "Прямоугольник · Shift — квадрат",
            Self::Ellipse => "Эллипс · Shift — круг",
            _ => self.name(),
        }
    }
    pub fn width_limits(self) -> Option<(&'static str, u32, u32)> {
        match self {
            Self::BlurBrush => Some(("Ширина кисти", 8, 160)),
            Self::Highlight => Some(("Ширина", 8, 80)),
            Self::Pen | Self::Line | Self::Arrow | Self::Box | Self::Ellipse => {
                Some(("Толщина", 1, 30))
            }
            _ => None,
        }
    }
    pub fn has_color(self) -> bool {
        !matches!(self, Self::Blur | Self::BlurBrush | Self::Mask)
    }
    pub fn has_strength(self) -> bool {
        matches!(self, Self::Blur | Self::BlurBrush)
    }
    pub fn group(self) -> Option<ToolGroup> {
        match self {
            Self::Pen | Self::Highlight => Some(ToolGroup::Brushes),
            Self::Box | Self::Ellipse | Self::Line => Some(ToolGroup::Shapes),
            Self::Mask | Self::Blur | Self::BlurBrush => Some(ToolGroup::Redaction),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolGroup {
    Brushes,
    Shapes,
    Redaction,
}
impl ToolGroup {
    pub fn tools(self) -> &'static [Tool] {
        match self {
            Self::Brushes => &[Tool::Pen, Tool::Highlight],
            Self::Shapes => &[Tool::Box, Tool::Ellipse, Tool::Line],
            Self::Redaction => &[Tool::BlurBrush, Tool::Blur, Tool::Mask],
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Brushes => "Кисти",
            Self::Shapes => "Фигуры",
            Self::Redaction => "Скрыть данные",
        }
    }
}

use crate::capture::Color;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Preset {
    pub color: Color,
    pub width: u32,
    pub strength: u32,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ToolPrefs {
    last: [Option<Tool>; 3],
    presets: [Option<Preset>; 11],
}

impl ToolPrefs {
    pub fn last(&self, group: ToolGroup) -> Tool {
        self.last[group as usize]
            .filter(|tool| group.tools().contains(tool))
            .unwrap_or(group.tools()[0])
    }
    pub fn remember(&mut self, tool: Tool) -> bool {
        let Some(group) = tool.group() else {
            return false;
        };
        let slot = &mut self.last[group as usize];
        let changed = *slot != Some(tool);
        *slot = Some(tool);
        changed
    }
    // Preserve all legacy values as each tool's initial setting, including custom RGB.
    pub fn migrate(&mut self, color: Color, stroke: u32, marker: u32, brush: u32, blur: u32) {
        for tool in Tool::ALL {
            let width = match tool {
                Tool::Highlight => marker,
                Tool::BlurBrush => brush,
                _ => stroke,
            };
            let preset = self.presets[tool as usize].get_or_insert(Preset {
                color,
                width,
                strength: blur,
            });
            if let Some((_, min, max)) = tool.width_limits() {
                preset.width = preset.width.clamp(min, max);
            }
            preset.strength = preset.strength.clamp(3, 40);
        }
    }
    pub fn get(&self, tool: Tool) -> Preset {
        *self.presets[tool as usize]
            .as_ref()
            .expect("migrated tool preferences")
    }
    pub fn edit(&mut self, tool: Tool) -> &mut Preset {
        self.presets[tool as usize]
            .as_mut()
            .expect("migrated tool preferences")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_defaults_and_independent_choices_survive_save() {
        let mut prefs: ToolPrefs = serde_json::from_str("{}").unwrap();
        prefs.migrate((19, 42, 61), 5, 27, 64, 32);
        prefs.edit(Tool::Highlight).color = (41, 99, 44);
        prefs.edit(Tool::Arrow).width = 12;
        prefs.edit(Tool::BlurBrush).strength = 8;
        prefs.remember(Tool::Highlight);
        prefs.remember(Tool::Line);
        prefs.remember(Tool::Mask);
        prefs.remember(Tool::Arrow);
        let mut restored: ToolPrefs =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        restored.migrate((0, 0, 0), 1, 8, 8, 3);
        assert_eq!(restored.last(ToolGroup::Brushes), Tool::Highlight);
        assert_eq!(restored.last(ToolGroup::Shapes), Tool::Line);
        assert_eq!(restored.last(ToolGroup::Redaction), Tool::Mask);
        assert_eq!(restored.get(Tool::Highlight).color, (41, 99, 44));
        assert_eq!(restored.get(Tool::Pen).color, (19, 42, 61));
        assert_eq!(restored.get(Tool::Box).width, 5);
        assert_eq!(restored.get(Tool::Arrow).width, 12);
        assert_eq!(restored.get(Tool::Blur).strength, 32);
        assert_eq!(restored.get(Tool::BlurBrush).strength, 8);
    }

    #[test]
    fn tools_only_have_relevant_controls() {
        for tool in [Tool::Mask, Tool::Blur, Tool::BlurBrush] {
            assert!(!tool.has_color());
        }
        assert!(Tool::Mask.width_limits().is_none() && !Tool::Mask.has_strength());
        assert!(Tool::Blur.width_limits().is_none() && Tool::Blur.has_strength());
        assert!(Tool::BlurBrush.width_limits().is_some() && Tool::BlurBrush.has_strength());
    }
}
